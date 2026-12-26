use std::time::Duration;

use reqwest::header::{HeaderMap, ACCEPT_ENCODING, IF_RANGE, RANGE, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use tokio::sync::watch;

use crate::error::{AdmError, Result};
use crate::scheduler::SegmentCoordinator;
use crate::storage::PositionalWriter;
use crate::telemetry::{ProgressTracker, SegmentState};
use crate::throttle::BandwidthLimiter;

/// Shared immutable context passed to every range worker task.
#[derive(Clone)]
pub struct WorkerContext {
    pub client: Client,
    pub url: String,
    pub headers: HeaderMap,
    pub if_range: Option<String>,
    pub coordinator: SegmentCoordinator,
    pub writer: PositionalWriter,
    pub limiter: BandwidthLimiter,
    pub progress: ProgressTracker,
    pub write_buffer_size: usize,
    pub max_retries: usize,
    pub control_rx: watch::Receiver<ControlSignal>,
}

/// Cooperative control signal broadcast to all active workers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlSignal {
    Running,
    Pause,
    Cancel,
}

/// Runs a single worker loop claiming segments (including dynamically stolen ones)
/// until all work completes, a pause/cancel signal arrives, or an unrecoverable error occurs.
pub async fn run_range_worker(ctx: WorkerContext) -> Result<()> {
    let mut buffer = Vec::with_capacity(ctx.write_buffer_size);

    while let Some(work) = ctx.coordinator.claim_next_work() {
        let seg = work.segment;
        ctx.progress.inc_active();
        let mut retries = 0usize;

        let seg_result = loop {
            if let Some(sig_err) = check_control(&ctx.control_rx) {
                seg.set_state(SegmentState::Paused);
                break Err(sig_err);
            }

            let req_start = seg.current_offset();
            let req_end = seg.current_end();
            if req_start > req_end {
                seg.set_state(SegmentState::Completed);
                break Ok(());
            }

            seg.set_state(SegmentState::Active);
            let mut req = ctx
                .client
                .get(&ctx.url)
                .header(ACCEPT_ENCODING, "identity")
                .header(RANGE, format!("bytes={req_start}-{req_end}"))
                .headers(ctx.headers.clone());

            if let Some(ref validator) = ctx.if_range {
                req = req.header(IF_RANGE, validator.as_str());
            }

            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    retries += 1;
                    if retries > ctx.max_retries {
                        seg.set_state(SegmentState::Failed);
                        break Err(AdmError::Network(e));
                    }
                    seg.set_state(SegmentState::Retrying);
                    sleep_backoff(&ctx.control_rx, retries, None).await?;
                    continue;
                }
            };

            let status = resp.status();
            if status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE
            {
                retries += 1;
                if retries > ctx.max_retries {
                    seg.set_state(SegmentState::Failed);
                    break Err(AdmError::HttpStatus {
                        status: status.as_u16(),
                        url: ctx.url.clone(),
                    });
                }
                let retry_after = resp
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .map(Duration::from_secs);
                drop(resp);
                seg.set_state(SegmentState::Retrying);
                sleep_backoff(&ctx.control_rx, retries, retry_after).await?;
                continue;
            }

            if status == StatusCode::OK && ctx.if_range.is_some() && req_start > 0 {
                // Server ignored Range because remote resource changed since pause.
                seg.set_state(SegmentState::Failed);
                break Err(AdmError::RemoteFileChanged);
            }

            if status != StatusCode::PARTIAL_CONTENT {
                // Accept 200 OK only for a full-file single-segment request starting at byte 0.
                let is_full_zero_ok = status == StatusCode::OK && req_start == 0;
                if !is_full_zero_ok {
                    seg.set_state(SegmentState::Failed);
                    break Err(AdmError::HttpStatus {
                        status: status.as_u16(),
                        url: ctx.url.clone(),
                    });
                }
            }

            // Successful response header resets retry counter.
            retries = 0;
            buffer.clear();
            let mut cursor = req_start;
            let mut resp = resp;
            let mut hit_error: Option<AdmError> = None;
            let mut finished_segment = false;

            loop {
                if let Some(sig_err) = check_control(&ctx.control_rx) {
                    let _ =
                        flush_buffer(&seg, &ctx.writer, &ctx.progress, &mut cursor, &mut buffer);
                    seg.set_state(SegmentState::Paused);
                    hit_error = Some(sig_err);
                    break;
                }

                let mut sig_rx = ctx.control_rx.clone();
                let next_chunk = tokio::select! {
                    biased;
                    _ = wait_for_signal_change(&mut sig_rx) => {
                        if let Some(sig_err) = check_control(&ctx.control_rx) {
                            let _ = flush_buffer(&seg, &ctx.writer, &ctx.progress, &mut cursor, &mut buffer);
                            seg.set_state(SegmentState::Paused);
                            hit_error = Some(sig_err);
                            break;
                        }
                        continue;
                    }
                    chunk = resp.chunk() => chunk,
                };

                match next_chunk {
                    Ok(Some(bytes)) => {
                        if bytes.is_empty() {
                            continue;
                        }
                        // Compute how many bytes are still needed before hitting current segment end.
                        let current_end = seg.current_end();
                        let end_exclusive = current_end.saturating_add(1);
                        let buffered_end = cursor.saturating_add(buffer.len() as u64);
                        if buffered_end >= end_exclusive {
                            let (_, reached) = flush_buffer(
                                &seg,
                                &ctx.writer,
                                &ctx.progress,
                                &mut cursor,
                                &mut buffer,
                            )?;
                            if reached {
                                finished_segment = true;
                                break;
                            }
                            continue;
                        }

                        let remaining_in_seg = (end_exclusive - buffered_end) as usize;
                        let take = bytes.len().min(remaining_in_seg);
                        ctx.limiter.acquire(take).await;
                        buffer.extend_from_slice(&bytes[..take]);

                        let should_flush = buffer.len() >= ctx.write_buffer_size
                            || take < bytes.len()
                            || cursor.saturating_add(buffer.len() as u64) >= end_exclusive;

                        if should_flush {
                            let (_, reached) = flush_buffer(
                                &seg,
                                &ctx.writer,
                                &ctx.progress,
                                &mut cursor,
                                &mut buffer,
                            )?;
                            if reached {
                                finished_segment = true;
                                break;
                            }
                        }
                    }
                    Ok(None) => {
                        let (_, reached) = flush_buffer(
                            &seg,
                            &ctx.writer,
                            &ctx.progress,
                            &mut cursor,
                            &mut buffer,
                        )?;
                        if reached {
                            finished_segment = true;
                        } else {
                            // Server closed connection before delivering the full requested range.
                            hit_error = Some(AdmError::InvalidConfig(
                                "premature EOF before segment end".into(),
                            ));
                        }
                        break;
                    }
                    Err(e) => {
                        // Preserve every complete byte already in memory before retrying.
                        let _ = flush_buffer(
                            &seg,
                            &ctx.writer,
                            &ctx.progress,
                            &mut cursor,
                            &mut buffer,
                        );
                        hit_error = Some(AdmError::Network(e));
                        break;
                    }
                }
            }

            if finished_segment {
                seg.set_state(SegmentState::Completed);
                break Ok(());
            }

            if let Some(err) = hit_error {
                if matches!(err, AdmError::Paused | AdmError::Cancelled) {
                    break Err(err);
                }
                retries += 1;
                if retries > ctx.max_retries {
                    seg.set_state(SegmentState::Failed);
                    break Err(err);
                }
                seg.set_state(SegmentState::Retrying);
                sleep_backoff(&ctx.control_rx, retries, None).await?;
                continue;
            }
        };

        ctx.progress.dec_active();
        seg_result?;
    }

    Ok(())
}

/// Reserves a safe non-overlapping range, writes buffered bytes directly to the `.admpart`
/// file via positional I/O, and only then advances the atomic progress counters.
fn flush_buffer(
    seg: &crate::scheduler::ActiveSegment,
    writer: &PositionalWriter,
    progress: &ProgressTracker,
    cursor: &mut u64,
    buffer: &mut Vec<u8>,
) -> Result<(usize, bool)> {
    if buffer.is_empty() {
        let reached = *cursor >= seg.current_end().saturating_add(1);
        return Ok((0, reached));
    }

    let offset = *cursor;
    let (clamped, reached_end) = seg.reserve_flush(offset, buffer.len());
    if clamped > 0 {
        writer.write_all_at(offset, &buffer[..clamped])?;
        seg.commit_flushed(clamped as u64);
        progress.add_bytes(clamped as u64);
        *cursor = offset.saturating_add(clamped as u64);
    }
    buffer.clear();
    Ok((clamped, reached_end))
}

pub fn check_control(rx: &watch::Receiver<ControlSignal>) -> Option<AdmError> {
    match *rx.borrow() {
        ControlSignal::Running => None,
        ControlSignal::Pause => Some(AdmError::Paused),
        ControlSignal::Cancel => Some(AdmError::Cancelled),
    }
}

pub async fn wait_for_signal_change(rx: &mut watch::Receiver<ControlSignal>) {
    let _ = rx.changed().await;
}

async fn sleep_backoff(
    control_rx: &watch::Receiver<ControlSignal>,
    attempt: usize,
    explicit: Option<Duration>,
) -> Result<()> {
    let delay = explicit.unwrap_or_else(|| {
        let millis = (150u64 << attempt.min(5)).min(5_000);
        Duration::from_millis(millis)
    });

    let mut rx = control_rx.clone();
    tokio::select! {
        biased;
        _ = wait_for_signal_change(&mut rx) => {
            if let Some(err) = check_control(control_rx) {
                return Err(err);
            }
        }
        _ = tokio::time::sleep(delay) => {}
    }
    Ok(())
}

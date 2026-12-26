use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use crate::state::SegmentRecord;
use crate::telemetry::{SegmentSnapshot, SegmentState};

/// Per-segment boundary guarded by a tiny mutex so dynamic work-stealing can never
/// split across an in-flight disk write range.
#[derive(Debug)]
pub struct SegmentBoundary {
    /// Inclusive end byte of this segment (may shrink on work-stealing).
    pub end: u64,
    /// Exclusive high-water mark of bytes claimed for writing by the active worker.
    pub safe_cursor: u64,
}

/// Shared state of a single active/pending/completed segment.
#[derive(Debug)]
pub struct ActiveSegment {
    pub id: usize,
    pub start: u64,
    /// Bytes safely flushed to durable `.admpart` storage.
    pub downloaded: Arc<AtomicU64>,
    /// Mirror of `boundary.end` for lock-free snapshot reads.
    pub end_mirror: Arc<AtomicU64>,
    /// Guarded boundary ensuring zero overlapping writes during dynamic splitting.
    pub boundary: Arc<Mutex<SegmentBoundary>>,
    pub state: Arc<AtomicU8>,
}

impl ActiveSegment {
    pub fn new(id: usize, start: u64, downloaded: u64, end: u64, state: SegmentState) -> Self {
        let safe_cursor = start.saturating_add(downloaded);
        Self {
            id,
            start,
            downloaded: Arc::new(AtomicU64::new(downloaded)),
            end_mirror: Arc::new(AtomicU64::new(end)),
            boundary: Arc::new(Mutex::new(SegmentBoundary { end, safe_cursor })),
            state: Arc::new(AtomicU8::new(state as u8)),
        }
    }

    pub fn set_state(&self, state: SegmentState) {
        self.state.store(state as u8, Ordering::Release);
    }

    pub fn get_state(&self) -> SegmentState {
        SegmentState::from_u8(self.state.load(Ordering::Acquire))
    }

    /// Reserves a non-overlapping slice `[offset, offset + clamped_len)` for flushing.
    ///
    /// Returns `(clamped_len, reached_end)`. Calling this before `write_all_at` guarantees
    /// a stealing worker cannot claim bytes that are already in flight to disk.
    pub fn reserve_flush(&self, offset: u64, requested_len: usize) -> (usize, bool) {
        let mut b = self
            .boundary
            .lock()
            .expect("segment boundary mutex poisoned");
        let end_exclusive = b.end.saturating_add(1);
        if offset >= end_exclusive {
            return (0, true);
        }
        let max_allowed = (end_exclusive - offset) as usize;
        let clamped = requested_len.min(max_allowed);
        let new_cursor = offset.saturating_add(clamped as u64);
        if new_cursor > b.safe_cursor {
            b.safe_cursor = new_cursor;
        }
        let reached_end = new_cursor >= end_exclusive;
        (clamped, reached_end)
    }

    /// Current inclusive end byte of this segment.
    pub fn current_end(&self) -> u64 {
        self.end_mirror.load(Ordering::Acquire)
    }

    /// Exact byte offset where the next HTTP request should resume.
    pub fn current_offset(&self) -> u64 {
        self.start
            .saturating_add(self.downloaded.load(Ordering::Acquire))
    }

    /// Commits bytes after `write_all_at` succeeds.
    pub fn commit_flushed(&self, count: u64) {
        self.downloaded.fetch_add(count, Ordering::Release);
    }

    pub fn to_snapshot(&self) -> SegmentSnapshot {
        SegmentSnapshot {
            id: self.id,
            start: self.start,
            downloaded: self.downloaded.load(Ordering::Relaxed),
            end: self.end_mirror.load(Ordering::Relaxed),
            state: self.get_state(),
        }
    }

    pub fn to_record(&self) -> SegmentRecord {
        SegmentRecord {
            segment_id: self.id,
            start_byte: self.start,
            downloaded_bytes: self.downloaded.load(Ordering::Relaxed),
            end_byte: self.end_mirror.load(Ordering::Relaxed),
            status: self.get_state(),
        }
    }
}

/// Handle returned to a worker claiming a segment.
#[derive(Debug, Clone)]
pub struct WorkUnit {
    pub segment: Arc<ActiveSegment>,
}

#[derive(Debug)]
struct CoordinatorInner {
    segments: Vec<Arc<ActiveSegment>>,
    next_id: usize,
    min_split_size: u64,
}

/// IDM-style dynamic work-stealing segment scheduler.
#[derive(Debug, Clone)]
pub struct SegmentCoordinator {
    inner: Arc<Mutex<CoordinatorInner>>,
}

impl SegmentCoordinator {
    /// Partitions `[0, total_size - 1]` into balanced initial segments.
    pub fn new_fresh(total_size: u64, max_connections: usize, min_split_size: u64) -> Self {
        let max_by_size = (total_size / min_split_size.max(1)).max(1) as usize;
        let initial_count = max_connections.max(1).min(max_by_size);

        let mut segments = Vec::with_capacity(initial_count);
        let base_chunk = total_size / initial_count as u64;
        let remainder = total_size % initial_count as u64;

        let mut cursor = 0u64;
        for id in 0..initial_count {
            let extra = if (id as u64) < remainder { 1 } else { 0 };
            let len = base_chunk + extra;
            if len == 0 {
                continue;
            }
            let end = cursor + len - 1;
            segments.push(Arc::new(ActiveSegment::new(
                id,
                cursor,
                0,
                end,
                SegmentState::Pending,
            )));
            cursor = end + 1;
        }

        let next_id = segments.len();
        Self {
            inner: Arc::new(Mutex::new(CoordinatorInner {
                segments,
                next_id,
                min_split_size,
            })),
        }
    }

    /// Restores coordinator state from persisted SQLite segment records on resume.
    pub fn from_saved(saved: Vec<SegmentRecord>, min_split_size: u64) -> Self {
        let mut max_id = 0usize;
        let mut segments = Vec::with_capacity(saved.len());

        for rec in saved {
            max_id = max_id.max(rec.segment_id.saturating_add(1));
            let expected_len = rec
                .end_byte
                .saturating_sub(rec.start_byte)
                .saturating_add(1);
            let done = rec.downloaded_bytes >= expected_len;
            let state = if done {
                SegmentState::Completed
            } else {
                SegmentState::Pending
            };
            segments.push(Arc::new(ActiveSegment::new(
                rec.segment_id,
                rec.start_byte,
                rec.downloaded_bytes.min(expected_len),
                rec.end_byte,
                state,
            )));
        }

        Self {
            inner: Arc::new(Mutex::new(CoordinatorInner {
                segments,
                next_id: max_id,
                min_split_size,
            })),
        }
    }

    /// Claims the next available unit of work for an idle worker.
    ///
    /// 1. Returns any `Pending` segment first.
    /// 2. Otherwise dynamically splits the active segment with the largest remaining range
    ///    (`>= 2 * min_split_size`) in half (IDM work-stealing).
    pub fn claim_next_work(&self) -> Option<WorkUnit> {
        let mut inner = self.inner.lock().expect("coordinator mutex poisoned");

        // Pass 1: Claim any pending segment (initial partition or resumed tail).
        for seg in &inner.segments {
            if seg.get_state() == SegmentState::Pending {
                let offset = seg.current_offset();
                if offset > seg.current_end() {
                    seg.set_state(SegmentState::Completed);
                    continue;
                }
                seg.set_state(SegmentState::Active);
                return Some(WorkUnit {
                    segment: Arc::clone(seg),
                });
            }
        }

        // Pass 2: Dynamic work-stealing from the slowest/largest active segment.
        let min_steal = inner.min_split_size.saturating_mul(2);
        let mut best: Option<(usize, u64)> = None; // (index, remaining_bytes)

        for (idx, seg) in inner.segments.iter().enumerate() {
            if !matches!(
                seg.get_state(),
                SegmentState::Active | SegmentState::Retrying
            ) {
                continue;
            }
            let b = seg
                .boundary
                .lock()
                .expect("segment boundary mutex poisoned");
            let end_exclusive = b.end.saturating_add(1);
            let rem = end_exclusive.saturating_sub(b.safe_cursor);
            drop(b);

            if rem >= min_steal && best.map(|(_, br)| rem > br).unwrap_or(true) {
                best = Some((idx, rem));
            }
        }

        let (victim_idx, _) = best?;
        let victim = Arc::clone(&inner.segments[victim_idx]);

        let stolen_range = {
            let mut b = victim
                .boundary
                .lock()
                .expect("segment boundary mutex poisoned");
            let end_exclusive = b.end.saturating_add(1);
            let rem = end_exclusive.saturating_sub(b.safe_cursor);
            if rem < min_steal {
                None
            } else {
                let old_end = b.end;
                let split_point = b.safe_cursor + (rem / 2);
                let new_victim_end = split_point - 1;
                b.end = new_victim_end;
                victim.end_mirror.store(new_victim_end, Ordering::Release);
                Some((split_point, old_end))
            }
        }?;

        let new_id = inner.next_id;
        inner.next_id += 1;
        let new_seg = Arc::new(ActiveSegment::new(
            new_id,
            stolen_range.0,
            0,
            stolen_range.1,
            SegmentState::Active,
        ));
        inner.segments.push(Arc::clone(&new_seg));

        Some(WorkUnit { segment: new_seg })
    }

    /// Returns `true` if every segment has reached `Completed`.
    pub fn all_completed(&self) -> bool {
        let inner = self.inner.lock().expect("coordinator mutex poisoned");
        inner
            .segments
            .iter()
            .all(|s| s.get_state() == SegmentState::Completed)
    }

    /// Returns total bytes committed to disk across all segments.
    pub fn total_downloaded(&self) -> u64 {
        let inner = self.inner.lock().expect("coordinator mutex poisoned");
        inner
            .segments
            .iter()
            .map(|s| s.downloaded.load(Ordering::Relaxed))
            .sum()
    }

    /// Returns the total number of segments created (initial + dynamically split).
    pub fn segment_count(&self) -> usize {
        self.inner
            .lock()
            .expect("coordinator mutex poisoned")
            .segments
            .len()
    }

    /// Captures snapshots of all segments for telemetry rendering.
    pub fn snapshots(&self) -> Vec<SegmentSnapshot> {
        let inner = self.inner.lock().expect("coordinator mutex poisoned");
        inner.segments.iter().map(|s| s.to_snapshot()).collect()
    }

    /// Captures serializable segment records for SQLite persistence.
    pub fn to_records(&self) -> Vec<SegmentRecord> {
        let inner = self.inner.lock().expect("coordinator mutex poisoned");
        inner.segments.iter().map(|s| s.to_record()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_partition_covers_exact_range() {
        let coord = SegmentCoordinator::new_fresh(10 * 1024 * 1024, 8, 512 * 1024);
        assert_eq!(coord.segment_count(), 8);
        let snaps = coord.snapshots();
        assert_eq!(snaps.first().unwrap().start, 0);
        assert_eq!(snaps.last().unwrap().end, 10 * 1024 * 1024 - 1);
        for w in snaps.windows(2) {
            assert_eq!(w[0].end + 1, w[1].start);
        }
    }

    #[test]
    fn dynamic_work_stealing_splits_largest_active_segment() {
        let min_split = 512 * 1024;
        let coord = SegmentCoordinator::new_fresh(4 * 1024 * 1024, 2, min_split);
        let w0 = coord.claim_next_work().unwrap();
        let w1 = coord.claim_next_work().unwrap();
        assert_eq!(coord.segment_count(), 2);

        // Mark w1 complete; w0 still has 2 MiB remaining (>= 2 * 512 KiB).
        w1.segment.set_state(SegmentState::Completed);

        let stolen = coord.claim_next_work().expect("should steal half of w0");
        assert_eq!(coord.segment_count(), 3);
        assert_eq!(w0.segment.current_end() + 1, stolen.segment.start);
        assert_eq!(stolen.segment.current_end(), 2 * 1024 * 1024 - 1);
    }

    #[test]
    fn work_stealing_respects_min_split_floor() {
        let min_split = 512 * 1024;
        let coord = SegmentCoordinator::new_fresh(600 * 1024, 4, min_split);
        assert_eq!(coord.segment_count(), 1);
        let _w0 = coord.claim_next_work().unwrap();
        assert!(coord.claim_next_work().is_none());
    }

    #[test]
    fn from_saved_skips_completed_segments() {
        let saved = vec![
            SegmentRecord {
                segment_id: 0,
                start_byte: 0,
                downloaded_bytes: 1024,
                end_byte: 1023,
                status: SegmentState::Completed,
            },
            SegmentRecord {
                segment_id: 1,
                start_byte: 1024,
                downloaded_bytes: 100,
                end_byte: 2047,
                status: SegmentState::Paused,
            },
        ];
        let coord = SegmentCoordinator::from_saved(saved, 512);
        let work = coord.claim_next_work().unwrap();
        assert_eq!(work.segment.id, 1);
        assert_eq!(work.segment.current_offset(), 1124);
        assert!(coord.claim_next_work().is_none());
    }
}

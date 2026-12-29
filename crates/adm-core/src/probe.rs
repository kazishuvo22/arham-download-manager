use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT_ENCODING, ACCEPT_RANGES, CONTENT_DISPOSITION,
    CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE,
};
use reqwest::{Client, StatusCode};
use url::Url;

use crate::error::{AdmError, Result};

/// Metadata discovered from a preflight probe before spawning download workers.
#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub final_url: String,
    pub total_size: Option<u64>,
    pub accept_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_type: Option<String>,
    pub filename: String,
}

/// Probes a URL using `HEAD` with automatic fallback to `GET Range: bytes=0-0`.
///
/// Always sends `Accept-Encoding: identity` so servers report uncompressed byte lengths
/// compatible with HTTP byte-range downloads.
pub async fn probe_url(
    client: &Client,
    url: &str,
    headers: &[(String, String)],
) -> Result<ProbeResult> {
    let parsed = Url::parse(url).map_err(|e| AdmError::InvalidUrl(e.to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AdmError::InvalidUrl(format!(
            "unsupported scheme: {}",
            parsed.scheme()
        )));
    }

    let extra = build_header_map(headers)?;

    // Attempt HEAD first for minimal overhead.
    let head_attempt = client
        .head(url)
        .header(ACCEPT_ENCODING, "identity")
        .headers(extra.clone())
        .send()
        .await;

    if let Ok(resp) = head_attempt {
        let status = resp.status();
        if status.is_success() {
            let final_url = resp.url().to_string();
            let hdrs = resp.headers().clone();
            drop(resp);

            let total_size = parse_content_length(&hdrs);
            let accept_ranges = hdr_accepts_bytes(&hdrs);
            let etag = hdr_string(&hdrs, ETAG);
            let last_modified = hdr_string(&hdrs, LAST_MODIFIED);
            let content_type = hdr_string(&hdrs, CONTENT_TYPE);
            let cd = hdr_string(&hdrs, CONTENT_DISPOSITION);

            // If HEAD cleanly told us both size and range support, we're done.
            if total_size.is_some() && accept_ranges {
                return Ok(ProbeResult {
                    filename: extract_filename(cd.as_deref(), &final_url),
                    final_url,
                    total_size,
                    accept_ranges,
                    etag,
                    last_modified,
                    content_type,
                });
            }

            // Otherwise, try a 1-byte Range GET to confirm true range support & size.
            if let Ok(range_probe) = probe_via_range_get(client, &final_url, &extra).await {
                return Ok(ProbeResult {
                    filename: if cd.is_some() {
                        extract_filename(cd.as_deref(), &range_probe.final_url)
                    } else {
                        range_probe.filename
                    },
                    final_url: range_probe.final_url,
                    total_size: range_probe.total_size.or(total_size),
                    accept_ranges: range_probe.accept_ranges || accept_ranges,
                    etag: range_probe.etag.or(etag),
                    last_modified: range_probe.last_modified.or(last_modified),
                    content_type: range_probe.content_type.or(content_type),
                });
            }

            return Ok(ProbeResult {
                filename: extract_filename(cd.as_deref(), &final_url),
                final_url,
                total_size,
                accept_ranges,
                etag,
                last_modified,
                content_type,
            });
        }

        // Fall back to Range GET when HEAD is blocked or unsupported.
        if !matches!(
            status,
            StatusCode::METHOD_NOT_ALLOWED | StatusCode::FORBIDDEN | StatusCode::NOT_IMPLEMENTED
        ) && status.is_client_error()
        {
            return Err(AdmError::HttpStatus {
                status: status.as_u16(),
                url: url.to_string(),
            });
        }
    }

    probe_via_range_get(client, url, &extra).await
}

async fn probe_via_range_get(client: &Client, url: &str, extra: &HeaderMap) -> Result<ProbeResult> {
    let resp = client
        .get(url)
        .header(ACCEPT_ENCODING, "identity")
        .header(RANGE, "bytes=0-0")
        .headers(extra.clone())
        .send()
        .await?;

    let status = resp.status();
    if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
        return Err(AdmError::HttpStatus {
            status: status.as_u16(),
            url: resp.url().to_string(),
        });
    }

    let final_url = resp.url().to_string();
    let hdrs = resp.headers().clone();
    // Immediately drop the response so we don't buffer an unwanted body on non-range 200 OK.
    drop(resp);

    let (accept_ranges, total_size) = if status == StatusCode::PARTIAL_CONTENT {
        let range_total = hdr_string(&hdrs, CONTENT_RANGE).and_then(|v| parse_content_range(&v));
        (true, range_total.or_else(|| parse_content_length(&hdrs)))
    } else {
        (hdr_accepts_bytes(&hdrs), parse_content_length(&hdrs))
    };

    let etag = hdr_string(&hdrs, ETAG);
    let last_modified = hdr_string(&hdrs, LAST_MODIFIED);
    let content_type = hdr_string(&hdrs, CONTENT_TYPE);
    let cd = hdr_string(&hdrs, CONTENT_DISPOSITION);

    Ok(ProbeResult {
        filename: extract_filename(cd.as_deref(), &final_url),
        final_url,
        total_size,
        accept_ranges,
        etag,
        last_modified,
        content_type,
    })
}

/// Builds a `reqwest::header::HeaderMap` from user-provided `(key, value)` pairs.
pub fn build_header_map(headers: &[(String, String)]) -> Result<HeaderMap> {
    let mut map = HeaderMap::with_capacity(headers.len());
    for (k, v) in headers {
        let name = HeaderName::from_bytes(k.trim().as_bytes())
            .map_err(|e| AdmError::InvalidConfig(format!("invalid header name '{k}': {e}")))?;
        let val = HeaderValue::from_str(v.trim())
            .map_err(|e| AdmError::InvalidConfig(format!("invalid header value for '{k}': {e}")))?;
        map.insert(name, val);
    }
    Ok(map)
}

fn hdr_string(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn hdr_accepts_bytes(headers: &HeaderMap) -> bool {
    headers
        .get(ACCEPT_RANGES)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("bytes"))
        .unwrap_or(false)
}

fn parse_content_length(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

/// Parses the total entity length from a `Content-Range` header (e.g., `bytes 0-0/1048576`).
pub fn parse_content_range(value: &str) -> Option<u64> {
    let value = value.trim();
    let (_, rest) = value.split_once(' ')?;
    let (_, total) = rest.split_once('/')?;
    let total = total.trim();
    if total == "*" {
        None
    } else {
        total.parse::<u64>().ok()
    }
}

/// Extracts and sanitizes the output filename from `Content-Disposition` or the URL path.
pub fn extract_filename(content_disposition: Option<&str>, url: &str) -> String {
    if let Some(cd) = content_disposition {
        if let Some(name) = parse_content_disposition_filename(cd) {
            let cleaned = clean_filename(&name);
            if !cleaned.is_empty() {
                return cleaned;
            }
        }
    }

    if let Ok(parsed) = Url::parse(url) {
        let seg_candidate = parsed
            .path_segments()
            .and_then(|mut segs| segs.rfind(|s| !s.is_empty()))
            .map(clean_filename)
            .filter(|s| !s.is_empty());

        let seg_has_ext = seg_candidate.as_deref().is_some_and(has_file_extension);

        if !seg_has_ext {
            for (k, v) in parsed.query_pairs() {
                let key = k.to_ascii_lowercase();
                if matches!(key.as_str(), "filename" | "file" | "name") {
                    let cleaned = clean_filename(&v);
                    if !cleaned.is_empty() {
                        return cleaned;
                    }
                }
            }
        }

        if let Some(cleaned) = seg_candidate {
            return cleaned;
        }
    }

    "download.bin".to_string()
}

fn has_file_extension(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    !ext.is_empty() && ext.len() <= 10 && ext.chars().all(|c| c.is_ascii_alphanumeric())
}

fn parse_content_disposition_filename(header: &str) -> Option<String> {
    let mut quoted_or_plain: Option<String> = None;

    for part in header.split(';') {
        let part = part.trim();
        let Some((raw_key, raw_val)) = part.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = raw_val.trim();

        // RFC 5987 extended filename takes priority (e.g. filename*=UTF-8''hello%20world.zip).
        if key == "filename*" {
            let stripped = val.trim_matches('"');
            let encoded = if let Some((_, after_second)) = stripped.split_once("''") {
                after_second
            } else {
                stripped
            };
            let decoded = percent_decode_repeatedly(encoded);
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        } else if key == "filename" {
            let unquoted = val.trim_matches('"').trim();
            if !unquoted.is_empty() {
                quoted_or_plain = Some(percent_decode_repeatedly(unquoted));
            }
        }
    }

    quoted_or_plain
}

/// Decodes percent-encoded sequences (including double-encoded names like `%2520`) and sanitizes
/// the resulting filename so it is clean and safe on Windows, macOS, and Linux filesystems.
pub fn clean_filename(raw: &str) -> String {
    sanitize_filename(&percent_decode_repeatedly(raw))
}

/// Repeatedly applies UTF-8 safe percent-decoding (up to 3 passes, stopping early when unchanged)
/// while leaving literal `%` (e.g. `100%_off`) and `+` (e.g. `C++`) intact.
pub fn percent_decode_repeatedly(input: &str) -> String {
    let mut cur = input.to_string();
    for _ in 0..3 {
        let next = percent_decode(&cur);
        if next == cur {
            break;
        }
        cur = next;
    }
    cur
}

/// Sanitizes a filename so it is safe on Windows, macOS, and Linux filesystems.
pub fn sanitize_filename(raw: &str) -> String {
    // Strip any leading directory traversal components (`/` or `\`).
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);

    let mut out = String::with_capacity(base.len());
    let mut prev_space = false;
    for ch in base.chars() {
        let mapped = if ch == '\t' || ch == '\r' || ch == '\n' {
            ' '
        } else if ch.is_control()
            || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        {
            '_'
        } else {
            ch
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
    }

    let trimmed = out.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return String::new();
    }

    // Avoid Windows reserved device names (e.g. CON, NUL, COM1.txt).
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or(trimmed)
        .to_ascii_uppercase();
    let is_reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );

    if is_reserved {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

/// Minimal UTF-8 safe percent-decoder for URL path segments and RFC 5987 headers.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_range_totals() {
        assert_eq!(parse_content_range("bytes 0-0/1048576"), Some(1_048_576));
        assert_eq!(parse_content_range("bytes 0-99/100"), Some(100));
        assert_eq!(parse_content_range("bytes 0-0/*"), None);
        assert_eq!(parse_content_range("invalid"), None);
    }

    #[test]
    fn extracts_rfc5987_filename_with_priority() {
        let cd = r#"attachment; filename="fallback.zip"; filename*=UTF-8''hello%20world%21.tar.gz"#;
        assert_eq!(
            extract_filename(Some(cd), "https://example.com/dl"),
            "hello world!.tar.gz"
        );
    }

    #[test]
    fn extracts_quoted_and_url_fallback_filenames() {
        assert_eq!(
            extract_filename(
                Some(r#"attachment; filename="report.tar.gz""#),
                "https://example.com/get?id=1"
            ),
            "report.tar.gz"
        );
        assert_eq!(
            extract_filename(None, "https://example.com/files/my%20video.mp4?token=abc"),
            "my video.mp4"
        );
        assert_eq!(
            extract_filename(None, "https://example.com/"),
            "download.bin"
        );
    }

    #[test]
    fn sanitizes_traversal_and_reserved_names() {
        assert_eq!(sanitize_filename("../../evil.exe"), "evil.exe");
        assert_eq!(sanitize_filename(r"C:\temp\a<b>c.bin"), "a_b_c.bin");
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_filename("file.zip... "), "file.zip");
    }

    #[test]
    fn cleans_percent_encoded_and_double_encoded_filenames() {
        assert_eq!(
            clean_filename("Sultan%20Salahuddin%20Ayyubi%20(2026)-S02-%5BEp-04%5D-MovieLinkHub.com-Bangla%20Dubbed-BongoBD-WEB.DL-1080p "),
            "Sultan Salahuddin Ayyubi (2026)-S02-[Ep-04]-MovieLinkHub.com-Bangla Dubbed-BongoBD-WEB.DL-1080p"
        );
        assert_eq!(
            extract_filename(
                Some(r#"attachment; filename="Sultan%20Salahuddin%20%5BEp-04%5D.mp4""#),
                "https://example.com/get?id=1"
            ),
            "Sultan Salahuddin [Ep-04].mp4"
        );
        assert_eq!(
            clean_filename("show%2520%255BEp-04%255D.mkv"),
            "show [Ep-04].mkv"
        );
        assert_eq!(clean_filename("100%_done.zip"), "100%_done.zip");
        assert_eq!(clean_filename("C++_Guide.pdf"), "C++_Guide.pdf");
        assert_eq!(
            extract_filename(None, "https://example.com/dl?file=my%20movie.mp4"),
            "my movie.mp4"
        );
    }
}

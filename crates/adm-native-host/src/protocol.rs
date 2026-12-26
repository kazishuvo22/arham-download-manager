use std::io::{self, Read, Write};

use serde::Serialize;

/// WebExtensions Native Messaging enforces a 1 MiB maximum host-to-browser message size.
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// Reads a single length-prefixed JSON frame (`u32` little-endian + UTF-8 JSON).
/// Returns `Ok(None)` on clean EOF.
pub fn read_message<R: Read>(reader: &mut R) -> io::Result<Option<serde_json::Value>> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }

    let msg_len = u32::from_le_bytes(len_buf) as usize;
    if msg_len == 0 || msg_len > MAX_MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid native message length: {msg_len}"),
        ));
    }

    let mut payload = vec![0u8; msg_len];
    reader.read_exact(&mut payload)?;

    let value = serde_json::from_slice::<serde_json::Value>(&payload)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(value))
}

/// Writes a single length-prefixed JSON frame (`u32` little-endian + UTF-8 JSON).
pub fn write_message<W: Write, T: Serialize>(writer: &mut W, msg: &T) -> io::Result<()> {
    let payload =
        serde_json::to_vec(msg).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if payload.len() > MAX_MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("outgoing native message too large: {} bytes", payload.len()),
        ));
    }
    let len_bytes = (payload.len() as u32).to_le_bytes();
    writer.write_all(&len_bytes)?;
    writer.write_all(&payload)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn round_trips_length_prefixed_json() {
        let input = serde_json::json!({ "type": "ping", "id": 7 });
        let mut wire = Vec::new();
        write_message(&mut wire, &input).unwrap();

        let mut cursor = Cursor::new(wire);
        let decoded = read_message(&mut cursor).unwrap().unwrap();
        assert_eq!(decoded, input);
        assert!(read_message(&mut cursor).unwrap().is_none());
    }

    #[test]
    fn rejects_oversized_frame() {
        let bad_len = ((MAX_MESSAGE_BYTES as u32) + 1).to_le_bytes();
        let mut cursor = Cursor::new(bad_len.to_vec());
        assert!(read_message(&mut cursor).is_err());
    }
}

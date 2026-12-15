use std::fmt;

/// Conservative IPv6-safe UDP payload MTU (1280 min IPv6 MTU - 40 IPv6 - 8 UDP - 32 margin).
pub const MAX_UDP_MTU_BYTES: usize = 1200;

/// Fixed little-endian chunk header size in bytes:
/// `snapshot_seq` (4B) + `chunk_index` (2B) + `total_chunks` (2B)
/// + `payload_len` (2B) + `flags` (2B) = 12 bytes.
pub const CHUNK_HEADER_BYTES: usize = 12;

/// Maximum payload bytes carried by a single UDP chunk frame.
pub const MAX_CHUNK_PAYLOAD_BYTES: usize = MAX_UDP_MTU_BYTES - CHUNK_HEADER_BYTES;

/// Maximum number of chunks allowed for a single snapshot.
pub const MAX_CHUNKS_PER_SNAPSHOT: usize = 32;

/// Maximum total snapshot size in bytes that can be framed.
pub const MAX_SNAPSHOT_BYTES: usize = MAX_CHUNKS_PER_SNAPSHOT * MAX_CHUNK_PAYLOAD_BYTES;

/// Fixed 12-byte header prepended to every UDP snapshot chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkHeader {
    pub snapshot_seq: u32,
    pub chunk_index: u16,
    pub total_chunks: u16,
    pub payload_len: u16,
    pub flags: u16,
}

/// Errors returned by [`SnapshotMtuFramer`] and [`parse_chunk_header`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    EmptySnapshot,
    SnapshotTooLarge {
        len: usize,
        max: usize,
    },
    BufferTooSmall {
        required: usize,
        actual: usize,
    },
    InvalidChunkIndex {
        chunk_index: u16,
        total_chunks: u16,
    },
    MalformedHeader,
    InvalidPayloadLength {
        payload_len: usize,
        available: usize,
    },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySnapshot => write!(f, "snapshot must not be empty"),
            Self::SnapshotTooLarge { len, max } => {
                write!(f, "snapshot length {len} exceeds maximum {max} bytes")
            }
            Self::BufferTooSmall { required, actual } => {
                write!(
                    f,
                    "output buffer too small: need {required} bytes, got {actual}"
                )
            }
            Self::InvalidChunkIndex {
                chunk_index,
                total_chunks,
            } => write!(
                f,
                "chunk index {chunk_index} out of bounds for {total_chunks} total chunks"
            ),
            Self::MalformedHeader => write!(f, "malformed UDP chunk header"),
            Self::InvalidPayloadLength {
                payload_len,
                available,
            } => write!(
                f,
                "chunk payload length {payload_len} exceeds {available} available bytes"
            ),
        }
    }
}

impl std::error::Error for FrameError {}

/// Zero-allocation IPv6-safe UDP snapshot chunker that writes bounded `<= 1200`-byte
/// frames directly into caller-provided `&mut [u8]` buffers.
#[derive(Debug, Clone, Copy)]
pub struct SnapshotMtuFramer<'a> {
    snapshot_seq: u32,
    flags: u16,
    snapshot: &'a [u8],
    total_chunks: u16,
    next_chunk: u16,
}

impl<'a> SnapshotMtuFramer<'a> {
    /// Creates a new framer for `snapshot`, validating non-empty and max-chunk bounds.
    pub fn new(snapshot_seq: u32, flags: u16, snapshot: &'a [u8]) -> Result<Self, FrameError> {
        if snapshot.is_empty() {
            return Err(FrameError::EmptySnapshot);
        }
        if snapshot.len() > MAX_SNAPSHOT_BYTES {
            return Err(FrameError::SnapshotTooLarge {
                len: snapshot.len(),
                max: MAX_SNAPSHOT_BYTES,
            });
        }

        let total_chunks = snapshot.len().div_ceil(MAX_CHUNK_PAYLOAD_BYTES) as u16;
        Ok(Self {
            snapshot_seq,
            flags,
            snapshot,
            total_chunks,
            next_chunk: 0,
        })
    }

    /// Returns the total number of UDP frames required for this snapshot.
    #[inline]
    pub fn total_chunks(&self) -> u16 {
        self.total_chunks
    }

    /// Writes chunk `chunk_index` directly into `out`, returning the total frame byte length.
    pub fn write_chunk(&self, chunk_index: u16, out: &mut [u8]) -> Result<usize, FrameError> {
        if chunk_index >= self.total_chunks {
            return Err(FrameError::InvalidChunkIndex {
                chunk_index,
                total_chunks: self.total_chunks,
            });
        }

        let start = usize::from(chunk_index) * MAX_CHUNK_PAYLOAD_BYTES;
        let end = (start + MAX_CHUNK_PAYLOAD_BYTES).min(self.snapshot.len());
        let payload = &self.snapshot[start..end];
        let frame_len = CHUNK_HEADER_BYTES + payload.len();

        if out.len() < frame_len {
            return Err(FrameError::BufferTooSmall {
                required: frame_len,
                actual: out.len(),
            });
        }

        let payload_len = payload.len() as u16;
        out[0..4].copy_from_slice(&self.snapshot_seq.to_le_bytes());
        out[4..6].copy_from_slice(&chunk_index.to_le_bytes());
        out[6..8].copy_from_slice(&self.total_chunks.to_le_bytes());
        out[8..10].copy_from_slice(&payload_len.to_le_bytes());
        out[10..12].copy_from_slice(&self.flags.to_le_bytes());
        out[CHUNK_HEADER_BYTES..frame_len].copy_from_slice(payload);

        Ok(frame_len)
    }

    /// Writes the next sequential chunk into `out`.
    /// Only advances the internal cursor when the write succeeds.
    pub fn write_next_chunk(&mut self, out: &mut [u8]) -> Option<Result<usize, FrameError>> {
        if self.next_chunk >= self.total_chunks {
            return None;
        }
        let res = self.write_chunk(self.next_chunk, out);
        if res.is_ok() {
            self.next_chunk += 1;
        }
        Some(res)
    }
}

/// Parses and validates a 12-byte chunk header from `frame`, returning the header
/// and the exact bounded payload slice.
pub fn parse_chunk_header(frame: &[u8]) -> Result<(ChunkHeader, &[u8]), FrameError> {
    if frame.len() < CHUNK_HEADER_BYTES {
        return Err(FrameError::MalformedHeader);
    }

    let snapshot_seq = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
    let chunk_index = u16::from_le_bytes([frame[4], frame[5]]);
    let total_chunks = u16::from_le_bytes([frame[6], frame[7]]);
    let payload_len = u16::from_le_bytes([frame[8], frame[9]]);
    let flags = u16::from_le_bytes([frame[10], frame[11]]);

    if total_chunks == 0 || usize::from(total_chunks) > MAX_CHUNKS_PER_SNAPSHOT {
        return Err(FrameError::MalformedHeader);
    }
    if chunk_index >= total_chunks {
        return Err(FrameError::InvalidChunkIndex {
            chunk_index,
            total_chunks,
        });
    }
    if payload_len == 0 || usize::from(payload_len) > MAX_CHUNK_PAYLOAD_BYTES {
        return Err(FrameError::MalformedHeader);
    }

    let available = frame.len() - CHUNK_HEADER_BYTES;
    let payload_len_usize = usize::from(payload_len);
    if payload_len_usize > available {
        return Err(FrameError::InvalidPayloadLength {
            payload_len: payload_len_usize,
            available,
        });
    }

    let header = ChunkHeader {
        snapshot_seq,
        chunk_index,
        total_chunks,
        payload_len,
        flags,
    };
    let payload = &frame[CHUNK_HEADER_BYTES..CHUNK_HEADER_BYTES + payload_len_usize];

    Ok((header, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_chunk_count_and_roundtrip_reassembly() {
        // 2 full chunks + 1 partial chunk = 2 * 1188 + 123 = 2499 bytes
        let snapshot: Vec<u8> = (0..2499).map(|i| (i % 251) as u8).collect();
        let mut framer = SnapshotMtuFramer::new(42, 0x0003, &snapshot).unwrap();
        assert_eq!(framer.total_chunks(), 3);

        let mut frame_buf = [0u8; MAX_UDP_MTU_BYTES];
        let mut reassembled = Vec::new();
        let mut idx = 0u16;

        while let Some(res) = framer.write_next_chunk(&mut frame_buf) {
            let written = res.unwrap();
            assert!(written <= MAX_UDP_MTU_BYTES);
            assert!(written > CHUNK_HEADER_BYTES);

            let (hdr, payload) = parse_chunk_header(&frame_buf[..written]).unwrap();
            assert_eq!(hdr.snapshot_seq, 42);
            assert_eq!(hdr.chunk_index, idx);
            assert_eq!(hdr.total_chunks, 3);
            assert_eq!(usize::from(hdr.payload_len), payload.len());
            assert_eq!(hdr.flags, 0x0003);

            reassembled.extend_from_slice(payload);
            idx += 1;
        }

        assert_eq!(idx, 3);
        assert_eq!(reassembled, snapshot);
    }

    #[test]
    fn single_byte_and_exact_mtu_boundary_snapshots() {
        let single = [0xABu8; 1];
        let framer = SnapshotMtuFramer::new(1, 0, &single).unwrap();
        assert_eq!(framer.total_chunks(), 1);
        let mut buf = [0u8; MAX_UDP_MTU_BYTES];
        let n = framer.write_chunk(0, &mut buf).unwrap();
        assert_eq!(n, CHUNK_HEADER_BYTES + 1);
        let (hdr, payload) = parse_chunk_header(&buf[..n]).unwrap();
        assert_eq!(hdr.payload_len, 1);
        assert_eq!(payload, &[0xAB]);

        let exact_max = vec![0x5Au8; MAX_SNAPSHOT_BYTES];
        let framer_max = SnapshotMtuFramer::new(2, 0, &exact_max).unwrap();
        assert_eq!(framer_max.total_chunks(), MAX_CHUNKS_PER_SNAPSHOT as u16);
    }

    #[test]
    fn empty_snapshot_rejected() {
        let err = SnapshotMtuFramer::new(1, 0, &[]).err().unwrap();
        assert_eq!(err, FrameError::EmptySnapshot);
    }

    #[test]
    fn oversized_snapshot_rejected() {
        let oversized = vec![0u8; MAX_SNAPSHOT_BYTES + 1];
        let err = SnapshotMtuFramer::new(1, 0, &oversized).err().unwrap();
        assert_eq!(
            err,
            FrameError::SnapshotTooLarge {
                len: MAX_SNAPSHOT_BYTES + 1,
                max: MAX_SNAPSHOT_BYTES,
            }
        );
    }

    #[test]
    fn small_output_buffer_rejected_without_advancing_cursor() {
        let snapshot = [1u8; 200];
        let mut framer = SnapshotMtuFramer::new(7, 0, &snapshot).unwrap();
        let mut tiny = [0u8; CHUNK_HEADER_BYTES + 10];

        let err = framer.write_next_chunk(&mut tiny).unwrap().unwrap_err();
        assert_eq!(
            err,
            FrameError::BufferTooSmall {
                required: CHUNK_HEADER_BYTES + 200,
                actual: CHUNK_HEADER_BYTES + 10,
            }
        );

        let mut full = [0u8; MAX_UDP_MTU_BYTES];
        let written = framer.write_next_chunk(&mut full).unwrap().unwrap();
        assert_eq!(written, CHUNK_HEADER_BYTES + 200);
        assert!(framer.write_next_chunk(&mut full).is_none());
    }

    #[test]
    fn out_of_range_chunk_index_rejected() {
        let snapshot = [9u8; 64];
        let framer = SnapshotMtuFramer::new(10, 0, &snapshot).unwrap();
        let mut buf = [0u8; MAX_UDP_MTU_BYTES];
        assert_eq!(
            framer.write_chunk(1, &mut buf),
            Err(FrameError::InvalidChunkIndex {
                chunk_index: 1,
                total_chunks: 1,
            })
        );
    }

    #[test]
    fn header_bounds_checks() {
        // Truncated header
        assert_eq!(
            parse_chunk_header(&[0u8; 11]),
            Err(FrameError::MalformedHeader)
        );

        // Zero total_chunks
        let mut buf = [0u8; 20];
        buf[6..8].copy_from_slice(&0u16.to_le_bytes());
        buf[8..10].copy_from_slice(&4u16.to_le_bytes());
        assert_eq!(parse_chunk_header(&buf), Err(FrameError::MalformedHeader));

        // total_chunks > MAX_CHUNKS_PER_SNAPSHOT
        buf[6..8].copy_from_slice(&(MAX_CHUNKS_PER_SNAPSHOT as u16 + 1).to_le_bytes());
        assert_eq!(parse_chunk_header(&buf), Err(FrameError::MalformedHeader));

        // chunk_index >= total_chunks
        buf[4..6].copy_from_slice(&2u16.to_le_bytes());
        buf[6..8].copy_from_slice(&2u16.to_le_bytes());
        assert_eq!(
            parse_chunk_header(&buf),
            Err(FrameError::InvalidChunkIndex {
                chunk_index: 2,
                total_chunks: 2,
            })
        );

        // payload_len == 0
        buf[4..6].copy_from_slice(&0u16.to_le_bytes());
        buf[6..8].copy_from_slice(&1u16.to_le_bytes());
        buf[8..10].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(parse_chunk_header(&buf), Err(FrameError::MalformedHeader));

        // payload_len > MAX_CHUNK_PAYLOAD_BYTES
        buf[8..10].copy_from_slice(&(MAX_CHUNK_PAYLOAD_BYTES as u16 + 1).to_le_bytes());
        assert_eq!(parse_chunk_header(&buf), Err(FrameError::MalformedHeader));

        // payload_len exceeds available slice bytes
        buf[8..10].copy_from_slice(&50u16.to_le_bytes());
        assert_eq!(
            parse_chunk_header(&buf),
            Err(FrameError::InvalidPayloadLength {
                payload_len: 50,
                available: 8,
            })
        );
    }
}

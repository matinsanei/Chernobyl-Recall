//! Zero-allocation fixed-capacity UDP reliable-packet retransmission ring.

pub const MAX_PENDING_RETRANSMITS: usize = 64;
pub const MAX_FRAME_BYTES: usize = 1200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetransmitError {
    RingFull,
    PayloadTooLarge { len: usize, max: usize },
    DuplicateSequence(u16),
}

#[derive(Clone)]
pub struct RetransmitSlot {
    occupied: bool,
    seq: u16,
    last_sent_ms: u64,
    retries: u8,
    len: u16,
    payload: [u8; MAX_FRAME_BYTES],
}

impl RetransmitSlot {
    const fn empty() -> Self {
        Self {
            occupied: false,
            seq: 0,
            last_sent_ms: 0,
            retries: 0,
            len: 0,
            payload: [0u8; MAX_FRAME_BYTES],
        }
    }

    pub fn seq(&self) -> u16 {
        self.seq
    }

    pub fn last_sent_ms(&self) -> u64 {
        self.last_sent_ms
    }

    pub fn retries(&self) -> u8 {
        self.retries
    }

    pub fn payload(&self) -> &[u8] {
        &self.payload[..self.len as usize]
    }
}

pub struct RetransmitRing {
    slots: Vec<RetransmitSlot>,
    len: usize,
}

impl Default for RetransmitRing {
    fn default() -> Self {
        Self::new()
    }
}

impl RetransmitRing {
    pub fn new() -> Self {
        Self {
            slots: vec![RetransmitSlot::empty(); MAX_PENDING_RETRANSMITS],
            len: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn capacity(&self) -> usize {
        self.slots.capacity()
    }

    pub fn slots_ptr(&self) -> *const RetransmitSlot {
        self.slots.as_ptr()
    }

    pub fn slot(&self, idx: usize) -> Option<&RetransmitSlot> {
        self.slots.get(idx).filter(|s| s.occupied)
    }

    pub fn track_sent(
        &mut self,
        seq: u16,
        now_ms: u64,
        payload: &[u8],
    ) -> Result<usize, RetransmitError> {
        if payload.len() > MAX_FRAME_BYTES {
            return Err(RetransmitError::PayloadTooLarge {
                len: payload.len(),
                max: MAX_FRAME_BYTES,
            });
        }

        let mut free_idx = None;
        for (idx, slot) in self.slots.iter().enumerate() {
            if slot.occupied {
                if slot.seq == seq {
                    return Err(RetransmitError::DuplicateSequence(seq));
                }
            } else if free_idx.is_none() {
                free_idx = Some(idx);
            }
        }

        let idx = free_idx.ok_or(RetransmitError::RingFull)?;
        let slot = &mut self.slots[idx];
        slot.occupied = true;
        slot.seq = seq;
        slot.last_sent_ms = now_ms;
        slot.retries = 0;
        slot.len = payload.len() as u16;
        slot.payload[..payload.len()].copy_from_slice(payload);
        self.len += 1;

        Ok(idx)
    }

    pub fn ack_window(&mut self, latest_seq: u16, ack_mask_u64: u64) -> usize {
        let mut cleared = 0usize;
        for slot in &mut self.slots {
            if !slot.occupied {
                continue;
            }
            let diff = latest_seq.wrapping_sub(slot.seq);
            let is_acked =
                diff == 0 || ((1..=64).contains(&diff) && ((ack_mask_u64 >> (diff - 1)) & 1) != 0);
            if is_acked {
                slot.occupied = false;
                self.len -= 1;
                cleared += 1;
            }
        }
        cleared
    }

    pub fn collect_expired(
        &mut self,
        now_ms: u64,
        rto_ms: u64,
        max_retries: u8,
        out: &mut [usize],
    ) -> usize {
        let mut written = 0usize;
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if !slot.occupied {
                continue;
            }
            if now_ms.saturating_sub(slot.last_sent_ms) < rto_ms {
                continue;
            }
            if slot.retries >= max_retries {
                slot.occupied = false;
                self.len -= 1;
                continue;
            }
            if written < out.len() {
                slot.retries = slot.retries.saturating_add(1);
                slot.last_sent_ms = now_ms;
                out[written] = idx;
                written += 1;
            }
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ack_clearing() {
        let mut ring = RetransmitRing::new();
        let idx = ring.track_sent(10, 1_000, b"reliable-pkt").unwrap();
        assert_eq!(ring.len(), 1);
        assert_eq!(ring.slot(idx).unwrap().payload(), b"reliable-pkt");

        let acked = ring.ack_window(10, 0);
        assert_eq!(acked, 1);
        assert_eq!(ring.len(), 0);
        assert!(ring.is_empty());
        assert!(ring.slot(idx).is_none());
    }

    #[test]
    fn test_bitmask_selective_acks() {
        let mut ring = RetransmitRing::new();
        for seq in 100u16..=104 {
            ring.track_sent(seq, 1_000, &[seq as u8]).unwrap();
        }
        assert_eq!(ring.len(), 5);

        // Ack 104 (latest), 103 (bit 0), and 101 (bit 2). Leave 102 and 100.
        let acked = ring.ack_window(104, (1 << 0) | (1 << 2));
        assert_eq!(acked, 3);
        assert_eq!(ring.len(), 2);

        // Ack 164 with bit 63 set -> 164 - 64 = 100 should be acked; 102 (diff 62) not acked.
        let acked_far = ring.ack_window(164, 1u64 << 63);
        assert_eq!(acked_far, 1);
        assert_eq!(ring.len(), 1);
    }

    #[test]
    fn test_u16_wrap_around() {
        let mut ring = RetransmitRing::new();
        let seqs = [u16::MAX - 1, u16::MAX, 0, 1, 2];
        for (i, &seq) in seqs.iter().enumerate() {
            ring.track_sent(seq, 1_000 + i as u64, b"wrap").unwrap();
        }

        // latest = 1, mask = bit 0 (0), bit 1 (u16::MAX), bit 2 (u16::MAX - 1)
        // seq 2 is ahead of 1 (1u16.wrapping_sub(2) == 65535 > 64), so it must NOT be acked.
        let acked = ring.ack_window(1, (1 << 0) | (1 << 1) | (1 << 2));
        assert_eq!(acked, 4);
        assert_eq!(ring.len(), 1);

        // Verify remaining packet is seq 2
        let acked_last = ring.ack_window(2, 0);
        assert_eq!(acked_last, 1);
        assert!(ring.is_empty());
    }

    #[test]
    fn test_rto_expiry_and_max_retry_eviction() {
        let mut ring = RetransmitRing::new();
        let idx = ring.track_sent(42, 1_000, b"retry-me").unwrap();
        let mut out = [0usize; MAX_PENDING_RETRANSMITS];

        // Before RTO (49ms < 50ms)
        assert_eq!(ring.collect_expired(1_049, 50, 2, &mut out), 0);

        // 1st RTO at 1050ms -> retry 1
        assert_eq!(ring.collect_expired(1_050, 50, 2, &mut out), 1);
        assert_eq!(out[0], idx);
        assert_eq!(ring.slot(idx).unwrap().retries(), 1);
        assert_eq!(ring.slot(idx).unwrap().last_sent_ms(), 1_050);

        // 2nd RTO at 1100ms -> retry 2
        assert_eq!(ring.collect_expired(1_100, 50, 2, &mut out), 1);
        assert_eq!(out[0], idx);
        assert_eq!(ring.slot(idx).unwrap().retries(), 2);
        assert_eq!(ring.slot(idx).unwrap().last_sent_ms(), 1_100);

        // 3rd RTO at 1150ms -> retries (2) >= max_retries (2), evicted
        assert_eq!(ring.collect_expired(1_150, 50, 2, &mut out), 0);
        assert!(ring.is_empty());
        assert!(ring.slot(idx).is_none());
    }

    #[test]
    fn test_capacity_full_and_payload_limits() {
        let mut ring = RetransmitRing::new();
        for seq in 0..(MAX_PENDING_RETRANSMITS as u16) {
            ring.track_sent(seq, 1_000, b"ok").unwrap();
        }
        assert_eq!(ring.len(), MAX_PENDING_RETRANSMITS);

        assert_eq!(
            ring.track_sent(999, 1_000, b"full"),
            Err(RetransmitError::RingFull)
        );

        // Ack one slot and verify we can insert again
        assert_eq!(ring.ack_window(0, 0), 1);
        assert!(ring.track_sent(999, 1_000, b"fits").is_ok());

        // Duplicate sequence rejected
        assert_eq!(
            ring.track_sent(999, 1_001, b"dup"),
            Err(RetransmitError::DuplicateSequence(999))
        );

        // Oversized payload rejected
        assert_eq!(ring.ack_window(999, 0), 1);
        let oversized = [0xAAu8; MAX_FRAME_BYTES + 1];
        assert_eq!(
            ring.track_sent(1000, 1_002, &oversized),
            Err(RetransmitError::PayloadTooLarge {
                len: MAX_FRAME_BYTES + 1,
                max: MAX_FRAME_BYTES,
            })
        );
    }

    #[test]
    fn test_zero_reallocation_pointer_stability() {
        let mut ring = RetransmitRing::new();
        let ptr_before = ring.slots_ptr();
        let cap_before = ring.capacity();
        assert_eq!(cap_before, MAX_PENDING_RETRANSMITS);

        let payload = [0x5Au8; MAX_FRAME_BYTES];
        for seq in 0..(MAX_PENDING_RETRANSMITS as u16) {
            ring.track_sent(seq, 500, &payload).unwrap();
        }
        let mut out = [0usize; 16];
        let _ = ring.collect_expired(600, 50, 3, &mut out);
        let _ = ring.ack_window(63, u64::MAX);
        for seq in 100..132 {
            ring.track_sent(seq, 700, &payload[..128]).unwrap();
        }

        assert_eq!(ring.slots_ptr(), ptr_before);
        assert_eq!(ring.capacity(), cap_before);
    }
}

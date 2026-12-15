//! Zero-allocation, pre-allocated fixed-slot UDP snapshot fragment reassembler
//! for oversized multi-MTU 300-player snapshots.

pub const MAX_FRAGMENTS: usize = 64;
pub const DEFAULT_MAX_SLOTS: usize = 64;
pub const DEFAULT_MAX_FRAGMENT_PAYLOAD: usize = 1200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FragmentError {
    InvalidFragCount { frag_count: u8 },
    FragIndexOutOfBounds { frag_idx: u8, frag_count: u8 },
    PayloadTooLarge { len: usize, max: usize },
    InconsistentFragCount { msg_id: u32, expected: u8, got: u8 },
    NoSlotsAvailable,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReassemblyStatus<'a> {
    Pending { received: u32, total: u8 },
    Duplicate,
    Complete(&'a [u8]),
}

#[derive(Debug)]
struct FragmentSlot {
    active: bool,
    msg_id: u32,
    frag_count: u8,
    received_mask: u64,
    last_touched_seq: u64,
    frag_lens: [u32; MAX_FRAGMENTS],
    buf: Vec<u8>,
}

impl FragmentSlot {
    fn new(max_fragment_payload: usize) -> Self {
        let total_cap = max_fragment_payload.saturating_mul(MAX_FRAGMENTS);
        Self {
            active: false,
            msg_id: 0,
            frag_count: 0,
            received_mask: 0,
            last_touched_seq: 0,
            frag_lens: [0; MAX_FRAGMENTS],
            buf: vec![0u8; total_cap],
        }
    }

    fn reset(&mut self) {
        self.active = false;
        self.msg_id = 0;
        self.frag_count = 0;
        self.received_mask = 0;
        self.last_touched_seq = 0;
    }
}

impl Clone for FragmentSlot {
    fn clone(&self) -> Self {
        let mut buf = Vec::with_capacity(self.buf.capacity());
        buf.extend_from_slice(&self.buf);
        Self {
            active: self.active,
            msg_id: self.msg_id,
            frag_count: self.frag_count,
            received_mask: self.received_mask,
            last_touched_seq: self.last_touched_seq,
            frag_lens: self.frag_lens,
            buf,
        }
    }
}

#[derive(Debug)]
pub struct UdpFragmentReassembler {
    max_fragment_payload: usize,
    access_seq: u64,
    slots: Vec<FragmentSlot>,
    output_scratch: Vec<u8>,
}

impl Clone for UdpFragmentReassembler {
    fn clone(&self) -> Self {
        let mut slots = Vec::with_capacity(self.slots.capacity());
        slots.extend(self.slots.iter().cloned());
        let mut output_scratch = Vec::with_capacity(self.output_scratch.capacity());
        output_scratch.extend_from_slice(&self.output_scratch);
        Self {
            max_fragment_payload: self.max_fragment_payload,
            access_seq: self.access_seq,
            slots,
            output_scratch,
        }
    }
}

impl Default for UdpFragmentReassembler {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_SLOTS, DEFAULT_MAX_FRAGMENT_PAYLOAD)
    }
}

impl UdpFragmentReassembler {
    pub fn new(max_slots: usize, max_fragment_payload: usize) -> Self {
        let mut slots = Vec::with_capacity(max_slots);
        for _ in 0..max_slots {
            slots.push(FragmentSlot::new(max_fragment_payload));
        }
        let output_cap = max_fragment_payload.saturating_mul(MAX_FRAGMENTS);
        Self {
            max_fragment_payload,
            access_seq: 0,
            slots,
            output_scratch: Vec::with_capacity(output_cap),
        }
    }

    pub fn slot_capacity(&self) -> usize {
        self.slots.capacity()
    }

    pub fn active_slots(&self) -> usize {
        self.slots.iter().filter(|s| s.active).count()
    }

    pub fn output_scratch_capacity(&self) -> usize {
        self.output_scratch.capacity()
    }

    pub fn slot_buffer_capacities(&self) -> Vec<usize> {
        self.slots.iter().map(|s| s.buf.capacity()).collect()
    }

    pub fn has_msg(&self, msg_id: u32) -> bool {
        self.slots.iter().any(|s| s.active && s.msg_id == msg_id)
    }

    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            slot.reset();
        }
        self.output_scratch.clear();
    }

    pub fn ingest_fragment(
        &mut self,
        msg_id: u32,
        frag_idx: u8,
        frag_count: u8,
        payload: &[u8],
    ) -> Result<ReassemblyStatus<'_>, FragmentError> {
        if frag_count == 0 || usize::from(frag_count) > MAX_FRAGMENTS {
            return Err(FragmentError::InvalidFragCount { frag_count });
        }
        if frag_idx >= frag_count {
            return Err(FragmentError::FragIndexOutOfBounds {
                frag_idx,
                frag_count,
            });
        }
        if payload.len() > self.max_fragment_payload {
            return Err(FragmentError::PayloadTooLarge {
                len: payload.len(),
                max: self.max_fragment_payload,
            });
        }

        let existing_slot_idx = self
            .slots
            .iter()
            .position(|s| s.active && s.msg_id == msg_id);

        if let Some(idx) = existing_slot_idx {
            let expected = self.slots[idx].frag_count;
            if expected != frag_count {
                return Err(FragmentError::InconsistentFragCount {
                    msg_id,
                    expected,
                    got: frag_count,
                });
            }
        }

        if frag_count == 1 {
            self.output_scratch.clear();
            self.output_scratch.extend_from_slice(payload);
            return Ok(ReassemblyStatus::Complete(&self.output_scratch));
        }

        if self.slots.is_empty() {
            return Err(FragmentError::NoSlotsAvailable);
        }

        let slot_idx = if let Some(idx) = existing_slot_idx {
            self.access_seq = self.access_seq.wrapping_add(1);
            self.slots[idx].last_touched_seq = self.access_seq;

            let bit = 1u64 << frag_idx;
            if self.slots[idx].received_mask & bit != 0 {
                return Ok(ReassemblyStatus::Duplicate);
            }
            idx
        } else {
            let idx = self
                .slots
                .iter()
                .position(|s| !s.active)
                .unwrap_or_else(|| {
                    self.slots
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, s)| s.last_touched_seq)
                        .map(|(i, _)| i)
                        .unwrap_or(0)
                });

            self.access_seq = self.access_seq.wrapping_add(1);
            let slot = &mut self.slots[idx];
            slot.active = true;
            slot.msg_id = msg_id;
            slot.frag_count = frag_count;
            slot.received_mask = 0;
            slot.last_touched_seq = self.access_seq;
            idx
        };

        let offset = usize::from(frag_idx) * self.max_fragment_payload;
        let payload_len = payload.len();
        let slot = &mut self.slots[slot_idx];
        slot.buf[offset..offset + payload_len].copy_from_slice(payload);
        slot.frag_lens[usize::from(frag_idx)] = payload_len as u32;
        slot.received_mask |= 1u64 << frag_idx;

        let expected_mask = if usize::from(frag_count) == MAX_FRAGMENTS {
            u64::MAX
        } else {
            (1u64 << frag_count) - 1
        };

        if slot.received_mask == expected_mask {
            self.output_scratch.clear();
            for i in 0..usize::from(frag_count) {
                let start = i * self.max_fragment_payload;
                let len = slot.frag_lens[i] as usize;
                self.output_scratch
                    .extend_from_slice(&slot.buf[start..start + len]);
            }
            slot.reset();
            Ok(ReassemblyStatus::Complete(&self.output_scratch))
        } else {
            Ok(ReassemblyStatus::Pending {
                received: slot.received_mask.count_ones(),
                total: frag_count,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reassembles_out_of_order_multi_mtu_snapshot() {
        let mut reassembler = UdpFragmentReassembler::new(8, 128);
        // Simulate a 4-fragment oversized snapshot (last fragment shorter than MTU)
        let f0 = vec![0x10u8; 128];
        let f1 = vec![0x20u8; 128];
        let f2 = vec![0x30u8; 128];
        let f3 = vec![0x40u8; 45];

        let mut expected = Vec::new();
        expected.extend_from_slice(&f0);
        expected.extend_from_slice(&f1);
        expected.extend_from_slice(&f2);
        expected.extend_from_slice(&f3);

        assert_eq!(
            reassembler.ingest_fragment(101, 2, 4, &f2),
            Ok(ReassemblyStatus::Pending {
                received: 1,
                total: 4
            })
        );
        assert_eq!(
            reassembler.ingest_fragment(101, 0, 4, &f0),
            Ok(ReassemblyStatus::Pending {
                received: 2,
                total: 4
            })
        );
        assert_eq!(
            reassembler.ingest_fragment(101, 3, 4, &f3),
            Ok(ReassemblyStatus::Pending {
                received: 3,
                total: 4
            })
        );

        let result = reassembler.ingest_fragment(101, 1, 4, &f1).unwrap();
        assert_eq!(result, ReassemblyStatus::Complete(expected.as_slice()));
        assert_eq!(reassembler.active_slots(), 0);
        assert!(!reassembler.has_msg(101));
    }

    #[test]
    fn single_fragment_message_completes_immediately() {
        let mut reassembler = UdpFragmentReassembler::new(4, 64);
        let payload = b"single-mtu-snapshot";
        let result = reassembler.ingest_fragment(7, 0, 1, payload).unwrap();
        assert_eq!(result, ReassemblyStatus::Complete(payload.as_slice()));
        assert_eq!(reassembler.active_slots(), 0);
    }

    #[test]
    fn duplicate_fragment_is_idempotent() {
        let mut reassembler = UdpFragmentReassembler::new(4, 64);
        let f0 = vec![0xAAu8; 64];
        let f1 = vec![0xBBu8; 32];

        assert_eq!(
            reassembler.ingest_fragment(42, 0, 2, &f0),
            Ok(ReassemblyStatus::Pending {
                received: 1,
                total: 2
            })
        );
        // Re-deliver fragment 0 (even with mutated bytes, should be ignored idempotently)
        let bogus_dup = vec![0xFFu8; 64];
        assert_eq!(
            reassembler.ingest_fragment(42, 0, 2, &bogus_dup),
            Ok(ReassemblyStatus::Duplicate)
        );
        assert_eq!(reassembler.active_slots(), 1);

        let mut expected = Vec::new();
        expected.extend_from_slice(&f0);
        expected.extend_from_slice(&f1);
        assert_eq!(
            reassembler.ingest_fragment(42, 1, 2, &f1),
            Ok(ReassemblyStatus::Complete(expected.as_slice()))
        );
    }

    #[test]
    fn rejects_malformed_and_inconsistent_frag_count_and_oob() {
        let mut reassembler = UdpFragmentReassembler::new(4, 64);

        // frag_count == 0
        assert_eq!(
            reassembler.ingest_fragment(1, 0, 0, b"abc"),
            Err(FragmentError::InvalidFragCount { frag_count: 0 })
        );

        // frag_count > MAX_FRAGMENTS (64)
        assert_eq!(
            reassembler.ingest_fragment(1, 0, 65, b"abc"),
            Err(FragmentError::InvalidFragCount { frag_count: 65 })
        );

        // frag_idx >= frag_count
        assert_eq!(
            reassembler.ingest_fragment(1, 3, 3, b"abc"),
            Err(FragmentError::FragIndexOutOfBounds {
                frag_idx: 3,
                frag_count: 3
            })
        );

        // payload > max_fragment_payload
        let oversized = vec![0u8; 65];
        assert_eq!(
            reassembler.ingest_fragment(1, 0, 2, &oversized),
            Err(FragmentError::PayloadTooLarge { len: 65, max: 64 })
        );

        // Inconsistent frag_count for existing msg_id
        assert_eq!(
            reassembler.ingest_fragment(9, 0, 3, b"part0"),
            Ok(ReassemblyStatus::Pending {
                received: 1,
                total: 3
            })
        );
        assert_eq!(
            reassembler.ingest_fragment(9, 1, 4, b"part1"),
            Err(FragmentError::InconsistentFragCount {
                msg_id: 9,
                expected: 3,
                got: 4
            })
        );
        assert_eq!(reassembler.active_slots(), 1);
    }

    #[test]
    fn evicts_oldest_slot_when_full() {
        let mut reassembler = UdpFragmentReassembler::new(2, 64);

        assert_eq!(
            reassembler.ingest_fragment(10, 0, 2, b"m10-f0"),
            Ok(ReassemblyStatus::Pending {
                received: 1,
                total: 2
            })
        );
        assert_eq!(
            reassembler.ingest_fragment(20, 0, 2, b"m20-f0"),
            Ok(ReassemblyStatus::Pending {
                received: 1,
                total: 2
            })
        );
        assert_eq!(reassembler.active_slots(), 2);

        // Touch msg 10 again so msg 20 becomes the oldest-touched slot
        assert_eq!(
            reassembler.ingest_fragment(10, 0, 2, b"m10-f0"),
            Ok(ReassemblyStatus::Duplicate)
        );

        // Inserting msg 30 must evict msg 20
        assert_eq!(
            reassembler.ingest_fragment(30, 0, 2, b"m30-f0"),
            Ok(ReassemblyStatus::Pending {
                received: 1,
                total: 2
            })
        );
        assert_eq!(reassembler.active_slots(), 2);
        assert!(reassembler.has_msg(10));
        assert!(!reassembler.has_msg(20));
        assert!(reassembler.has_msg(30));

        // Msg 10 can still complete cleanly
        assert_eq!(
            reassembler.ingest_fragment(10, 1, 2, b"m10-f1"),
            Ok(ReassemblyStatus::Complete(b"m10-f0m10-f1"))
        );
    }

    #[test]
    fn supports_max_64_fragments() {
        let mut reassembler = UdpFragmentReassembler::new(2, 8);
        let mut expected = Vec::new();
        for i in 0..64u8 {
            let chunk = [i; 8];
            expected.extend_from_slice(&chunk);
            let res = reassembler.ingest_fragment(500, i, 64, &chunk).unwrap();
            if i < 63 {
                assert_eq!(
                    res,
                    ReassemblyStatus::Pending {
                        received: u32::from(i) + 1,
                        total: 64
                    }
                );
            } else {
                assert_eq!(res, ReassemblyStatus::Complete(expected.as_slice()));
            }
        }
    }

    #[test]
    fn clone_preserves_full_preallocated_capacity() {
        let mut original = UdpFragmentReassembler::new(4, 256);
        let orig_slot_cap = original.slot_capacity();
        let orig_scratch_cap = original.output_scratch_capacity();
        let orig_buf_caps = original.slot_buffer_capacities();

        assert_eq!(orig_slot_cap, 4);
        assert_eq!(orig_scratch_cap, 256 * MAX_FRAGMENTS);
        assert!(orig_buf_caps.iter().all(|&c| c == 256 * MAX_FRAGMENTS));

        // Even with partial state and empty output_scratch, Clone must preserve full capacities
        let _ = original.ingest_fragment(77, 0, 3, b"hello");
        let mut cloned = original.clone();

        assert_eq!(cloned.slot_capacity(), orig_slot_cap);
        assert_eq!(cloned.output_scratch_capacity(), orig_scratch_cap);
        assert_eq!(cloned.slot_buffer_capacities(), orig_buf_caps);
        assert!(cloned.has_msg(77));

        // Verify cloned reassembler completes independently without reallocating
        assert_eq!(
            cloned.ingest_fragment(77, 1, 3, b" "),
            Ok(ReassemblyStatus::Pending {
                received: 2,
                total: 3
            })
        );
        assert_eq!(
            cloned.ingest_fragment(77, 2, 3, b"world"),
            Ok(ReassemblyStatus::Complete(b"hello world"))
        );
        assert_eq!(cloned.output_scratch_capacity(), orig_scratch_cap);
        assert!(original.has_msg(77));
    }

    #[test]
    fn rejects_single_fragment_when_active_msg_has_different_frag_count() {
        let mut reassembler = UdpFragmentReassembler::new(4, 64);

        assert_eq!(
            reassembler.ingest_fragment(9, 0, 3, b"a"),
            Ok(ReassemblyStatus::Pending {
                received: 1,
                total: 3
            })
        );
        assert_eq!(
            reassembler.ingest_fragment(9, 0, 1, b"x"),
            Err(FragmentError::InconsistentFragCount {
                msg_id: 9,
                expected: 3,
                got: 1
            })
        );
        assert_eq!(reassembler.active_slots(), 1);
        assert!(reassembler.has_msg(9));
    }

    #[test]
    fn single_fragment_completes_immediately_with_zero_slots() {
        let mut reassembler = UdpFragmentReassembler::new(0, 64);
        let payload = b"zero-slot-single";
        assert_eq!(
            reassembler.ingest_fragment(7, 0, 1, payload),
            Ok(ReassemblyStatus::Complete(payload.as_slice()))
        );
        assert_eq!(
            reassembler.ingest_fragment(8, 0, 2, b"multi"),
            Err(FragmentError::NoSlotsAvailable)
        );
    }
}

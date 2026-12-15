//! Zero-allocation, pre-allocated fixed-capacity ring-based UDP jitter buffer
//! for smoothing 60Hz packet arrival bursts in `Dedicated-Server` / `Control-Plane`.

/// Outcome of pushing a sequenced packet into [`UdpJitterBuffer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushOutcome {
    /// Packet was accepted into the buffer.
    Accepted,
    /// Packet sequence was already buffered.
    Duplicate,
    /// Packet arrived behind the active playback/consumer window and was dropped.
    Late,
    /// Buffer is at capacity or the sequence is beyond the active window.
    Full,
}

#[derive(Debug, Clone)]
struct SlotEntry<T> {
    seq: u32,
    payload: T,
}

/// Pre-allocated fixed-capacity ring-based UDP jitter buffer.
///
/// Uses wrap-safe `u32` sequence arithmetic and a fixed-capacity slot array
/// so hot-path `push`, `pop_next`, and `clear` perform zero heap allocations.
#[derive(Debug)]
pub struct UdpJitterBuffer<T> {
    slots: Vec<Option<SlotEntry<T>>>,
    cap: usize,
    target_depth: usize,
    head: usize,
    len: usize,
    next_seq: u32,
    highest_seq: u32,
    initialized: bool,
    primed: bool,
    has_popped: bool,
    dropped_late: u64,
}

impl<T: Clone> Clone for UdpJitterBuffer<T> {
    fn clone(&self) -> Self {
        let mut slots = Vec::with_capacity(self.cap);
        slots.extend(self.slots.iter().cloned());
        Self {
            slots,
            cap: self.cap,
            target_depth: self.target_depth,
            head: self.head,
            len: self.len,
            next_seq: self.next_seq,
            highest_seq: self.highest_seq,
            initialized: self.initialized,
            primed: self.primed,
            has_popped: self.has_popped,
            dropped_late: self.dropped_late,
        }
    }
}

impl<T> UdpJitterBuffer<T> {
    /// Creates a new jitter buffer with fixed capacity `cap` and initial priming `target_depth`.
    pub fn with_capacity(cap: usize, target_depth: usize) -> Self {
        let mut slots = Vec::with_capacity(cap);
        slots.resize_with(cap, || None);
        Self {
            slots,
            cap,
            target_depth: target_depth.min(cap),
            head: 0,
            len: 0,
            next_seq: 0,
            highest_seq: 0,
            initialized: false,
            primed: false,
            has_popped: false,
            dropped_late: 0,
        }
    }

    /// Pushes a sequenced packet into the pre-allocated ring buffer.
    pub fn push(&mut self, seq: u32, payload: T) -> PushOutcome {
        if self.cap == 0 {
            return PushOutcome::Full;
        }

        if !self.initialized {
            self.initialized = true;
            self.next_seq = seq;
            self.highest_seq = seq;
            self.head = 0;
            self.slots[0] = Some(SlotEntry { seq, payload });
            self.len = 1;
            if self.len >= self.target_depth {
                self.primed = true;
            }
            return PushOutcome::Accepted;
        }

        let diff = seq.wrapping_sub(self.next_seq) as i32;
        if diff < 0 {
            // Allow rewinding next_seq during initial pre-priming burst if the
            // full span [seq, highest_seq] fits within capacity.
            let span = self.highest_seq.wrapping_sub(seq) as usize;
            if !self.has_popped && !self.primed && span < self.cap {
                let behind = self.next_seq.wrapping_sub(seq) as usize;
                self.next_seq = seq;
                self.head = (self.head + self.cap - (behind % self.cap)) % self.cap;
                self.slots[self.head] = Some(SlotEntry { seq, payload });
                self.len += 1;
                if self.len >= self.target_depth {
                    self.primed = true;
                }
                return PushOutcome::Accepted;
            }
            self.dropped_late = self.dropped_late.saturating_add(1);
            return PushOutcome::Late;
        }

        let mut offset = seq.wrapping_sub(self.next_seq) as usize;
        if offset >= self.cap {
            if self.len == 0 {
                // Buffer is empty after draining; re-anchor window to the new sequence.
                self.next_seq = seq;
                self.head = 0;
                offset = 0;
            } else {
                // Advance past empty leading slots (lost packets) without evicting buffered data.
                while offset >= self.cap && self.slots[self.head].is_none() {
                    self.head = (self.head + 1) % self.cap;
                    self.next_seq = self.next_seq.wrapping_add(1);
                    offset -= 1;
                }
                if offset >= self.cap {
                    if !self.primed {
                        // Exhausting the initial sequence window while unprimed indicates
                        // startup packet loss; prime now so playback can drain and advance.
                        self.primed = true;
                    }
                    return PushOutcome::Full;
                }
            }
        }

        let idx = (self.head + offset) % self.cap;
        if self.slots[idx].is_some() {
            return PushOutcome::Duplicate;
        }

        self.slots[idx] = Some(SlotEntry { seq, payload });
        self.len += 1;
        if (seq.wrapping_sub(self.highest_seq) as i32) > 0 {
            self.highest_seq = seq;
        }
        if self.len >= self.target_depth {
            self.primed = true;
        }
        PushOutcome::Accepted
    }

    /// Pops the next in-order packet once initial priming depth is reached.
    pub fn pop_next(&mut self) -> Option<(u32, T)> {
        if self.cap == 0 || !self.primed {
            return None;
        }

        let entry = self.slots[self.head].take()?;
        self.head = (self.head + 1) % self.cap;
        self.next_seq = self.next_seq.wrapping_add(1);
        self.len -= 1;
        self.has_popped = true;
        Some((entry.seq, entry.payload))
    }

    /// Returns the number of buffered packets currently stored.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if the buffer contains no packets.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the fixed pre-allocated slot capacity.
    pub fn capacity(&self) -> usize {
        self.cap
    }

    /// Returns the initial priming depth threshold.
    pub fn target_depth(&self) -> usize {
        self.target_depth
    }

    /// Returns the total count of late/stale packets dropped.
    pub fn dropped_late(&self) -> u64 {
        self.dropped_late
    }

    /// Returns `true` once the buffer has reached `target_depth` and started releasing packets.
    pub fn is_primed(&self) -> bool {
        self.primed
    }

    /// Clears all buffered state while preserving the full pre-allocated capacity.
    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = None;
        }
        self.head = 0;
        self.len = 0;
        self.next_seq = 0;
        self.highest_seq = 0;
        self.initialized = false;
        self.primed = false;
        self.has_popped = false;
        self.dropped_late = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_order_priming_holds_until_target_depth_then_releases() {
        let mut buf = UdpJitterBuffer::with_capacity(8, 3);
        assert_eq!(buf.capacity(), 8);
        assert_eq!(buf.target_depth(), 3);
        assert_eq!(buf.len(), 0);
        assert!(buf.is_empty());
        assert!(!buf.is_primed());

        assert_eq!(buf.push(10, "p10"), PushOutcome::Accepted);
        assert_eq!(buf.len(), 1);
        assert_eq!(buf.pop_next(), None);

        assert_eq!(buf.push(11, "p11"), PushOutcome::Accepted);
        assert_eq!(buf.len(), 2);
        assert_eq!(buf.pop_next(), None);

        assert_eq!(buf.push(12, "p12"), PushOutcome::Accepted);
        assert_eq!(buf.len(), 3);
        assert!(buf.is_primed());

        assert_eq!(buf.pop_next(), Some((10, "p10")));
        assert_eq!(buf.pop_next(), Some((11, "p11")));
        assert_eq!(buf.pop_next(), Some((12, "p12")));
        assert_eq!(buf.pop_next(), None);
        assert!(buf.is_empty());

        // Once primed, a single new packet releases immediately.
        assert_eq!(buf.push(13, "p13"), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((13, "p13")));
    }

    #[test]
    fn out_of_order_reordering_during_and_after_priming() {
        let mut buf = UdpJitterBuffer::with_capacity(8, 3);

        // First packet arrives out of order (102 before 100 and 101).
        assert_eq!(buf.push(102, "p102"), PushOutcome::Accepted);
        assert_eq!(buf.push(100, "p100"), PushOutcome::Accepted);
        assert_eq!(buf.push(101, "p101"), PushOutcome::Accepted);

        assert_eq!(buf.pop_next(), Some((100, "p100")));
        assert_eq!(buf.pop_next(), Some((101, "p101")));
        assert_eq!(buf.pop_next(), Some((102, "p102")));

        // Post-priming gap: 104 arrives before 103.
        assert_eq!(buf.push(104, "p104"), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), None);
        assert_eq!(buf.push(103, "p103"), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((103, "p103")));
        assert_eq!(buf.pop_next(), Some((104, "p104")));
    }

    #[test]
    fn duplicate_and_late_rejection_and_accounting() {
        let mut buf = UdpJitterBuffer::with_capacity(6, 2);

        assert_eq!(buf.push(1, "a"), PushOutcome::Accepted);
        assert_eq!(buf.push(1, "a_dup"), PushOutcome::Duplicate);
        assert_eq!(buf.len(), 1);
        assert_eq!(buf.dropped_late(), 0);

        assert_eq!(buf.push(2, "b"), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((1, "a")));

        // Packet 1 is now behind next_seq (2) -> Late.
        assert_eq!(buf.push(1, "a_late"), PushOutcome::Late);
        assert_eq!(buf.push(0, "zero_late"), PushOutcome::Late);
        assert_eq!(buf.dropped_late(), 2);

        // Duplicate of still-buffered packet 2 -> Duplicate, not Late.
        assert_eq!(buf.push(2, "b_dup"), PushOutcome::Duplicate);
        assert_eq!(buf.dropped_late(), 2);
    }

    #[test]
    fn full_rejection_when_capacity_reached() {
        let mut buf = UdpJitterBuffer::with_capacity(4, 2);

        assert_eq!(buf.push(0, 0), PushOutcome::Accepted);
        assert_eq!(buf.push(1, 1), PushOutcome::Accepted);
        assert_eq!(buf.push(2, 2), PushOutcome::Accepted);
        assert_eq!(buf.push(3, 3), PushOutcome::Accepted);
        assert_eq!(buf.len(), 4);

        assert_eq!(buf.push(4, 4), PushOutcome::Full);
        assert_eq!(buf.len(), 4);

        assert_eq!(buf.pop_next(), Some((0, 0)));
        assert_eq!(buf.push(4, 4), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((1, 1)));
        assert_eq!(buf.pop_next(), Some((2, 2)));
        assert_eq!(buf.pop_next(), Some((3, 3)));
        assert_eq!(buf.pop_next(), Some((4, 4)));
    }

    #[test]
    fn wraparound_sequences_with_non_power_of_two_capacity() {
        // Non-power-of-two capacity (6) verifies ring indexing does not collide on u32 wraparound.
        let mut buf = UdpJitterBuffer::with_capacity(6, 3);

        let s0 = u32::MAX - 1;
        let s1 = u32::MAX;
        let s2 = 0;
        let s3 = 1;

        assert_eq!(buf.push(s2, "zero"), PushOutcome::Accepted);
        assert_eq!(buf.push(s0, "max_minus_1"), PushOutcome::Accepted);
        assert_eq!(buf.push(s3, "one"), PushOutcome::Accepted);
        assert_eq!(buf.push(s1, "max"), PushOutcome::Accepted);

        assert_eq!(buf.pop_next(), Some((s0, "max_minus_1")));
        assert_eq!(buf.pop_next(), Some((s1, "max")));
        assert_eq!(buf.pop_next(), Some((s2, "zero")));
        assert_eq!(buf.pop_next(), Some((s3, "one")));
        assert_eq!(buf.pop_next(), None);

        // Late packet from before wraparound is rejected.
        assert_eq!(buf.push(u32::MAX - 2, "stale"), PushOutcome::Late);
        assert_eq!(buf.dropped_late(), 1);
    }

    #[test]
    fn clear_and_clone_preserve_preallocated_capacity() {
        let mut buf = UdpJitterBuffer::with_capacity(16, 4);
        for seq in 0..4 {
            assert_eq!(buf.push(seq, seq * 10), PushOutcome::Accepted);
        }
        assert_eq!(buf.pop_next(), Some((0, 0)));
        assert_eq!(buf.push(0, 99), PushOutcome::Late);
        assert_eq!(buf.dropped_late(), 1);

        let cloned = buf.clone();
        assert_eq!(cloned.capacity(), 16);
        assert_eq!(cloned.slots.capacity(), 16);
        assert_eq!(cloned.len(), 3);
        assert_eq!(cloned.dropped_late(), 1);

        buf.clear();
        assert_eq!(buf.capacity(), 16);
        assert_eq!(buf.slots.capacity(), 16);
        assert_eq!(buf.len(), 0);
        assert!(buf.is_empty());
        assert!(!buf.is_primed());
        assert_eq!(buf.dropped_late(), 0);

        // Buffer is reusable with new sequence origin after clear().
        assert_eq!(buf.push(500, 5000), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), None);
        assert_eq!(buf.push(501, 5010), PushOutcome::Accepted);
        assert_eq!(buf.push(502, 5020), PushOutcome::Accepted);
        assert_eq!(buf.push(503, 5030), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((500, 5000)));
    }

    #[test]
    fn empty_slot_skipping_and_large_jump_recovery() {
        let mut buf = UdpJitterBuffer::with_capacity(4, 2);
        assert_eq!(buf.push(1, "p1"), PushOutcome::Accepted);
        assert_eq!(buf.push(2, "p2"), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((1, "p1")));
        assert_eq!(buf.pop_next(), Some((2, "p2")));

        // Packet 3 is lost; 4, 5, 6 arrive, then 7 arrives -> skips empty slot 3.
        assert_eq!(buf.push(4, "p4"), PushOutcome::Accepted);
        assert_eq!(buf.push(5, "p5"), PushOutcome::Accepted);
        assert_eq!(buf.push(6, "p6"), PushOutcome::Accepted);
        assert_eq!(buf.push(7, "p7"), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((4, "p4")));
        assert_eq!(buf.pop_next(), Some((5, "p5")));
        assert_eq!(buf.pop_next(), Some((6, "p6")));
        assert_eq!(buf.pop_next(), Some((7, "p7")));

        // Empty buffer re-anchors on large forward sequence jump.
        assert_eq!(buf.push(1000, "p1000"), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((1000, "p1000")));
    }

    #[test]
    fn priming_recovers_from_packet_loss_when_window_exhausted() {
        // Normal no-loss priming with capacity 4 and target depth 4.
        let mut normal = UdpJitterBuffer::with_capacity(4, 4);
        assert_eq!(normal.push(0, "p0"), PushOutcome::Accepted);
        assert_eq!(normal.push(1, "p1"), PushOutcome::Accepted);
        assert_eq!(normal.push(2, "p2"), PushOutcome::Accepted);
        assert!(!normal.is_primed());
        assert_eq!(normal.pop_next(), None);
        assert_eq!(normal.push(3, "p3"), PushOutcome::Accepted);
        assert!(normal.is_primed());
        assert_eq!(normal.pop_next(), Some((0, "p0")));
        assert_eq!(normal.pop_next(), Some((1, "p1")));
        assert_eq!(normal.pop_next(), Some((2, "p2")));
        assert_eq!(normal.pop_next(), Some((3, "p3")));

        // Packet-loss priming: 0, 2, 3 arrive (1 lost), then 4 exhausts the window.
        let mut buf = UdpJitterBuffer::with_capacity(4, 4);
        assert_eq!(buf.push(0, "p0"), PushOutcome::Accepted);
        assert_eq!(buf.push(2, "p2"), PushOutcome::Accepted);
        assert_eq!(buf.push(3, "p3"), PushOutcome::Accepted);
        assert!(!buf.is_primed());
        assert_eq!(buf.pop_next(), None);

        // Forward arrival 4 exhausts the window and triggers startup recovery.
        assert_eq!(buf.push(4, "p4"), PushOutcome::Full);
        assert!(buf.is_primed());
        assert_eq!(buf.pop_next(), Some((0, "p0")));
        assert_eq!(buf.pop_next(), None);

        // Subsequent forward arrival skips lost packet 1 and continues playback.
        assert_eq!(buf.push(5, "p5"), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((2, "p2")));
        assert_eq!(buf.pop_next(), Some((3, "p3")));
        assert_eq!(buf.pop_next(), None);
        assert_eq!(buf.push(6, "p6"), PushOutcome::Accepted);
        assert_eq!(buf.push(7, "p7"), PushOutcome::Accepted);
        assert_eq!(buf.push(8, "p8"), PushOutcome::Accepted);
        assert_eq!(buf.pop_next(), Some((5, "p5")));
        assert_eq!(buf.pop_next(), Some((6, "p6")));
        assert_eq!(buf.pop_next(), Some((7, "p7")));
        assert_eq!(buf.pop_next(), Some((8, "p8")));
    }

    #[test]
    fn zero_capacity_buffer_handles_operations_safely() {
        let mut buf: UdpJitterBuffer<u32> = UdpJitterBuffer::with_capacity(0, 2);
        assert_eq!(buf.capacity(), 0);
        assert_eq!(buf.push(0, 42), PushOutcome::Full);
        assert_eq!(buf.pop_next(), None);
        buf.clear();
        assert_eq!(buf.capacity(), 0);
    }
}

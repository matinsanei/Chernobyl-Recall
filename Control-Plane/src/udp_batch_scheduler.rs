//! Zero-allocation per-tick UDP egress fair-queue & batch-pacing scheduler.
//!
//! Uses a fixed pre-allocated `[bool; MAX_OBSERVERS]` pending-bitmap and
//! round-robin cursor wrap-around to emit observer indices per tick into a
//! caller-provided `&mut [usize]` without heap allocation or tail starvation.

/// Maximum number of observers tracked per lobby tick.
pub const MAX_OBSERVERS: usize = 300;

/// Maximum number of observer datagrams emitted in a single batch.
pub const MAX_BATCH_SIZE: usize = 64;

/// Zero-allocation per-tick UDP egress fair-queue & batch-pacing scheduler.
#[derive(Debug, Clone)]
pub struct UdpEgressScheduler {
    pending: [bool; MAX_OBSERVERS],
    pending_bytes: [usize; MAX_OBSERVERS],
    pending_count: usize,
    cursor: usize,
    max_packets_per_tick: usize,
    max_bytes_per_tick: usize,
}

impl Default for UdpEgressScheduler {
    fn default() -> Self {
        Self::new(MAX_BATCH_SIZE, usize::MAX)
    }
}

impl UdpEgressScheduler {
    /// Creates a new scheduler with the given per-tick packet and byte budgets.
    #[must_use]
    pub const fn new(max_packets_per_tick: usize, max_bytes_per_tick: usize) -> Self {
        Self {
            pending: [false; MAX_OBSERVERS],
            pending_bytes: [0; MAX_OBSERVERS],
            pending_count: 0,
            cursor: 0,
            max_packets_per_tick,
            max_bytes_per_tick,
        }
    }

    /// Updates the per-tick packet and byte pacing budgets.
    pub fn set_budgets(&mut self, max_packets_per_tick: usize, max_bytes_per_tick: usize) {
        self.max_packets_per_tick = max_packets_per_tick;
        self.max_bytes_per_tick = max_bytes_per_tick;
    }

    /// Clears all pending observer marks and resets the round-robin cursor.
    pub fn clear(&mut self) {
        self.pending = [false; MAX_OBSERVERS];
        self.pending_bytes = [0; MAX_OBSERVERS];
        self.pending_count = 0;
        self.cursor = 0;
    }

    /// Marks `observer_idx` as having a pending egress datagram of `packet_bytes`.
    ///
    /// Returns `true` if newly marked, `false` if already pending (deduplicated)
    /// or if `observer_idx >= MAX_OBSERVERS`.
    pub fn mark_pending(&mut self, observer_idx: usize, packet_bytes: usize) -> bool {
        if observer_idx >= MAX_OBSERVERS {
            return false;
        }
        if self.pending[observer_idx] {
            self.pending_bytes[observer_idx] = self.pending_bytes[observer_idx].max(packet_bytes);
            return false;
        }
        self.pending[observer_idx] = true;
        self.pending_bytes[observer_idx] = packet_bytes;
        self.pending_count += 1;
        true
    }

    /// Drains up to `min(max_packets_per_tick, MAX_BATCH_SIZE, out.len())` pending
    /// observer indices into `out` while respecting `max_bytes_per_tick`.
    ///
    /// Returns the number of observer indices written to `out`.
    pub fn drain_batch(&mut self, out: &mut [usize]) -> usize {
        let max_packets = self.max_packets_per_tick.min(MAX_BATCH_SIZE).min(out.len());
        if max_packets == 0 || self.max_bytes_per_tick == 0 || self.pending_count == 0 {
            return 0;
        }

        let mut emitted = 0;
        let mut bytes_used = 0usize;
        let start = self.cursor % MAX_OBSERVERS;
        let mut next_cursor = start;

        for offset in 0..MAX_OBSERVERS {
            let idx = (start + offset) % MAX_OBSERVERS;
            if !self.pending[idx] {
                continue;
            }

            let pkt_bytes = self.pending_bytes[idx];
            if pkt_bytes > self.max_bytes_per_tick {
                continue;
            }

            match bytes_used.checked_add(pkt_bytes) {
                Some(new_bytes) if new_bytes <= self.max_bytes_per_tick => {
                    bytes_used = new_bytes;
                }
                _ => {
                    next_cursor = idx;
                    break;
                }
            }

            out[emitted] = idx;
            emitted += 1;
            self.pending[idx] = false;
            self.pending_bytes[idx] = 0;
            self.pending_count -= 1;
            next_cursor = (idx + 1) % MAX_OBSERVERS;

            if emitted == max_packets {
                break;
            }
        }

        self.cursor = next_cursor;
        emitted
    }

    /// Returns the number of observers currently marked pending.
    #[must_use]
    pub const fn pending_count(&self) -> usize {
        self.pending_count
    }

    /// Returns the current round-robin cursor position.
    #[must_use]
    pub const fn cursor(&self) -> usize {
        self.cursor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fair_cursor_wrap_around_prevents_tail_starvation() {
        let mut sched = UdpEgressScheduler::new(64, usize::MAX);
        let mut out = [0usize; MAX_BATCH_SIZE];

        // Mark all 300 observers every tick; with batch size 64, tail observers
        // (256..300) must still be served as the cursor wraps around.
        let mut seen = [false; MAX_OBSERVERS];
        for _tick in 0..5 {
            for idx in 0..MAX_OBSERVERS {
                sched.mark_pending(idx, 691);
            }
            let n = sched.drain_batch(&mut out);
            assert_eq!(n, 64);
            for &idx in &out[..n] {
                seen[idx] = true;
            }
        }

        assert!(
            seen.iter().all(|&was_seen| was_seen),
            "every observer including tail observers must be served within 5 ticks"
        );
    }

    #[test]
    fn packet_budget_and_max_batch_size_cap_emissions() {
        let mut sched = UdpEgressScheduler::new(5, usize::MAX);
        for idx in 0..20 {
            assert!(sched.mark_pending(idx, 100));
        }

        let mut out = [0usize; MAX_BATCH_SIZE];
        let n = sched.drain_batch(&mut out);
        assert_eq!(n, 5);
        assert_eq!(&out[..n], &[0, 1, 2, 3, 4]);
        assert_eq!(sched.pending_count(), 15);

        // Even if max_packets_per_tick > MAX_BATCH_SIZE, MAX_BATCH_SIZE caps output.
        let mut uncapped = UdpEgressScheduler::new(200, usize::MAX);
        for idx in 0..100 {
            assert!(uncapped.mark_pending(idx, 64));
        }
        let mut large_out = [0usize; 128];
        let n2 = uncapped.drain_batch(&mut large_out);
        assert_eq!(n2, MAX_BATCH_SIZE);
        assert_eq!(uncapped.pending_count(), 100 - MAX_BATCH_SIZE);
    }

    #[test]
    fn byte_budget_caps_emissions_and_resumes_at_unemitted_observer() {
        let mut sched = UdpEgressScheduler::new(64, 1500);
        for idx in 0..5 {
            assert!(sched.mark_pending(idx, 600));
        }

        let mut out = [0usize; MAX_BATCH_SIZE];
        let n1 = sched.drain_batch(&mut out);
        assert_eq!(n1, 2);
        assert_eq!(&out[..n1], &[0, 1]);
        assert_eq!(sched.cursor(), 2);
        assert_eq!(sched.pending_count(), 3);

        let n2 = sched.drain_batch(&mut out);
        assert_eq!(n2, 2);
        assert_eq!(&out[..n2], &[2, 3]);
        assert_eq!(sched.cursor(), 4);
        assert_eq!(sched.pending_count(), 1);

        let n3 = sched.drain_batch(&mut out);
        assert_eq!(n3, 1);
        assert_eq!(&out[..n3], &[4]);
        assert_eq!(sched.pending_count(), 0);
    }

    #[test]
    fn duplicate_mark_deduplicates_observer() {
        let mut sched = UdpEgressScheduler::new(64, usize::MAX);
        assert!(sched.mark_pending(42, 691));
        assert!(!sched.mark_pending(42, 691));
        assert_eq!(sched.pending_count(), 1);

        let mut out = [0usize; MAX_BATCH_SIZE];
        let n = sched.drain_batch(&mut out);
        assert_eq!(n, 1);
        assert_eq!(out[0], 42);
        assert_eq!(sched.pending_count(), 0);
    }

    #[test]
    fn out_of_bounds_observer_index_is_safely_ignored() {
        let mut sched = UdpEgressScheduler::new(64, usize::MAX);
        assert!(!sched.mark_pending(MAX_OBSERVERS, 691));
        assert!(!sched.mark_pending(usize::MAX, 691));
        assert_eq!(sched.pending_count(), 0);

        let mut out = [0usize; MAX_BATCH_SIZE];
        assert_eq!(sched.drain_batch(&mut out), 0);
    }

    #[test]
    fn zero_budget_and_empty_output_emit_nothing_and_preserve_pending() {
        let mut zero_pkt = UdpEgressScheduler::new(0, 10_000);
        assert!(zero_pkt.mark_pending(0, 100));
        let mut out = [0usize; MAX_BATCH_SIZE];
        assert_eq!(zero_pkt.drain_batch(&mut out), 0);
        assert_eq!(zero_pkt.pending_count(), 1);

        let mut zero_bytes = UdpEgressScheduler::new(64, 0);
        assert!(zero_bytes.mark_pending(0, 100));
        assert_eq!(zero_bytes.drain_batch(&mut out), 0);
        assert_eq!(zero_bytes.pending_count(), 1);

        let mut normal = UdpEgressScheduler::new(64, 10_000);
        assert!(normal.mark_pending(0, 100));
        let mut empty_out: [usize; 0] = [];
        assert_eq!(normal.drain_batch(&mut empty_out), 0);
        assert_eq!(normal.pending_count(), 1);
    }

    #[test]
    fn oversized_packet_does_not_block_smaller_packets() {
        let mut sched = UdpEgressScheduler::new(64, 1000);
        assert!(sched.mark_pending(0, 2000));
        assert!(sched.mark_pending(1, 500));
        assert!(sched.mark_pending(2, 500));

        let mut out = [0usize; MAX_BATCH_SIZE];
        let n = sched.drain_batch(&mut out);
        assert_eq!(n, 2);
        assert_eq!(&out[..n], &[1, 2]);
        assert_eq!(sched.pending_count(), 1);

        // Raising the budget allows the previously oversized packet to drain.
        sched.set_budgets(64, 2500);
        let n2 = sched.drain_batch(&mut out);
        assert_eq!(n2, 1);
        assert_eq!(&out[..n2], &[0]);
        assert_eq!(sched.pending_count(), 0);
    }
}

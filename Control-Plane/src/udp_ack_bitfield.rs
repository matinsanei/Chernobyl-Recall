//! Zero-allocation selective UDP ACK bitfield and RFC 6298 integer-microsecond
//! RTT/jitter tracker for hot-path netcode telemetry.

/// Maximum accepted RTT sample in microseconds (60 seconds) to guard against
/// clock jumps and prevent arithmetic overflow in integer smoothing.
pub const MAX_RTT_SAMPLE_US: u64 = 60_000_000;

/// Window size in packets for selective ACK tracking.
pub const ACK_WINDOW_SIZE: u32 = 64;

/// Returns `true` if sequence number `a` is strictly newer than `b` in
/// 32-bit wrapping sequence space (RFC 1982 half-space comparison).
#[inline]
#[must_use]
const fn seq_after(a: u32, b: u32) -> bool {
    a != b && a.wrapping_sub(b) < 0x8000_0000
}

/// Zero-allocation, `Copy` selective ACK bitfield (64-packet sliding window)
/// and RFC 6298 integer-microsecond RTT/jitter estimator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UdpAckTracker {
    highest_sent: u32,
    sent_mask: u64,
    has_sent: bool,

    highest_ack: u32,
    ack_mask: u64,
    has_ack: bool,

    srtt_us: u64,
    rttvar_us: u64,
    has_rtt: bool,
}

impl UdpAckTracker {
    /// Creates a new, empty `UdpAckTracker`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            highest_sent: 0,
            sent_mask: 0,
            has_sent: false,
            highest_ack: 0,
            ack_mask: 0,
            has_ack: false,
            srtt_us: 0,
            rttvar_us: 0,
            has_rtt: false,
        }
    }

    /// Computes a clamped RTT sample in microseconds from `sent_us` and `recv_us`.
    /// Returns `None` if `recv_us < sent_us` (backward timestamp guard).
    #[inline]
    #[must_use]
    pub const fn sample_rtt_from_timestamps(sent_us: u64, recv_us: u64) -> Option<u64> {
        if recv_us < sent_us {
            return None;
        }
        let delta = recv_us - sent_us;
        if delta > MAX_RTT_SAMPLE_US {
            Some(MAX_RTT_SAMPLE_US)
        } else {
            Some(delta)
        }
    }

    /// Records that a packet with sequence number `seq` was sent.
    #[inline]
    pub fn record_sent(&mut self, seq: u32) {
        if !self.has_sent {
            self.has_sent = true;
            self.highest_sent = seq;
            self.sent_mask = 1;
            return;
        }

        if seq_after(seq, self.highest_sent) {
            let shift = seq.wrapping_sub(self.highest_sent);
            self.sent_mask = if shift >= ACK_WINDOW_SIZE {
                1
            } else {
                (self.sent_mask << shift) | 1
            };
            self.highest_sent = seq;
        } else if seq == self.highest_sent {
            self.sent_mask |= 1;
        } else {
            let age = self.highest_sent.wrapping_sub(seq);
            if age < ACK_WINDOW_SIZE {
                self.sent_mask |= 1u64 << age;
            }
        }
    }

    /// Updates the RFC 6298 integer-microsecond `srtt_us` and `rttvar_us`
    /// estimators with a clamped RTT sample.
    #[inline]
    pub fn record_rtt_sample(&mut self, rtt_sample_us: u64) {
        let sample = rtt_sample_us.min(MAX_RTT_SAMPLE_US);
        if !self.has_rtt {
            self.has_rtt = true;
            self.srtt_us = sample;
            self.rttvar_us = sample / 2;
        } else {
            let abs_diff = self.srtt_us.abs_diff(sample);
            self.rttvar_us = (3 * self.rttvar_us + abs_diff) / 4;
            self.srtt_us = (7 * self.srtt_us + sample) / 8;
        }
    }

    /// Processes an incoming selective ACK (`ack_seq` + 64-bit `ack_bits` where
    /// bit `i` represents `ack_seq.wrapping_sub(i + 1)`) and optional RTT sample
    /// in microseconds. Returns the number of newly acknowledged packets in the
    /// 64-packet window.
    #[inline]
    pub fn on_ack(&mut self, ack_seq: u32, ack_bits: u64, rtt_sample_us: Option<u64>) -> u32 {
        if let Some(sample) = rtt_sample_us {
            self.record_rtt_sample(sample);
        }

        let incoming_mask = 1u64 | (ack_bits << 1);

        if !self.has_ack {
            self.has_ack = true;
            self.highest_ack = ack_seq;
            self.ack_mask = incoming_mask;
            return incoming_mask.count_ones();
        }

        if seq_after(ack_seq, self.highest_ack) {
            let shift = ack_seq.wrapping_sub(self.highest_ack);
            let shifted_old = if shift >= ACK_WINDOW_SIZE {
                0
            } else {
                self.ack_mask << shift
            };
            let new_mask = shifted_old | incoming_mask;
            let newly_acked = (new_mask & !shifted_old).count_ones();
            self.highest_ack = ack_seq;
            self.ack_mask = new_mask;
            newly_acked
        } else if ack_seq == self.highest_ack {
            let newly_acked = (incoming_mask & !self.ack_mask).count_ones();
            self.ack_mask |= incoming_mask;
            newly_acked
        } else {
            let age = self.highest_ack.wrapping_sub(ack_seq);
            if age < ACK_WINDOW_SIZE {
                let shifted_incoming = incoming_mask << age;
                let newly_acked = (shifted_incoming & !self.ack_mask).count_ones();
                self.ack_mask |= shifted_incoming;
                newly_acked
            } else {
                0
            }
        }
    }

    /// Convenience wrapper around [`Self::on_ack`] that derives the RTT sample
    /// from `sent_ts_us` and `recv_ts_us` with backward/clamped timestamp guards.
    #[inline]
    pub fn on_ack_with_timestamps(
        &mut self,
        ack_seq: u32,
        ack_bits: u64,
        sent_ts_us: Option<u64>,
        recv_ts_us: u64,
    ) -> u32 {
        let rtt_sample =
            sent_ts_us.and_then(|sent| Self::sample_rtt_from_timestamps(sent, recv_ts_us));
        self.on_ack(ack_seq, ack_bits, rtt_sample)
    }

    /// Returns `true` if `seq` is within the current 64-packet ACK window and
    /// has been acknowledged.
    #[inline]
    #[must_use]
    pub fn is_acked(&self, seq: u32) -> bool {
        if !self.has_ack {
            return false;
        }
        if seq == self.highest_ack {
            return (self.ack_mask & 1) != 0;
        }
        if seq_after(self.highest_ack, seq) {
            let age = self.highest_ack.wrapping_sub(seq);
            return age < ACK_WINDOW_SIZE && (self.ack_mask & (1u64 << age)) != 0;
        }
        false
    }

    /// Returns the estimated packet loss rate in per-mille (`0..=1000`) over
    /// resolved sent packets in the 64-packet window.
    #[must_use]
    pub fn loss_estimate_per_mille(&self) -> u32 {
        if !self.has_sent || !self.has_ack {
            return 0;
        }
        let mut resolved = 0u32;
        let mut lost = 0u32;
        let mut mask = self.sent_mask;
        while mask != 0 {
            let bit = mask.trailing_zeros();
            mask &= mask - 1;
            let seq = self.highest_sent.wrapping_sub(bit);
            if seq == self.highest_ack || seq_after(self.highest_ack, seq) {
                resolved += 1;
                if !self.is_acked(seq) {
                    lost += 1;
                }
            }
        }
        (lost * 1000).checked_div(resolved).unwrap_or(0)
    }

    /// Returns the smoothed RTT in microseconds (`0` if no sample recorded yet).
    #[must_use]
    pub const fn srtt_us(&self) -> u64 {
        self.srtt_us
    }

    /// Returns the RTT variance (jitter) in microseconds (`0` if no sample recorded yet).
    #[must_use]
    pub const fn rttvar_us(&self) -> u64 {
        self.rttvar_us
    }

    /// Returns `true` if at least one valid RTT sample has been recorded.
    #[must_use]
    pub const fn has_rtt(&self) -> bool {
        self.has_rtt
    }

    /// Returns the highest acknowledged sequence number, if any.
    #[must_use]
    pub const fn highest_ack(&self) -> Option<u32> {
        if self.has_ack {
            Some(self.highest_ack)
        } else {
            None
        }
    }

    /// Returns the internal 64-bit ACK mask (bit 0 = `highest_ack`).
    #[must_use]
    pub const fn ack_mask(&self) -> u64 {
        self.ack_mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn assert_copy<T: Copy>() {}

    #[test]
    fn tracker_is_copy_and_zero_alloc() {
        assert_copy::<UdpAckTracker>();
        let mut t1 = UdpAckTracker::new();
        t1.record_sent(10);
        t1.on_ack(10, 0, Some(20_000));
        // Copying must preserve full state without allocation or move.
        let t2 = t1;
        assert!(t1.is_acked(10));
        assert!(t2.is_acked(10));
        assert_eq!(t1.srtt_us(), t2.srtt_us());
    }

    #[test]
    fn basic_ack_and_bitfield_window() {
        let mut tracker = UdpAckTracker::new();
        // Ack seq 10, with bits 0 and 2 set => seq 9 and seq 7 also acked.
        let newly_acked = tracker.on_ack(10, (1 << 0) | (1 << 2), None);
        assert_eq!(newly_acked, 3);
        assert!(tracker.is_acked(10));
        assert!(tracker.is_acked(9));
        assert!(!tracker.is_acked(8));
        assert!(tracker.is_acked(7));
        assert!(!tracker.is_acked(11));
        assert_eq!(tracker.highest_ack(), Some(10));
    }

    #[test]
    fn wrapping_sequence_numbers_across_u32_max() {
        let mut tracker = UdpAckTracker::new();
        let s0 = u32::MAX - 2; // 4294967293
        let s1 = u32::MAX - 1; // 4294967294
        let s2 = u32::MAX; // 4294967295
        let s3 = 0u32; // wrapped
        let s4 = 1u32; // wrapped

        tracker.record_sent(s0);
        tracker.record_sent(s1);
        tracker.record_sent(s2);
        tracker.record_sent(s3);
        tracker.record_sent(s4);

        // Ack s2 first
        assert_eq!(tracker.on_ack(s2, (1 << 0) | (1 << 1), None), 3);
        assert!(tracker.is_acked(s0));
        assert!(tracker.is_acked(s1));
        assert!(tracker.is_acked(s2));

        // Advance across u32::MAX to s4 (missing s3)
        assert_eq!(tracker.on_ack(s4, 0, None), 1);
        assert_eq!(tracker.highest_ack(), Some(s4));
        assert!(tracker.is_acked(s4));
        assert!(!tracker.is_acked(s3));
        assert!(tracker.is_acked(s2));
        assert!(tracker.is_acked(s1));
        assert!(tracker.is_acked(s0));
    }

    #[test]
    fn duplicate_and_stale_acks_are_handled_safely() {
        let mut tracker = UdpAckTracker::new();
        assert_eq!(tracker.on_ack(100, 0b101, None), 3); // 100, 99, 97
                                                         // Exact duplicate ACK returns 0 newly acked.
        assert_eq!(tracker.on_ack(100, 0b101, None), 0);

        // Stale out-of-order ACK for 98 (which was missing) fills the hole.
        assert_eq!(tracker.on_ack(98, 0, None), 1);
        assert!(tracker.is_acked(98));
        assert_eq!(tracker.highest_ack(), Some(100));

        // Completely expired ACK (> 64 packets old) is ignored.
        assert_eq!(tracker.on_ack(10, 0xFFFF, None), 0);
        assert_eq!(tracker.highest_ack(), Some(100));
    }

    #[test]
    fn bitfield_shift_evicts_packets_beyond_64_window() {
        let mut tracker = UdpAckTracker::new();
        tracker.on_ack(10, 0, None);
        assert!(tracker.is_acked(10));

        // Jump forward by 63: seq 10 is at bit 63 (still inside 64-packet window).
        tracker.on_ack(73, 0, None);
        assert!(tracker.is_acked(73));
        assert!(tracker.is_acked(10));

        // Jump forward by 1 more: seq 10 is now 64 behind 74 -> evicted.
        tracker.on_ack(74, 0, None);
        assert!(tracker.is_acked(74));
        assert!(!tracker.is_acked(10));

        // Large jump >= 64 resets window cleanly without shift overflow.
        tracker.on_ack(200, 1 << 0, None);
        assert!(tracker.is_acked(200));
        assert!(tracker.is_acked(199));
        assert!(!tracker.is_acked(74));
    }

    #[test]
    fn rfc6298_rtt_and_jitter_convergence() {
        let mut tracker = UdpAckTracker::new();
        assert!(!tracker.has_rtt());

        // First sample R = 40_000 us (40ms): SRTT = 40_000, RTTVAR = 20_000
        tracker.on_ack(1, 0, Some(40_000));
        assert!(tracker.has_rtt());
        assert_eq!(tracker.srtt_us(), 40_000);
        assert_eq!(tracker.rttvar_us(), 20_000);

        // Stable samples at 40_000 us should decay RTTVAR toward 0 while keeping SRTT at 40_000.
        for seq in 2..=20 {
            tracker.on_ack(seq, 0, Some(40_000));
        }
        assert_eq!(tracker.srtt_us(), 40_000);
        assert!(tracker.rttvar_us() < 100);

        // Step change to 80_000 us increases both SRTT and RTTVAR.
        let prev_var = tracker.rttvar_us();
        tracker.on_ack(21, 0, Some(80_000));
        assert!(tracker.srtt_us() > 40_000 && tracker.srtt_us() < 80_000);
        assert!(tracker.rttvar_us() > prev_var);
    }

    #[test]
    fn backward_and_clamped_timestamp_guards() {
        // Backward timestamp returns None.
        assert_eq!(
            UdpAckTracker::sample_rtt_from_timestamps(50_000, 40_000),
            None
        );
        // Valid timestamp computes exact delta.
        assert_eq!(
            UdpAckTracker::sample_rtt_from_timestamps(10_000, 35_000),
            Some(25_000)
        );
        // Huge delta is clamped to MAX_RTT_SAMPLE_US.
        assert_eq!(
            UdpAckTracker::sample_rtt_from_timestamps(0, 999_999_999),
            Some(MAX_RTT_SAMPLE_US)
        );

        let mut tracker = UdpAckTracker::new();
        tracker.on_ack(1, 0, Some(u64::MAX));
        assert_eq!(tracker.srtt_us(), MAX_RTT_SAMPLE_US);
        assert_eq!(tracker.rttvar_us(), MAX_RTT_SAMPLE_US / 2);

        // Backward timestamp in on_ack_with_timestamps must not corrupt RTT state.
        tracker.on_ack_with_timestamps(2, 0, Some(100_000), 90_000);
        assert_eq!(tracker.srtt_us(), MAX_RTT_SAMPLE_US);
        assert!(tracker.is_acked(2));
    }

    #[test]
    fn loss_estimate_per_mille_calculation() {
        let mut tracker = UdpAckTracker::new();
        assert_eq!(tracker.loss_estimate_per_mille(), 0);

        // Send packets 1..=10
        for seq in 1..=10 {
            tracker.record_sent(seq);
        }
        // Before any ACK arrives, nothing is resolved yet -> 0 loss.
        assert_eq!(tracker.loss_estimate_per_mille(), 0);

        // Ack 8, and via ack_bits ack 7,6,5,4,3,1 (missing 2 => 1 of 8 lost = 125 per mille).
        // Bits: 0->7, 1->6, 2->5, 3->4, 4->3, 5->2(0), 6->1
        let ack_bits = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 6);
        tracker.on_ack(8, ack_bits, None);
        // Packets 9 and 10 are still in-flight (ahead of highest_ack=8), so only 1..=8 are resolved.
        assert_eq!(tracker.loss_estimate_per_mille(), 125);
    }
}

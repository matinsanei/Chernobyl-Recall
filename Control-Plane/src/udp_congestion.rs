//! Zero-allocation, `Copy` integer AIMD congestion window controller for
//! 60Hz ENet/UDP snapshot streams.

/// Default Maximum Segment Size (bytes) for UDP snapshot pacing.
pub const DEFAULT_MSS_BYTES: u64 = 1_200;
/// Default minimum congestion window (2 * MSS).
pub const DEFAULT_MIN_CWND_BYTES: u64 = 2 * DEFAULT_MSS_BYTES;
/// Default initial congestion window (RFC 6928 IW10).
pub const DEFAULT_INITIAL_CWND_BYTES: u64 = 10 * DEFAULT_MSS_BYTES;
/// Default initial slow-start threshold (64 KiB).
pub const DEFAULT_INITIAL_SSTHRESH_BYTES: u64 = 64 * 1_024;
/// Default upper bound on congestion window (4 MiB).
pub const DEFAULT_MAX_CWND_BYTES: u64 = 4 * 1_024 * 1_024;

/// Zero-allocation, `Copy` integer AIMD congestion window controller.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UdpCongestionWindow {
    cwnd_bytes: u64,
    ssthresh_bytes: u64,
    in_flight_bytes: u64,
    mss_bytes: u64,
    min_cwnd_bytes: u64,
    max_cwnd_bytes: u64,
    ca_bytes_acked: u64,
    last_clock_ns: u64,
    recovery_until_ns: u64,
}

impl Default for UdpCongestionWindow {
    fn default() -> Self {
        Self::new(
            DEFAULT_INITIAL_CWND_BYTES,
            DEFAULT_INITIAL_SSTHRESH_BYTES,
            DEFAULT_MSS_BYTES,
        )
    }
}

impl UdpCongestionWindow {
    /// Creates a new congestion window controller with explicit initial window,
    /// slow-start threshold, and MSS (in bytes).
    pub fn new(initial_cwnd_bytes: u64, ssthresh_bytes: u64, mss_bytes: u64) -> Self {
        let mss = mss_bytes.max(1);
        let min_cwnd = mss.saturating_mul(2).max(1);
        let max_cwnd = DEFAULT_MAX_CWND_BYTES.max(initial_cwnd_bytes).max(min_cwnd);
        Self::with_bounds(initial_cwnd_bytes, ssthresh_bytes, mss, min_cwnd, max_cwnd)
    }

    /// Creates a new congestion window controller with explicit min/max bounds.
    pub fn with_bounds(
        initial_cwnd_bytes: u64,
        ssthresh_bytes: u64,
        mss_bytes: u64,
        min_cwnd_bytes: u64,
        max_cwnd_bytes: u64,
    ) -> Self {
        let mss = mss_bytes.max(1);
        let min_cwnd = min_cwnd_bytes.max(1);
        let max_cwnd = max_cwnd_bytes.max(min_cwnd);
        Self {
            cwnd_bytes: initial_cwnd_bytes.clamp(min_cwnd, max_cwnd),
            ssthresh_bytes: ssthresh_bytes.clamp(min_cwnd, max_cwnd),
            in_flight_bytes: 0,
            mss_bytes: mss,
            min_cwnd_bytes: min_cwnd,
            max_cwnd_bytes: max_cwnd,
            ca_bytes_acked: 0,
            last_clock_ns: 0,
            recovery_until_ns: 0,
        }
    }

    /// Current congestion window in bytes.
    pub const fn cwnd_bytes(&self) -> u64 {
        self.cwnd_bytes
    }

    /// Current slow-start threshold in bytes.
    pub const fn ssthresh_bytes(&self) -> u64 {
        self.ssthresh_bytes
    }

    /// Current unacknowledged bytes in flight.
    pub const fn in_flight_bytes(&self) -> u64 {
        self.in_flight_bytes
    }

    /// Configured maximum segment size in bytes.
    pub const fn mss_bytes(&self) -> u64 {
        self.mss_bytes
    }

    /// Remaining sendable window in bytes (`cwnd_bytes.saturating_sub(in_flight_bytes)`).
    pub const fn available_window(&self) -> u64 {
        self.cwnd_bytes.saturating_sub(self.in_flight_bytes)
    }

    /// Returns `true` if `bytes` fits within the currently available congestion window.
    pub const fn can_send(&self, bytes: u64) -> bool {
        bytes <= self.available_window()
    }

    /// Records `bytes` transmitted onto the wire using saturating addition.
    pub fn on_send(&mut self, bytes: u64) {
        self.in_flight_bytes = self.in_flight_bytes.saturating_add(bytes);
    }

    /// Retires `acked_bytes` from in-flight accounting and advances `cwnd`
    /// using integer-only slow start or congestion avoidance when outside recovery.
    pub fn on_ack(&mut self, acked_bytes: u64, now_ns: u64) {
        self.in_flight_bytes = self.in_flight_bytes.saturating_sub(acked_bytes);
        self.last_clock_ns = self.last_clock_ns.max(now_ns);

        if acked_bytes == 0 || self.in_recovery_at(self.last_clock_ns) {
            return;
        }

        let mut remaining = acked_bytes;
        if self.cwnd_bytes < self.ssthresh_bytes {
            let headroom = self.ssthresh_bytes - self.cwnd_bytes;
            let ss_gain = remaining.min(headroom);
            self.cwnd_bytes = self
                .cwnd_bytes
                .saturating_add(ss_gain)
                .min(self.max_cwnd_bytes);
            remaining -= ss_gain;
        }

        if remaining > 0
            && self.cwnd_bytes >= self.ssthresh_bytes
            && self.cwnd_bytes < self.max_cwnd_bytes
        {
            self.ca_bytes_acked = self.ca_bytes_acked.saturating_add(remaining);
            if self.ca_bytes_acked >= self.cwnd_bytes {
                let steps = self.ca_bytes_acked / self.cwnd_bytes;
                self.ca_bytes_acked %= self.cwnd_bytes;
                let ca_gain = steps.saturating_mul(self.mss_bytes);
                self.cwnd_bytes = self
                    .cwnd_bytes
                    .saturating_add(ca_gain)
                    .min(self.max_cwnd_bytes);
            }
        }
    }

    /// Retires `lost_bytes` from in-flight accounting without crediting them
    /// as acknowledged (does not advance `cwnd_bytes` or `ca_bytes_acked`).
    pub fn retire_lost(&mut self, lost_bytes: u64) {
        self.in_flight_bytes = self.in_flight_bytes.saturating_sub(lost_bytes);
    }

    /// Retires `lost_bytes` from in-flight accounting and applies per-RTT
    /// loss congestion control at `now_ns`. Newly declared lost bytes are
    /// always retired even during the recovery cooldown, while repeated
    /// `cwnd_bytes` reductions within the same RTT are suppressed.
    pub fn on_loss_bytes(&mut self, lost_bytes: u64, now_ns: u64, rtt_ns: u64) {
        self.retire_lost(lost_bytes);
        self.on_loss(now_ns, rtt_ns);
    }

    /// Handles packet loss at `now_ns` with a per-RTT recovery cooldown so
    /// burst losses within the same RTT halve `cwnd` at most once.
    /// Backward timestamps (`now_ns < last_clock_ns`) are safely ignored.
    pub fn on_loss(&mut self, now_ns: u64, rtt_ns: u64) {
        if now_ns < self.last_clock_ns {
            return;
        }
        self.last_clock_ns = now_ns;

        if self.in_recovery_at(now_ns) {
            return;
        }

        let half = (self.cwnd_bytes / 2).max(self.min_cwnd_bytes);
        self.ssthresh_bytes = half;
        self.cwnd_bytes = half;
        self.ca_bytes_acked = 0;
        self.recovery_until_ns = now_ns.saturating_add(rtt_ns.max(1));
    }

    #[inline]
    const fn in_recovery_at(&self, now_ns: u64) -> bool {
        now_ns < self.recovery_until_ns
            || (self.recovery_until_ns == u64::MAX && now_ns == u64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_copy<T: Copy>() {}

    #[test]
    fn test_copy_and_zero_alloc_invariants() {
        assert_copy::<UdpCongestionWindow>();
        assert!(!std::mem::needs_drop::<UdpCongestionWindow>());
        let w1 = UdpCongestionWindow::default();
        let w2 = w1; // Copy, not move
        assert_eq!(w1, w2);
    }

    #[test]
    fn test_initial_state_and_available_window() {
        let w = UdpCongestionWindow::default();
        assert_eq!(w.cwnd_bytes(), DEFAULT_INITIAL_CWND_BYTES);
        assert_eq!(w.ssthresh_bytes(), DEFAULT_INITIAL_SSTHRESH_BYTES);
        assert_eq!(w.in_flight_bytes(), 0);
        assert_eq!(w.available_window(), DEFAULT_INITIAL_CWND_BYTES);
        assert!(w.can_send(691));
        assert!(w.can_send(DEFAULT_INITIAL_CWND_BYTES));
        assert!(!w.can_send(DEFAULT_INITIAL_CWND_BYTES + 1));
    }

    #[test]
    fn test_on_send_and_in_flight_saturating_accounting() {
        let mut w = UdpCongestionWindow::new(12_000, 64_000, 1_200);
        w.on_send(691);
        assert_eq!(w.in_flight_bytes(), 691);
        assert_eq!(w.available_window(), 12_000 - 691);
        assert!(w.can_send(12_000 - 691));
        assert!(!w.can_send(12_000 - 690));

        // Saturating addition on u64::MAX
        w.on_send(u64::MAX);
        assert_eq!(w.in_flight_bytes(), u64::MAX);
        assert_eq!(w.available_window(), 0);

        // Saturating subtraction on underflow
        let mut w2 = UdpCongestionWindow::new(12_000, 64_000, 1_200);
        w2.on_send(500);
        w2.on_ack(1_500, 1_000_000);
        assert_eq!(w2.in_flight_bytes(), 0);
    }

    #[test]
    fn test_slow_start_growth_and_transition_to_ca() {
        let mut w = UdpCongestionWindow::new(12_000, 15_000, 1_200);
        w.on_send(2_400);
        w.on_ack(2_400, 10_000_000);
        assert_eq!(w.in_flight_bytes(), 0);
        assert_eq!(w.cwnd_bytes(), 14_400);

        // Next ACK crosses ssthresh (15_000): 600 bytes in slow start reaches 15_000,
        // remaining 600 bytes accrue in congestion avoidance (< 15_000, so no full MSS yet).
        w.on_send(1_200);
        w.on_ack(1_200, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 15_000);
    }

    #[test]
    fn test_congestion_avoidance_integer_aimd_growth() {
        let mut w = UdpCongestionWindow::new(24_000, 24_000, 1_200);

        // Send/ack 691-byte snapshots (typical PKT_STATE_SNAPSHOT size).
        // 34 * 691 = 23_494 < 24_000 -> cwnd stays 24_000.
        for i in 1..=34 {
            w.on_send(691);
            w.on_ack(691, i * 1_000_000);
            assert_eq!(w.cwnd_bytes(), 24_000);
        }

        // 35th ACK pushes accumulated acks to 24_185 >= 24_000 -> +1 MSS (1_200).
        w.on_send(691);
        w.on_ack(691, 35 * 1_000_000);
        assert_eq!(w.cwnd_bytes(), 25_200);
    }

    #[test]
    fn test_on_loss_halves_cwnd_and_enforces_min_cwnd() {
        let mut w = UdpCongestionWindow::new(24_000, 64_000, 1_200);
        w.on_loss(100_000_000, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 12_000);
        assert_eq!(w.ssthresh_bytes(), 12_000);

        // Repeated losses after cooldown clamp at min_cwnd_bytes (2 * 1_200 = 2_400).
        w.on_loss(130_000_000, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 6_000);
        w.on_loss(160_000_000, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 3_000);
        w.on_loss(190_000_000, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 2_400);
        w.on_loss(220_000_000, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 2_400);
    }

    #[test]
    fn test_on_loss_per_rtt_recovery_cooldown_halves_at_most_once() {
        let mut w = UdpCongestionWindow::new(40_000, 64_000, 1_200);
        let rtt = 20_000_000; // 20 ms

        // First loss at t = 100ms halves cwnd to 20_000.
        w.on_loss(100_000_000, rtt);
        assert_eq!(w.cwnd_bytes(), 20_000);
        assert_eq!(w.ssthresh_bytes(), 20_000);

        // Burst losses within the same RTT [100ms, 120ms) must NOT halve again.
        w.on_loss(105_000_000, rtt);
        w.on_loss(119_999_999, rtt);
        assert_eq!(w.cwnd_bytes(), 20_000);

        // ACKs during recovery do not inflate cwnd.
        w.on_send(1_200);
        w.on_ack(1_200, 110_000_000);
        assert_eq!(w.cwnd_bytes(), 20_000);

        // Once recovery cooldown expires at t = 120ms, a new loss halves cwnd again.
        w.on_loss(120_000_000, rtt);
        assert_eq!(w.cwnd_bytes(), 10_000);
        assert_eq!(w.ssthresh_bytes(), 10_000);
    }

    #[test]
    fn test_backward_clock_guard() {
        let mut w = UdpCongestionWindow::new(40_000, 64_000, 1_200);
        w.on_send(1_200);
        w.on_ack(1_200, 100_000_000); // advances clock to 100ms, cwnd = 41_200

        // Backward clock on_loss (90ms < 100ms) is ignored.
        w.on_loss(90_000_000, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 41_200);

        // Backward clock on_ack still retires in_flight_bytes safely without breaking clock.
        w.on_send(691);
        w.on_ack(691, 50_000_000);
        assert_eq!(w.in_flight_bytes(), 0);

        // Clock at 100ms still works (not regressed to 50ms).
        w.on_loss(99_999_999, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 41_200 + 691);
    }

    #[test]
    fn test_overflow_guards_for_extreme_values() {
        let mut w =
            UdpCongestionWindow::with_bounds(u64::MAX - 100, u64::MAX, 1_200, 2_400, u64::MAX);
        w.on_send(1_000);
        w.on_ack(1_000, u64::MAX - 10);
        assert_eq!(w.cwnd_bytes(), u64::MAX);

        // Loss near u64::MAX must not overflow recovery_until_ns.
        w.on_loss(u64::MAX - 5, 1_000_000);
        assert_eq!(w.cwnd_bytes(), u64::MAX / 2);
        // Same timestamp / within saturated recovery does not halve again.
        w.on_loss(u64::MAX, 1_000_000);
        assert_eq!(w.cwnd_bytes(), u64::MAX / 2);
    }

    #[test]
    fn test_full_window_loss_retires_in_flight_without_cwnd_growth() {
        let mut w = UdpCongestionWindow::default();
        for _ in 0..10 {
            assert!(w.can_send(DEFAULT_MSS_BYTES));
            w.on_send(DEFAULT_MSS_BYTES);
        }
        assert_eq!(w.in_flight_bytes(), 12_000);
        assert!(!w.can_send(DEFAULT_MSS_BYTES));

        // All 10 packets are lost: cwnd halves to 6_000 and in_flight_bytes retires to 0.
        w.on_loss_bytes(12_000, 100_000_000, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 6_000);
        assert_eq!(w.ssthresh_bytes(), 6_000);
        assert_eq!(w.in_flight_bytes(), 0);
        assert_eq!(w.available_window(), 6_000);
        assert!(w.can_send(DEFAULT_MSS_BYTES));
    }

    #[test]
    fn test_cooldown_loss_retires_bytes_without_double_halving_cwnd() {
        let mut w = UdpCongestionWindow::new(24_000, 64_000, 1_200);
        let rtt = 20_000_000;
        w.on_send(24_000);
        assert!(!w.can_send(1_200));

        // First loss at t = 100ms halves cwnd to 12_000 and retires 6_000 lost bytes.
        w.on_loss_bytes(6_000, 100_000_000, rtt);
        assert_eq!(w.cwnd_bytes(), 12_000);
        assert_eq!(w.in_flight_bytes(), 18_000);
        assert!(!w.can_send(1_200));

        // Additional loss during cooldown at t = 110ms retires 12_000 bytes without halving cwnd again.
        w.on_loss_bytes(12_000, 110_000_000, rtt);
        assert_eq!(w.cwnd_bytes(), 12_000);
        assert_eq!(w.in_flight_bytes(), 6_000);
        assert_eq!(w.available_window(), 6_000);
        assert!(w.can_send(1_200));
    }

    #[test]
    fn test_retire_lost_preserves_remaining_outstanding_bytes() {
        let mut w = UdpCongestionWindow::default();
        w.on_send(6_000); // 5 * 1200

        // 2 packets (2400 bytes) lost; 3 packets (3600 bytes) remain outstanding.
        w.on_loss_bytes(2_400, 100_000_000, 20_000_000);
        assert_eq!(w.cwnd_bytes(), 6_000);
        assert_eq!(w.in_flight_bytes(), 3_600);
        assert_eq!(w.available_window(), 2_400);
        assert!(w.can_send(2_400));
        assert!(!w.can_send(2_401));

        // Direct retire_lost retires without growing cwnd or touching recovery,
        // and saturates at 0 on underflow.
        w.retire_lost(1_200);
        assert_eq!(w.cwnd_bytes(), 6_000);
        assert_eq!(w.in_flight_bytes(), 2_400);
        w.retire_lost(10_000);
        assert_eq!(w.in_flight_bytes(), 0);
        assert_eq!(w.cwnd_bytes(), 6_000);
    }
}

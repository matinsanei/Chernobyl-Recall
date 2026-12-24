//! Zero-allocation, deterministic integer/nanosecond token-bucket pacer for
//! UDP snapshot egress (Issue #24).

const NANOS_PER_SEC: u128 = 1_000_000_000;

/// Deterministic, zero-allocation token-bucket NIC egress pacer using pure
/// integer nanosecond arithmetic (no heap allocations or floating-point drift).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UdpTokenBucket {
    rate_bytes_per_sec: u64,
    capacity_bytes: u64,
    available_bytes: u64,
    remainder_scaled: u128,
    last_refill_ns: u64,
}

impl UdpTokenBucket {
    /// Creates a new token bucket initialized at `now_ns` with full burst
    /// `capacity_bytes` available.
    #[must_use]
    pub const fn new(rate_bytes_per_sec: u64, capacity_bytes: u64, now_ns: u64) -> Self {
        Self {
            rate_bytes_per_sec,
            capacity_bytes,
            available_bytes: capacity_bytes,
            remainder_scaled: 0,
            last_refill_ns: now_ns,
        }
    }

    /// Returns the configured egress rate in bytes per second.
    #[must_use]
    pub const fn rate_bytes_per_sec(&self) -> u64 {
        self.rate_bytes_per_sec
    }

    /// Returns the maximum burst capacity in bytes.
    #[must_use]
    pub const fn capacity_bytes(&self) -> u64 {
        self.capacity_bytes
    }

    /// Returns the currently available whole-byte tokens.
    #[must_use]
    pub const fn available_bytes(&self) -> u64 {
        self.available_bytes
    }

    /// Returns the timestamp (in nanoseconds) of the last refill.
    #[must_use]
    pub const fn last_refill_ns(&self) -> u64 {
        self.last_refill_ns
    }

    /// Refills tokens up to `capacity_bytes` based on elapsed nanoseconds since
    /// `last_refill_ns`. Backward or equal timestamps are safely clamped.
    pub fn refill(&mut self, now_ns: u64) {
        if now_ns <= self.last_refill_ns {
            return;
        }
        let dt_ns = (now_ns - self.last_refill_ns) as u128;
        self.last_refill_ns = now_ns;

        if self.available_bytes >= self.capacity_bytes {
            self.remainder_scaled = 0;
            return;
        }
        if self.rate_bytes_per_sec == 0 {
            return;
        }

        let earned_scaled = dt_ns * (self.rate_bytes_per_sec as u128);
        let total_scaled = self.remainder_scaled + earned_scaled;
        let added_bytes = total_scaled / NANOS_PER_SEC;
        let new_available = (self.available_bytes as u128) + added_bytes;

        if new_available >= self.capacity_bytes as u128 {
            self.available_bytes = self.capacity_bytes;
            self.remainder_scaled = 0;
        } else {
            self.available_bytes = new_available as u64;
            self.remainder_scaled = total_scaled % NANOS_PER_SEC;
        }
    }

    /// Returns `true` if `bytes` can be sent immediately without refilling.
    #[must_use]
    pub const fn can_send(&self, bytes: u64) -> bool {
        self.available_bytes >= bytes
    }

    /// Attempts to consume `bytes` tokens. Returns `true` on success and
    /// deducts `bytes`, or `false` without mutating state if insufficient.
    #[must_use]
    pub fn try_consume(&mut self, bytes: u64) -> bool {
        if self.available_bytes >= bytes {
            self.available_bytes -= bytes;
            true
        } else {
            false
        }
    }

    /// Returns the earliest timestamp (in nanoseconds, relative to the same
    /// monotonic clock as `now_ns`) when `bytes` will be available to send.
    ///
    /// Returns `self.last_refill_ns` if `bytes` can be sent immediately, or
    /// `u64::MAX` if `bytes > capacity_bytes` or `rate_bytes_per_sec == 0`
    /// with insufficient tokens.
    #[must_use]
    pub fn next_available_ns(&self, bytes: u64) -> u64 {
        if self.available_bytes >= bytes {
            return self.last_refill_ns;
        }
        if bytes > self.capacity_bytes || self.rate_bytes_per_sec == 0 {
            return u64::MAX;
        }

        let deficit_bytes = (bytes - self.available_bytes) as u128;
        let needed_scaled = (deficit_bytes * NANOS_PER_SEC).saturating_sub(self.remainder_scaled);
        let wait_ns = needed_scaled.div_ceil(self.rate_bytes_per_sec as u128);
        let wait_u64 = u64::try_from(wait_ns).unwrap_or(u64::MAX);
        self.last_refill_ns.saturating_add(wait_u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_bucket_starts_full_at_capacity() {
        let b = UdpTokenBucket::new(10_000, 2_048, 1_000_000);
        assert_eq!(b.rate_bytes_per_sec(), 10_000);
        assert_eq!(b.capacity_bytes(), 2_048);
        assert_eq!(b.available_bytes(), 2_048);
        assert_eq!(b.last_refill_ns(), 1_000_000);
        assert!(b.can_send(2_048));
        assert!(!b.can_send(2_049));
    }

    #[test]
    fn try_consume_updates_available_and_rejects_oversized() {
        let mut b = UdpTokenBucket::new(1_000, 1_500, 0);
        assert!(b.try_consume(691));
        assert_eq!(b.available_bytes(), 809);
        assert!(b.try_consume(691));
        assert_eq!(b.available_bytes(), 118);
        assert!(!b.try_consume(691));
        assert_eq!(b.available_bytes(), 118);
    }

    #[test]
    fn zero_byte_operations_are_always_allowed() {
        let mut b = UdpTokenBucket::new(0, 0, 500);
        assert!(b.can_send(0));
        assert!(b.try_consume(0));
        assert_eq!(b.next_available_ns(0), 500);
        assert!(!b.can_send(1));
        assert!(!b.try_consume(1));
        assert_eq!(b.next_available_ns(1), u64::MAX);
    }

    #[test]
    fn refill_clamps_backward_and_equal_clocks() {
        let mut b = UdpTokenBucket::new(1_000_000, 2_000, 10_000_000);
        assert!(b.try_consume(1_500));
        assert_eq!(b.available_bytes(), 500);

        b.refill(10_000_000);
        assert_eq!(b.available_bytes(), 500);
        assert_eq!(b.last_refill_ns(), 10_000_000);

        b.refill(5_000_000);
        assert_eq!(b.available_bytes(), 500);
        assert_eq!(b.last_refill_ns(), 10_000_000);
    }

    #[test]
    fn refill_has_zero_floating_point_drift_across_many_tiny_steps() {
        // 1_000 bytes/sec = 1 byte every 1_000_000 ns.
        // Step by 1_000 ns (1 microsecond) 1_000 times => must yield exactly 1 byte,
        // then 1_000_000 steps => must yield exactly 1_000 bytes without drift.
        let mut b = UdpTokenBucket::new(1_000, 2_000, 0);
        assert!(b.try_consume(2_000));
        assert_eq!(b.available_bytes(), 0);

        let mut now = 0u64;
        for _ in 0..999 {
            now += 1_000;
            b.refill(now);
            assert_eq!(b.available_bytes(), 0);
        }
        now += 1_000;
        b.refill(now);
        assert_eq!(b.available_bytes(), 1);

        // Advance another 999_000_000 ns in 1_000-ns increments => 999 more bytes.
        for _ in 0..999_000 {
            now += 1_000;
            b.refill(now);
        }
        assert_eq!(b.available_bytes(), 1_000);
    }

    #[test]
    fn refill_caps_at_capacity_and_clears_fractional_overflow() {
        let mut b = UdpTokenBucket::new(1_000_000, 1_000, 0);
        assert!(b.try_consume(1_000));
        b.refill(10_000_000_000);
        assert_eq!(b.available_bytes(), 1_000);
        // Draining and advancing 1 ns should not carry over stale remainder.
        assert!(b.try_consume(1_000));
        b.refill(10_000_000_001);
        assert_eq!(b.available_bytes(), 0);
    }

    #[test]
    fn next_available_ns_is_exact_to_the_nanosecond() {
        // 60 Hz * 300 players * 691 bytes = 12_438_000 bytes/sec
        let rate = 12_438_000;
        let mut b = UdpTokenBucket::new(rate, 691 * 10, 1_000_000_000);
        assert!(b.try_consume(691 * 10));
        assert_eq!(b.available_bytes(), 0);

        let ready_at = b.next_available_ns(691);
        assert!(ready_at > 1_000_000_000);

        // One nanosecond before `ready_at` must NOT be enough.
        b.refill(ready_at - 1);
        assert!(!b.can_send(691));

        // Exactly at `ready_at` MUST be enough.
        b.refill(ready_at);
        assert!(b.can_send(691));
        assert!(b.try_consume(691));
    }

    #[test]
    fn smooth_60hz_300_player_snapshot_pacing() {
        // 20 lobbies * 300 players * 60 Hz * 691 bytes ~= 248_760_000 bytes/sec (~2 Gbps).
        let rate = 248_760_000u64;
        let pkt_bytes = 691u64;
        let burst_cap = pkt_bytes * 300; // 1 tick burst
        let mut b = UdpTokenBucket::new(rate, burst_cap, 0);

        let tick_ns = 16_666_667u64; // ~60 Hz
        let mut now = 0u64;
        for _tick in 0..60 {
            let mut sent_this_tick = 0u64;
            for _player in 0..300 {
                if b.try_consume(pkt_bytes) {
                    sent_this_tick += 1;
                }
            }
            assert!(sent_this_tick >= 299);
            now += tick_ns;
            b.refill(now);
        }
    }

    #[test]
    fn extreme_u64_values_never_overflow_or_panic() {
        let mut b = UdpTokenBucket::new(u64::MAX, u64::MAX, 0);
        assert!(b.try_consume(1_000_000));
        b.refill(u64::MAX);
        assert_eq!(b.available_bytes(), u64::MAX);
        assert_eq!(b.next_available_ns(u64::MAX), u64::MAX);

        let b_zero_rate = UdpTokenBucket::new(0, 100, 42);
        assert_eq!(b_zero_rate.next_available_ns(100), 42);
        assert_eq!(b_zero_rate.next_available_ns(101), u64::MAX);
    }
}

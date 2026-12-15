//! Zero-allocation, fixed-capacity per-peer UDP ingress rate limiter and flood guard.

const MILLI_SCALE: u64 = 1_000;
const MILLI_SCALE_U128: u128 = 1_000;

/// Configuration for [`UdpPeerRateLimiter`] token buckets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitConfig {
    /// Sustained packet refill rate per second.
    pub packets_per_sec: u32,
    /// Maximum burst capacity in packets.
    pub burst_packets: u32,
    /// Sustained byte refill rate per second.
    pub bytes_per_sec: u32,
    /// Maximum burst capacity in bytes.
    pub burst_bytes: u32,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            packets_per_sec: 120,
            burst_packets: 240,
            bytes_per_sec: 256 * 1024,
            burst_bytes: 512 * 1024,
        }
    }
}

/// Decision returned by [`UdpPeerRateLimiter::allow_packet`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateDecision {
    /// Packet is within the peer's packet and byte rate limits.
    Allowed,
    /// Peer exceeded its packet or byte token budget.
    Throttled,
    /// Limiter has reached its fixed peer capacity and cannot track a new peer.
    TableFull,
}

#[derive(Debug, Clone)]
enum Slot {
    Empty,
    Tombstone,
    Occupied(PeerBucket),
}

#[derive(Debug, Clone)]
struct PeerBucket {
    peer_id: u64,
    packet_milli_tokens: u64,
    byte_milli_tokens: u64,
    last_refill_ms: u64,
    last_seen_ms: u64,
}

impl PeerBucket {
    fn new(peer_id: u64, now_ms: u64, config: &RateLimitConfig) -> Self {
        Self {
            peer_id,
            packet_milli_tokens: u64::from(config.burst_packets).saturating_mul(MILLI_SCALE),
            byte_milli_tokens: u64::from(config.burst_bytes).saturating_mul(MILLI_SCALE),
            last_refill_ms: now_ms,
            last_seen_ms: now_ms,
        }
    }

    fn refill_and_consume(
        &mut self,
        bytes: u32,
        now_ms: u64,
        config: &RateLimitConfig,
    ) -> RateDecision {
        if now_ms > self.last_refill_ms {
            let dt_ms = u128::from(now_ms - self.last_refill_ms);

            let max_pkt_tokens = u128::from(config.burst_packets) * MILLI_SCALE_U128;
            let added_pkt_tokens = u128::from(config.packets_per_sec) * dt_ms;
            self.packet_milli_tokens = u128::from(self.packet_milli_tokens)
                .saturating_add(added_pkt_tokens)
                .min(max_pkt_tokens) as u64;

            let max_byte_tokens = u128::from(config.burst_bytes) * MILLI_SCALE_U128;
            let added_byte_tokens = u128::from(config.bytes_per_sec) * dt_ms;
            self.byte_milli_tokens = u128::from(self.byte_milli_tokens)
                .saturating_add(added_byte_tokens)
                .min(max_byte_tokens) as u64;

            self.last_refill_ms = now_ms;
        }

        self.last_seen_ms = self.last_seen_ms.max(now_ms);

        let pkt_cost = MILLI_SCALE;
        let byte_cost = u64::from(bytes).saturating_mul(MILLI_SCALE);

        if self.packet_milli_tokens >= pkt_cost && self.byte_milli_tokens >= byte_cost {
            self.packet_milli_tokens -= pkt_cost;
            self.byte_milli_tokens -= byte_cost;
            RateDecision::Allowed
        } else {
            RateDecision::Throttled
        }
    }
}

/// SplitMix64 finalizer for uniform open-addressing probe distribution.
#[inline]
fn hash_peer_id(mut x: u64) -> usize {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    x as usize
}

/// Fixed-capacity, zero-allocation per-peer UDP ingress rate limiter.
///
/// Uses a pre-allocated open-addressed linear-probing slot table so that
/// [`UdpPeerRateLimiter::allow_packet`] performs zero heap allocations.
#[derive(Debug, Clone)]
pub struct UdpPeerRateLimiter {
    max_peers: usize,
    config: RateLimitConfig,
    slots: Vec<Slot>,
    active_count: usize,
}

impl UdpPeerRateLimiter {
    /// Creates a new rate limiter pre-allocated for up to `max_peers` concurrent peers.
    pub fn with_capacity(max_peers: usize, config: RateLimitConfig) -> Self {
        if max_peers == 0 {
            return Self {
                max_peers: 0,
                config,
                slots: Vec::new(),
                active_count: 0,
            };
        }

        // Keep load factor <= 0.5 with a power-of-two table for fast masking.
        let table_len = max_peers
            .saturating_mul(2)
            .checked_next_power_of_two()
            .unwrap_or(usize::MAX);

        Self {
            max_peers,
            config,
            slots: vec![Slot::Empty; table_len],
            active_count: 0,
        }
    }

    /// Evaluates whether a packet of `bytes` from `peer_id` at `now_ms` should be allowed.
    ///
    /// Performs zero heap allocations.
    pub fn allow_packet(&mut self, peer_id: u64, bytes: u32, now_ms: u64) -> RateDecision {
        if self.max_peers == 0 || self.slots.is_empty() {
            return RateDecision::TableFull;
        }

        let mask = self.slots.len() - 1;
        let start = hash_peer_id(peer_id) & mask;
        let mut first_tombstone: Option<usize> = None;

        for offset in 0..self.slots.len() {
            let idx = (start + offset) & mask;
            match &mut self.slots[idx] {
                Slot::Empty => {
                    let insert_idx = first_tombstone.unwrap_or(idx);
                    return self.insert_peer_at(insert_idx, peer_id, bytes, now_ms);
                }
                Slot::Tombstone => {
                    if first_tombstone.is_none() {
                        first_tombstone = Some(idx);
                    }
                }
                Slot::Occupied(bucket) if bucket.peer_id == peer_id => {
                    return bucket.refill_and_consume(bytes, now_ms, &self.config);
                }
                Slot::Occupied(_) => {}
            }
        }

        if let Some(insert_idx) = first_tombstone {
            return self.insert_peer_at(insert_idx, peer_id, bytes, now_ms);
        }

        RateDecision::TableFull
    }

    fn insert_peer_at(
        &mut self,
        idx: usize,
        peer_id: u64,
        bytes: u32,
        now_ms: u64,
    ) -> RateDecision {
        if self.active_count >= self.max_peers {
            return RateDecision::TableFull;
        }
        let mut bucket = PeerBucket::new(peer_id, now_ms, &self.config);
        let decision = bucket.refill_and_consume(bytes, now_ms, &self.config);
        self.slots[idx] = Slot::Occupied(bucket);
        self.active_count += 1;
        decision
    }

    /// Evicts peers that have been idle for at least `idle_timeout_ms` relative to `now_ms`.
    ///
    /// Returns the number of evicted peers.
    pub fn evict_idle(&mut self, now_ms: u64, idle_timeout_ms: u64) -> usize {
        let mut evicted = 0;
        for slot in &mut self.slots {
            if let Slot::Occupied(bucket) = slot {
                if now_ms.saturating_sub(bucket.last_seen_ms) >= idle_timeout_ms {
                    *slot = Slot::Tombstone;
                    self.active_count -= 1;
                    evicted += 1;
                }
            }
        }
        evicted
    }

    /// Returns the number of currently tracked active peers.
    pub fn active_peers(&self) -> usize {
        self.active_count
    }

    /// Returns the maximum number of concurrent peers this limiter can track.
    pub fn capacity(&self) -> usize {
        self.max_peers
    }

    /// Removes all tracked peers while preserving the pre-allocated slot capacity.
    pub fn clear(&mut self) {
        self.slots.fill(Slot::Empty);
        self.active_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> RateLimitConfig {
        RateLimitConfig {
            packets_per_sec: 10,
            burst_packets: 5,
            bytes_per_sec: 1_000,
            burst_bytes: 500,
        }
    }

    #[test]
    fn allows_burst_then_throttles_on_packet_limit() {
        let mut limiter = UdpPeerRateLimiter::with_capacity(16, test_config());
        assert_eq!(limiter.capacity(), 16);
        assert_eq!(limiter.active_peers(), 0);

        for _ in 0..5 {
            assert_eq!(limiter.allow_packet(42, 50, 1_000), RateDecision::Allowed);
        }
        assert_eq!(limiter.active_peers(), 1);
        assert_eq!(limiter.allow_packet(42, 50, 1_000), RateDecision::Throttled);
    }

    #[test]
    fn throttles_on_byte_limit_without_corrupting_packet_tokens() {
        let config = RateLimitConfig {
            packets_per_sec: 100,
            burst_packets: 10,
            bytes_per_sec: 100,
            burst_bytes: 200,
        };
        let mut limiter = UdpPeerRateLimiter::with_capacity(8, config);

        assert_eq!(limiter.allow_packet(7, 150, 1_000), RateDecision::Allowed);
        // 100 bytes exceeds remaining 50 bytes, so must be throttled
        assert_eq!(limiter.allow_packet(7, 100, 1_000), RateDecision::Throttled);
        // Smaller 50-byte packet still fits in both remaining byte & packet budgets
        assert_eq!(limiter.allow_packet(7, 50, 1_000), RateDecision::Allowed);
    }

    #[test]
    fn refills_tokens_deterministically_over_time() {
        let mut limiter = UdpPeerRateLimiter::with_capacity(8, test_config());

        // Drain all 5 burst packets (5 * 100 = 500 bytes)
        for _ in 0..5 {
            assert_eq!(limiter.allow_packet(1, 100, 1_000), RateDecision::Allowed);
        }
        assert_eq!(limiter.allow_packet(1, 100, 1_000), RateDecision::Throttled);

        // At 10 packets/sec and 1000 bytes/sec, 200ms refills 2 packets and 200 bytes
        assert_eq!(limiter.allow_packet(1, 100, 1_200), RateDecision::Allowed);
        assert_eq!(limiter.allow_packet(1, 100, 1_200), RateDecision::Allowed);
        assert_eq!(limiter.allow_packet(1, 100, 1_200), RateDecision::Throttled);

        // Long idle refills up to burst cap, never exceeding burst
        assert_eq!(limiter.allow_packet(1, 100, 100_000), RateDecision::Allowed);
        for _ in 0..4 {
            assert_eq!(limiter.allow_packet(1, 100, 100_000), RateDecision::Allowed);
        }
        assert_eq!(
            limiter.allow_packet(1, 100, 100_000),
            RateDecision::Throttled
        );
    }

    #[test]
    fn backward_and_equal_timestamps_do_not_underflow_or_refill() {
        let mut limiter = UdpPeerRateLimiter::with_capacity(8, test_config());

        for _ in 0..5 {
            assert_eq!(limiter.allow_packet(99, 10, 5_000), RateDecision::Allowed);
        }
        assert_eq!(limiter.allow_packet(99, 10, 5_000), RateDecision::Throttled);

        // Backward timestamp must not panic/underflow and must not grant tokens
        assert_eq!(limiter.allow_packet(99, 10, 4_000), RateDecision::Throttled);
        // Subsequent forward timestamp relative to 5_000 (not 4_000) refills properly
        assert_eq!(limiter.allow_packet(99, 10, 5_100), RateDecision::Allowed);
    }

    #[test]
    fn table_full_and_idle_eviction_reuse_tombstones() {
        let mut limiter = UdpPeerRateLimiter::with_capacity(3, test_config());

        assert_eq!(limiter.allow_packet(10, 10, 1_000), RateDecision::Allowed);
        assert_eq!(limiter.allow_packet(20, 10, 2_000), RateDecision::Allowed);
        assert_eq!(limiter.allow_packet(30, 10, 3_000), RateDecision::Allowed);
        assert_eq!(limiter.active_peers(), 3);

        // 4th peer is rejected when table is full
        assert_eq!(limiter.allow_packet(40, 10, 3_500), RateDecision::TableFull);
        assert_eq!(limiter.active_peers(), 3);

        // Existing peers still work even when table is full
        assert_eq!(limiter.allow_packet(20, 10, 3_500), RateDecision::Allowed);

        // Evict peers idle >= 2000ms at now_ms = 4000 (peer 10 last seen at 1000 -> idle 3000ms;
        // peer 20 at 3500 -> idle 500ms; peer 30 at 3000 -> idle 1000ms)
        let evicted = limiter.evict_idle(4_000, 2_000);
        assert_eq!(evicted, 1);
        assert_eq!(limiter.active_peers(), 2);

        // New peer 40 can now take the freed slot
        assert_eq!(limiter.allow_packet(40, 10, 4_000), RateDecision::Allowed);
        assert_eq!(limiter.active_peers(), 3);
    }

    #[test]
    fn clear_and_clone_preserve_full_capacity() {
        let mut limiter = UdpPeerRateLimiter::with_capacity(4, test_config());
        assert_eq!(limiter.allow_packet(1, 10, 100), RateDecision::Allowed);
        assert_eq!(limiter.allow_packet(2, 10, 100), RateDecision::Allowed);
        assert_eq!(limiter.active_peers(), 2);

        let mut cloned = limiter.clone();
        assert_eq!(cloned.capacity(), 4);
        assert_eq!(cloned.active_peers(), 2);
        assert_eq!(cloned.allow_packet(3, 10, 100), RateDecision::Allowed);
        assert_eq!(cloned.active_peers(), 3);
        // Original is unaffected
        assert_eq!(limiter.active_peers(), 2);

        limiter.clear();
        assert_eq!(limiter.capacity(), 4);
        assert_eq!(limiter.active_peers(), 0);
        for peer in 10..14 {
            assert_eq!(limiter.allow_packet(peer, 10, 200), RateDecision::Allowed);
        }
        assert_eq!(limiter.allow_packet(99, 10, 200), RateDecision::TableFull);
    }

    #[test]
    fn zero_capacity_limiter_returns_table_full_safely() {
        let mut limiter = UdpPeerRateLimiter::with_capacity(0, test_config());
        assert_eq!(limiter.capacity(), 0);
        assert_eq!(limiter.active_peers(), 0);
        assert_eq!(limiter.allow_packet(1, 10, 100), RateDecision::TableFull);
        assert_eq!(limiter.evict_idle(100, 10), 0);
        limiter.clear();
        assert_eq!(limiter.capacity(), 0);
    }

    #[test]
    fn repeated_evictions_and_reinsertions_do_not_exhaust_probe_table() {
        let mut limiter = UdpPeerRateLimiter::with_capacity(4, test_config());

        for round in 0..50u64 {
            let t = round * 10_000;
            for offset in 0..4u64 {
                let peer_id = round * 4 + offset + 1;
                assert_eq!(
                    limiter.allow_packet(peer_id, 10, t),
                    RateDecision::Allowed,
                    "round {round}, peer {peer_id}"
                );
            }
            assert_eq!(limiter.active_peers(), 4);
            assert_eq!(limiter.evict_idle(t + 5_000, 5_000), 4);
            assert_eq!(limiter.active_peers(), 0);
        }
    }

    #[test]
    fn oversized_single_packet_is_throttled_and_does_not_drain_tokens() {
        let mut limiter = UdpPeerRateLimiter::with_capacity(4, test_config());
        // burst_bytes is 500, so 600 bytes must be throttled without draining packet tokens
        assert_eq!(limiter.allow_packet(1, 600, 1_000), RateDecision::Throttled);
        for _ in 0..5 {
            assert_eq!(limiter.allow_packet(1, 100, 1_000), RateDecision::Allowed);
        }
    }
}

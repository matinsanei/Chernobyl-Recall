#pragma once

// /Shared/NetcodeQos.hpp
// Header-only, zero-allocation Quality-of-Service primitives shared by the
// Dedicated Server, Master Server, and Client-Mod:
//   - SequenceWindow  : anti-replay / reorder bitmap for discrete event streams
//   - TokenBucket     : per-peer packet and connection rate limiting
//   - RttEstimator    : RFC 6298-style smoothed RTT + jitter estimator
//   - PriorityAccumulator / relevancy helpers : CoD-style interest management
//
// Everything in this header is constexpr-friendly, noexcept, and performs no
// dynamic heap allocation.

#include "GameTypes.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace chornobyl::net {

// -----------------------------------------------------------------------------
// Snapshot batching & interest-management defaults
// -----------------------------------------------------------------------------

/// Maximum player states packed into a single S2C_PlayerStateBatch datagram.
inline constexpr std::size_t kSnapshotBatchMaxEntries = 24;

/// Interest tiers (UE centimeters). Update rate scales down with distance.
inline constexpr float kInterestNearRadiusCm = 2500.0f;   // 25m  -> full tick rate
inline constexpr float kInterestMidRadiusCm  = 15000.0f;  // 150m -> ~20Hz
inline constexpr float kInterestCullRadiusCm = 200000.0f; // 2km  -> ~5Hz then culled

/// Priority gain (units per second) consumed by a 1.0 threshold accumulator.
inline constexpr float kPriorityGainNearPerSec = 120.0f;
inline constexpr float kPriorityGainMidPerSec  = 20.0f;
inline constexpr float kPriorityGainFarPerSec  = 5.0f;
inline constexpr float kPriorityThreshold      = 1.0f;
inline constexpr float kPriorityMaxAccum       = 4.0f;

// -----------------------------------------------------------------------------
// SequenceWindow: 64-bit sliding replay window
// -----------------------------------------------------------------------------

/// Accepts strictly-increasing sequence numbers while absorbing bounded reordering,
/// and rejects duplicates/replays older than the 64-entry window. Uses 32-bit
/// serial-number arithmetic (RFC 1982) so wraparound from 0xFFFFFFFF to 0 works.
class SequenceWindow {
public:
    static constexpr std::size_t kWindowBits = 64;

    [[nodiscard]] bool accept(uint32_t sequence) noexcept {
        if (!initialized_) {
            initialized_ = true;
            latest_      = sequence;
            bitmap_      = 1ULL;
            return true;
        }

        // Signed difference orders serial numbers across the wrap boundary.
        if (static_cast<int32_t>(sequence - latest_) > 0) {
            const uint32_t shift = sequence - latest_;
            bitmap_ = (shift >= kWindowBits) ? 1ULL : ((bitmap_ << shift) | 1ULL);
            latest_ = sequence;
            return true;
        }

        const uint32_t behind = latest_ - sequence;
        if (behind >= kWindowBits) {
            return false; // Too old to track
        }
        const uint64_t bit = 1ULL << behind;
        if ((bitmap_ & bit) != 0) {
            return false; // Duplicate / replay
        }
        bitmap_ |= bit;
        return true;
    }

    void reset() noexcept {
        bitmap_      = 0;
        latest_      = 0;
        initialized_ = false;
    }

    [[nodiscard]] bool initialized() const noexcept { return initialized_; }
    [[nodiscard]] uint32_t latest() const noexcept { return latest_; }

private:
    uint64_t bitmap_      = 0;
    uint32_t latest_      = 0;
    bool     initialized_ = false;
};

// -----------------------------------------------------------------------------
// TokenBucket: per-peer rate limiting
// -----------------------------------------------------------------------------

/// Classic token bucket. Not configured => unlimited (always allows), so a
/// zero-initialized instance is permissive until explicitly configured.
class TokenBucket {
public:
    void configure(float ratePerSec, float burst) noexcept {
        ratePerSec_  = std::max(ratePerSec, 0.0f);
        burst_       = std::max(burst, 1.0f);
        tokens_      = burst_;
        lastRefillMs_ = 0;
        configured_  = (ratePerSec_ > 0.0f);
    }

    /// Refills by elapsed wall time, then consumes `cost` tokens if available.
    [[nodiscard]] bool tryConsume(uint64_t nowMs, float cost = 1.0f) noexcept {
        if (!configured_) {
            return true;
        }
        if (lastRefillMs_ == 0 || nowMs < lastRefillMs_) {
            lastRefillMs_ = nowMs;
        } else {
            const uint64_t elapsedMs = nowMs - lastRefillMs_;
            if (elapsedMs > 0) {
                const float refill = ratePerSec_ * (static_cast<float>(elapsedMs) / 1000.0f);
                tokens_ = std::min(burst_, tokens_ + refill);
                lastRefillMs_ = nowMs;
            }
        }
        if (tokens_ >= cost) {
            tokens_ -= cost;
            return true;
        }
        return false;
    }

    [[nodiscard]] float available() const noexcept { return tokens_; }
    [[nodiscard]] bool configured() const noexcept { return configured_; }
    void reset() noexcept { configured_ = false; tokens_ = 0.0f; lastRefillMs_ = 0; }

private:
    float    ratePerSec_  = 0.0f;
    float    burst_       = 1.0f;
    float    tokens_      = 0.0f;
    uint64_t lastRefillMs_ = 0;
    bool     configured_  = false;
};

// -----------------------------------------------------------------------------
// RttEstimator: smoothed RTT, jitter (mean deviation) and loss accounting
// -----------------------------------------------------------------------------

class RttEstimator {
public:
    void onSample(float rttMs) noexcept {
        if (!std::isfinite(rttMs)) {
            return;
        }
        rttMs = std::clamp(rttMs, 0.0f, 5000.0f);
        if (!hasSample_) {
            srttMs_  = rttMs;
            // Jitter starts at zero: seeding it to RTT/2 (the RFC 6298 retransmit
            // rule) would make an interpolation-time consumer jump a full RTT into
            // the past on the first pong. Real jitter shows up on the second sample.
            jitterMs_ = 0.0f;
            hasSample_ = true;
            return;
        }
        jitterMs_ = 0.75f * jitterMs_ + 0.25f * std::abs(srttMs_ - rttMs);
        srttMs_   = 0.875f * srttMs_ + 0.125f * rttMs;
    }

    /// Counts sent vs received datagrams to derive a bounded loss estimate.
    void recordSent() noexcept { ++sent_; }
    void recordReceived() noexcept { ++received_; }

    [[nodiscard]] float srttMs() const noexcept { return srttMs_; }
    [[nodiscard]] float jitterMs() const noexcept { return jitterMs_; }
    [[nodiscard]] uint16_t srttRounded() const noexcept { return clampToU16(srttMs_); }
    [[nodiscard]] uint16_t jitterRounded() const noexcept { return clampToU16(jitterMs_); }
    [[nodiscard]] bool hasSample() const noexcept { return hasSample_; }

    [[nodiscard]] uint16_t lossPermille() const noexcept {
        const uint64_t total = sent_;
        if (total == 0) {
            return 0;
        }
        const uint64_t lost = (received_ >= total) ? 0 : (total - received_);
        const uint64_t permille = (lost * 1000ULL) / total;
        return static_cast<uint16_t>(std::min<uint64_t>(permille, 1000ULL));
    }

    void reset() noexcept {
        srttMs_   = 0.0f;
        jitterMs_ = 0.0f;
        sent_     = 0;
        received_ = 0;
        hasSample_ = false;
    }

private:
    [[nodiscard]] static uint16_t clampToU16(float v) noexcept {
        if (v <= 0.0f) {
            return 0;
        }
        if (v >= 65535.0f) {
            return 65535;
        }
        return static_cast<uint16_t>(v);
    }

    float    srttMs_    = 0.0f;
    float    jitterMs_  = 0.0f;
    uint64_t sent_      = 0;
    uint64_t received_  = 0;
    bool     hasSample_ = false;
};

// -----------------------------------------------------------------------------
// Interest management: distance-tiered replication priority
// -----------------------------------------------------------------------------

/// Returns the per-second priority gain for a target at `distanceCm`.
/// Returns 0.0f when the target is outside the cull radius.
[[nodiscard]] inline float interestGainPerSec(float distanceCm) noexcept {
    if (distanceCm <= kInterestNearRadiusCm) {
        return kPriorityGainNearPerSec;
    }
    if (distanceCm <= kInterestMidRadiusCm) {
        return kPriorityGainMidPerSec;
    }
    if (distanceCm <= kInterestCullRadiusCm) {
        return kPriorityGainFarPerSec;
    }
    return 0.0f;
}

/// Distance-squared variant to avoid a sqrt on the hot path.
[[nodiscard]] inline float interestGainPerSecSq(float distanceSquaredCm) noexcept {
    if (distanceSquaredCm <= kInterestNearRadiusCm * kInterestNearRadiusCm) {
        return kPriorityGainNearPerSec;
    }
    if (distanceSquaredCm <= kInterestMidRadiusCm * kInterestMidRadiusCm) {
        return kPriorityGainMidPerSec;
    }
    if (distanceSquaredCm <= kInterestCullRadiusCm * kInterestCullRadiusCm) {
        return kPriorityGainFarPerSec;
    }
    return 0.0f;
}

/// Fixed-capacity, priority-sorted selection of due snapshot entries.
/// Insertion keeps the highest-priority entries; zero heap allocations.
class PrioritySelection {
public:
    explicit PrioritySelection(std::size_t capacity = kSnapshotBatchMaxEntries) noexcept
        : capacity_(std::min<std::size_t>(capacity, kSnapshotBatchMaxEntries))
    {
    }

    void clear() noexcept { count_ = 0; }

    void insert(uint16_t playerId, float priority) noexcept {
        if (capacity_ == 0) {
            return;
        }
        // Reject items that cannot beat anything when the buffer is full.
        if (count_ >= capacity_ && priority <= priority_[count_ - 1]) {
            return;
        }

        std::size_t pos = (count_ < capacity_) ? count_ : capacity_ - 1;
        while (pos > 0 && priority > priority_[pos - 1]) {
            if (pos < capacity_) {
                playerId_[pos] = playerId_[pos - 1];
                priority_[pos] = priority_[pos - 1];
            }
            --pos;
        }
        playerId_[pos] = playerId;
        priority_[pos] = priority;
        if (count_ < capacity_) {
            ++count_;
        }
    }

    [[nodiscard]] std::size_t size() const noexcept { return count_; }
    [[nodiscard]] uint16_t playerIdAt(std::size_t i) const noexcept { return playerId_[i]; }
    [[nodiscard]] float priorityAt(std::size_t i) const noexcept { return priority_[i]; }

private:
    std::size_t                    capacity_ = kSnapshotBatchMaxEntries;
    std::size_t                    count_    = 0;
    std::array<uint16_t, kSnapshotBatchMaxEntries> playerId_{};
    std::array<float, kSnapshotBatchMaxEntries>    priority_{};
};

} // namespace chornobyl::net

#pragma once

// /Dedicated-Server/include/LagCompensator.hpp
// Zero-allocation 60-tick circular history ring buffer for server-side Hit Rewind
// (Lag Compensation) with stance-aware capsule height adjustment (Standing/Crouching/Sliding).

#include "NetworkPackets.hpp"

#include <array>
#include <cstddef>
#include <cstdint>

namespace chornobyl::server {

inline constexpr std::size_t kLagHistoryCapacity        = 64;     // ~1066ms at 60Hz
inline constexpr uint64_t    kMaxLagRewindMs            = 250ULL; // Anti-lag-switch clamp
inline constexpr float       kStandingCapsuleHeightCm   = 180.0f;
inline constexpr float       kCrouchingCapsuleHeightCm  = 120.0f;
inline constexpr float       kSlidingCapsuleHeightCm    = 85.0f;
inline constexpr float       kPlayerCapsuleRadiusCm     = 42.0f;

struct PlayerHitboxSnapshot {
    bool       active      = false;
    net::Vec3f position{};
    uint16_t   stanceFlags = net::FLAG_NONE;
};

struct WorldSnapshot {
    uint64_t timestampMs = 0;
    std::array<PlayerHitboxSnapshot, net::kMaxLobbyPlayers> players{};
};

/// Pre-allocated circular buffer for 1-second player hitbox rewind (zero heap allocations).
class LagCompensator {
public:
    LagCompensator() noexcept = default;

    /// Records a full world snapshot at the end of a server tick.
    void recordSnapshot(
        uint64_t timestampMs,
        const std::array<PlayerHitboxSnapshot, net::kMaxLobbyPlayers>& players) noexcept;

    /// Interpolates a player's position and stance-adjusted capsule height at
    /// `clientRenderTimestampMs`, clamped to [serverNowMs - 250ms, serverNowMs].
    [[nodiscard]] bool getRewoundPlayerPose(
        uint16_t playerId,
        uint64_t serverNowMs,
        uint64_t clientRenderTimestampMs,
        net::Vec3f& outPos,
        float& outCapsuleHeightCm) const noexcept;

    /// Returns capsule height in cm adjusted for FLAG_SLIDING / FLAG_CROUCHING.
    [[nodiscard]] static constexpr float capsuleHeightForStance(uint16_t stanceFlags) noexcept {
        if ((stanceFlags & net::FLAG_SLIDING) != 0) {
            return kSlidingCapsuleHeightCm;
        }
        if ((stanceFlags & net::FLAG_CROUCHING) != 0) {
            return kCrouchingCapsuleHeightCm;
        }
        return kStandingCapsuleHeightCm;
    }

    /// Exact ray-vs-vertical-capsule intersection test (zero allocations).
    [[nodiscard]] static bool rayIntersectsCapsule(
        const net::Vec3f& rayOrigin,
        const net::Vec3f& rayDir,
        const net::Vec3f& capsuleBase,
        float capsuleHeightCm,
        float capsuleRadiusCm,
        float& outHitDistCm) noexcept;

    [[nodiscard]] std::size_t snapshotCount() const noexcept { return count_; }

private:
    std::array<WorldSnapshot, kLagHistoryCapacity> history_{};
    std::size_t head_  = 0; // Next write slot
    std::size_t count_ = 0; // Number of valid snapshots (<= kLagHistoryCapacity)
};

} // namespace chornobyl::server

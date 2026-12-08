#pragma once

// /Client-Mod/include/SnapshotInterpolator.hpp
// Per-entity circular snapshot buffer with kInterpolationDelayMs = 50ms.
// Linearly interpolates Position (X,Y,Z) and shortest-arc Yaw/Pitch while
// snapping discrete StanceFlags cleanly to prevent rubber-banding.

#include "NetworkPackets.hpp"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>

namespace chernobyl::client {

inline constexpr uint64_t    kInterpolationDelayMs    = 50ULL;
inline constexpr uint32_t    kMinInterpolationDelayMs = 33;
inline constexpr uint32_t    kMaxInterpolationDelayMs = 400;
inline constexpr std::size_t kEntitySnapshotRingSize  = 16;

struct EntitySnapshot {
    bool       valid            = false;
    uint64_t   timestampMs      = 0;
    net::Vec3f position{};
    float      yawDeg           = 0.0f;
    float      pitchDeg         = 0.0f;
    uint16_t   stanceFlags      = net::FLAG_NONE;
    uint16_t   equippedWeaponId = 0;
};

struct InterpolatedPose {
    net::Vec3f position{};
    float      yawDeg           = 0.0f;
    float      pitchDeg         = 0.0f;
    uint16_t   stanceFlags      = net::FLAG_NONE;
    uint16_t   equippedWeaponId = 0;
};

class SnapshotInterpolator {
public:
    SnapshotInterpolator() noexcept = default;

    void reset() noexcept;

    void pushSnapshot(uint64_t serverTimestampMs, const net::S2C_PlayerStatePacket& state) noexcept;

    /// Adapts the render-time buffer to measured jitter / update rate.
    void setInterpolationDelayMs(uint32_t delayMs) noexcept {
        interpolationDelayMs_ = std::clamp<uint32_t>(delayMs, kMinInterpolationDelayMs, kMaxInterpolationDelayMs);
    }
    [[nodiscard]] uint32_t interpolationDelayMs() const noexcept { return interpolationDelayMs_; }

    /// Evaluates pose at (renderTimeMs - interpolationDelayMs).
    [[nodiscard]] bool sampleInterpolated(uint64_t renderTimeMs, InterpolatedPose& outPose) const noexcept;

    [[nodiscard]] static float lerpAngleShortestArc(float aDeg, float bDeg, float alpha) noexcept;

private:
    std::array<EntitySnapshot, kEntitySnapshotRingSize> ring_{};
    std::size_t head_  = 0;
    std::size_t count_ = 0;
    uint32_t    interpolationDelayMs_ = static_cast<uint32_t>(kInterpolationDelayMs);
};

} // namespace chernobyl::client

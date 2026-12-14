#pragma once

// /Shared/UnitParity.hpp
// Header-only, constexpr, noexcept, zero-allocation meter-scale world bounds,
// AOI distance checks, and NaN/Inf-safe quantization helpers matching
// Shared/NetworkPackets.hpp and Control-Plane/src/unit_parity.rs.

#include "GameTypes.hpp"
#include "NetcodeQos.hpp"

#include <algorithm>
#include <cstdint>
#include <limits>

namespace chernobyl::net {

// -----------------------------------------------------------------------------
// Canonical Meter-Scale World Bounds & AOI Constants
// -----------------------------------------------------------------------------

inline constexpr float kWorldMinMeters        = -20000.0f;
inline constexpr float kWorldMaxMeters        = 20000.0f;
inline constexpr float kWorldHalfExtentMeters = 20000.0f;
inline constexpr float kWorldMinZMeters       = -500.0f;
inline constexpr float kWorldMaxZMeters       = 2000.0f;

inline constexpr float kMaxHorizontalSpeedMps     = 18.0f; // 1800.0 cm/s
inline constexpr float kAoiNearRadiusMeters       = kInterestNearRadiusCm * 0.01f;
inline constexpr float kAoiMidRadiusMeters        = kInterestMidRadiusCm * 0.01f;
inline constexpr float kAoiCullRadiusMeters       = kInterestCullRadiusCm * 0.01f;
inline constexpr float kLootInteractMaxDistMeters = kLootInteractMaxDistCm * 0.01f;

// -----------------------------------------------------------------------------
// Finite Checks & World-Space Meter Sanitization / Clamping
// -----------------------------------------------------------------------------

/// Portable C++20 constexpr finite check (avoids non-constexpr std::isfinite).
[[nodiscard]] constexpr bool isFiniteScalar(float v) noexcept {
    return (v == v)
        && (v >= -std::numeric_limits<float>::max())
        && (v <= std::numeric_limits<float>::max());
}

/// Rejects NaN/Inf (returning 0.0f) and clamps finite meter coordinates to
/// [kWorldMinMeters, kWorldMaxMeters] ([-20000.0f, 20000.0f]).
[[nodiscard]] constexpr float sanitizeMeters(float meters) noexcept {
    if (!isFiniteScalar(meters)) {
        return 0.0f;
    }
    const float clamped = std::clamp(meters, kWorldMinMeters, kWorldMaxMeters);
    return (clamped == 0.0f) ? 0.0f : clamped;
}

[[nodiscard]] constexpr float clampWorldMeters(float meters) noexcept {
    return sanitizeMeters(meters);
}

[[nodiscard]] constexpr Vec2f clampWorldMeters(const Vec2f& posMeters) noexcept {
    return Vec2f{
        sanitizeMeters(posMeters.x),
        sanitizeMeters(posMeters.y),
    };
}

[[nodiscard]] constexpr Vec3f clampWorldMeters(const Vec3f& posMeters) noexcept {
    return Vec3f{
        sanitizeMeters(posMeters.x),
        sanitizeMeters(posMeters.y),
        sanitizeMeters(posMeters.z),
    };
}

// -----------------------------------------------------------------------------
// Area-of-Interest (AOI) Distance Checks in Meters
// -----------------------------------------------------------------------------

[[nodiscard]] constexpr bool isWithinAoiMeters(
    const Vec3f& a,
    const Vec3f& b,
    float radiusMeters = kAoiCullRadiusMeters) noexcept
{
    if (!isFiniteScalar(a.x) || !isFiniteScalar(a.y) || !isFiniteScalar(a.z) ||
        !isFiniteScalar(b.x) || !isFiniteScalar(b.y) || !isFiniteScalar(b.z) ||
        !isFiniteScalar(radiusMeters) || radiusMeters < 0.0f) {
        return false;
    }
    const double dx = static_cast<double>(a.x) - static_cast<double>(b.x);
    const double dy = static_cast<double>(a.y) - static_cast<double>(b.y);
    const double dz = static_cast<double>(a.z) - static_cast<double>(b.z);
    const double r  = static_cast<double>(radiusMeters);
    return (dx * dx + dy * dy + dz * dz) <= (r * r);
}

[[nodiscard]] constexpr bool isWithinAoiMeters(
    const Vec2f& a,
    const Vec2f& b,
    float radiusMeters = kAoiCullRadiusMeters) noexcept
{
    if (!isFiniteScalar(a.x) || !isFiniteScalar(a.y) ||
        !isFiniteScalar(b.x) || !isFiniteScalar(b.y) ||
        !isFiniteScalar(radiusMeters) || radiusMeters < 0.0f) {
        return false;
    }
    const double dx = static_cast<double>(a.x) - static_cast<double>(b.x);
    const double dy = static_cast<double>(a.y) - static_cast<double>(b.y);
    const double r  = static_cast<double>(radiusMeters);
    return (dx * dx + dy * dy) <= (r * r);
}

// -----------------------------------------------------------------------------
// NaN/Inf-Safe Quantization Helpers (Rust unit_parity.rs & NetworkPackets.hpp)
// -----------------------------------------------------------------------------

/// Quantizes pitch in degrees ([-90.0f, 90.0f]) to uint16_t, returning 0 on
/// NaN/Inf to match Control-Plane/src/unit_parity.rs::quantize_pitch.
[[nodiscard]] constexpr uint16_t quantizePitchSafe(float pitchDegrees) noexcept {
    if (!isFiniteScalar(pitchDegrees)) {
        return 0;
    }
    const float clamped = std::clamp(pitchDegrees, -90.0f, 90.0f);
    return static_cast<uint16_t>(((clamped + 90.0f) / 180.0f) * 65535.0f + 0.5f);
}

/// Quantizes 3D velocity (cm/s) to Vec3i16 clamped to [-32767, 32767],
/// returning 0 per non-finite component to match unit_parity.rs::quantize_velocity.
[[nodiscard]] constexpr Vec3i16 quantizeVelocitySafe(float vx, float vy, float vz) noexcept {
    auto clampI16 = [](float v) noexcept -> int16_t {
        if (!isFiniteScalar(v)) {
            return 0;
        }
        if (v > 32767.0f) {
            return 32767;
        }
        if (v < -32767.0f) {
            return -32767;
        }
        return static_cast<int16_t>(v);
    };
    return Vec3i16{clampI16(vx), clampI16(vy), clampI16(vz)};
}

} // namespace chernobyl::net

#include "SnapshotInterpolator.hpp"

#include <algorithm>
#include <cmath>

namespace chernobyl::client {

void SnapshotInterpolator::reset() noexcept {
    head_  = 0;
    count_ = 0;
    for (auto& s : ring_) {
        s.valid = false;
    }
}

void SnapshotInterpolator::pushSnapshot(
    uint64_t serverTimestampMs,
    const net::S2C_PlayerStatePacket& state) noexcept
{
    EntitySnapshot& slot  = ring_[head_];
    slot.valid            = true;
    slot.timestampMs      = serverTimestampMs;
    slot.position         = state.position;
    slot.yawDeg           = net::dequantizeYaw(state.yawQuantized);
    slot.pitchDeg         = net::dequantizePitch(state.pitchQuantized);
    slot.stanceFlags      = state.stanceFlags;
    slot.equippedWeaponId = state.equippedWeaponId;

    head_ = (head_ + 1) % kEntitySnapshotRingSize;
    if (count_ < kEntitySnapshotRingSize) {
        ++count_;
    }
}

float SnapshotInterpolator::lerpAngleShortestArc(float aDeg, float bDeg, float alpha) noexcept {
    float delta = std::fmod(bDeg - aDeg, 360.0f);
    if (delta > 180.0f) {
        delta -= 360.0f;
    } else if (delta < -180.0f) {
        delta += 360.0f;
    }
    return aDeg + delta * alpha;
}

bool SnapshotInterpolator::sampleInterpolated(
    uint64_t renderTimeMs,
    InterpolatedPose& outPose) const noexcept
{
    if (count_ == 0) {
        return false;
    }

    const uint64_t targetMs = (renderTimeMs > interpolationDelayMs_)
        ? (renderTimeMs - interpolationDelayMs_)
        : 0ULL;

    const std::size_t oldestIdx = (count_ == kEntitySnapshotRingSize) ? head_ : 0;

    const EntitySnapshot* prevSnap = nullptr;
    const EntitySnapshot* nextSnap = nullptr;

    for (std::size_t i = 0; i < count_; ++i) {
        const std::size_t idx = (oldestIdx + i) % kEntitySnapshotRingSize;
        const EntitySnapshot& snap = ring_[idx];
        if (!snap.valid) continue;

        if (snap.timestampMs <= targetMs) {
            prevSnap = &snap;
        } else {
            nextSnap = &snap;
            break;
        }
    }

    if (prevSnap == nullptr && nextSnap == nullptr) {
        return false;
    }

    if (prevSnap == nullptr) {
        outPose = InterpolatedPose{
            .position         = nextSnap->position,
            .yawDeg           = nextSnap->yawDeg,
            .pitchDeg         = nextSnap->pitchDeg,
            .stanceFlags      = nextSnap->stanceFlags,
            .equippedWeaponId = nextSnap->equippedWeaponId,
        };
        return true;
    }

    if (nextSnap == nullptr) {
        outPose = InterpolatedPose{
            .position         = prevSnap->position,
            .yawDeg           = prevSnap->yawDeg,
            .pitchDeg         = prevSnap->pitchDeg,
            .stanceFlags      = prevSnap->stanceFlags,
            .equippedWeaponId = prevSnap->equippedWeaponId,
        };
        return true;
    }

    const uint64_t spanMs = nextSnap->timestampMs - prevSnap->timestampMs;
    const float alpha = (spanMs > 0)
        ? std::clamp(static_cast<float>(targetMs - prevSnap->timestampMs) / static_cast<float>(spanMs), 0.0f, 1.0f)
        : 0.0f;

    outPose.position = net::Vec3f{
        prevSnap->position.x + (nextSnap->position.x - prevSnap->position.x) * alpha,
        prevSnap->position.y + (nextSnap->position.y - prevSnap->position.y) * alpha,
        prevSnap->position.z + (nextSnap->position.z - prevSnap->position.z) * alpha,
    };
    outPose.yawDeg   = lerpAngleShortestArc(prevSnap->yawDeg, nextSnap->yawDeg, alpha);
    outPose.pitchDeg = prevSnap->pitchDeg + (nextSnap->pitchDeg - prevSnap->pitchDeg) * alpha;

    // Snap discrete StanceFlags & weapon cleanly (never interpolate bitmasks)
    const EntitySnapshot* activeSnap = (alpha >= 0.5f) ? nextSnap : prevSnap;
    outPose.stanceFlags      = activeSnap->stanceFlags;
    outPose.equippedWeaponId = activeSnap->equippedWeaponId;
    return true;
}

} // namespace chernobyl::client

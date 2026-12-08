#include "LagCompensator.hpp"

#include <algorithm>
#include <cmath>

namespace chernobyl::server {

void LagCompensator::recordSnapshot(
    uint64_t timestampMs,
    const std::array<PlayerHitboxSnapshot, net::kMaxLobbyPlayers>& players) noexcept
{
    WorldSnapshot& slot = history_[head_];
    slot.timestampMs    = timestampMs;
    slot.players        = players;
    head_               = (head_ + 1) % kLagHistoryCapacity;
    if (count_ < kLagHistoryCapacity) {
        ++count_;
    }
}

bool LagCompensator::getRewoundPlayerPose(
    uint16_t playerId,
    uint64_t serverNowMs,
    uint64_t clientRenderTimestampMs,
    net::Vec3f& outPos,
    float& outCapsuleHeightCm) const noexcept
{
    if (count_ == 0 || playerId >= net::kMaxLobbyPlayers) {
        return false;
    }

    // Clamp target timestamp to [serverNowMs - kMaxLagRewindMs, serverNowMs]
    const uint64_t minAllowedMs = (serverNowMs > kMaxLagRewindMs) ? (serverNowMs - kMaxLagRewindMs) : 0ULL;
    uint64_t targetMs = clientRenderTimestampMs;
    if (targetMs == 0 || targetMs > serverNowMs) {
        targetMs = serverNowMs;
    } else if (targetMs < minAllowedMs) {
        targetMs = minAllowedMs;
    }

    // Oldest entry index in circular buffer
    const std::size_t oldestIdx = (count_ == kLagHistoryCapacity) ? head_ : 0;

    // Walk chronologically from oldest to newest to bracket targetMs
    const WorldSnapshot* prevSnap = nullptr;
    const WorldSnapshot* nextSnap = nullptr;

    for (std::size_t i = 0; i < count_; ++i) {
        const std::size_t idx = (oldestIdx + i) % kLagHistoryCapacity;
        const WorldSnapshot& snap = history_[idx];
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

    // If targetMs is before the oldest recorded snapshot, use oldest
    if (prevSnap == nullptr) {
        const PlayerHitboxSnapshot& p = nextSnap->players[playerId];
        if (!p.active) return false;
        outPos = p.position;
        outCapsuleHeightCm = capsuleHeightForStance(p.stanceFlags);
        return true;
    }

    // If targetMs is at or after the newest recorded snapshot, use newest
    if (nextSnap == nullptr) {
        const PlayerHitboxSnapshot& p = prevSnap->players[playerId];
        if (!p.active) return false;
        outPos = p.position;
        outCapsuleHeightCm = capsuleHeightForStance(p.stanceFlags);
        return true;
    }

    const PlayerHitboxSnapshot& pA = prevSnap->players[playerId];
    const PlayerHitboxSnapshot& pB = nextSnap->players[playerId];
    if (!pA.active || !pB.active) {
        // If player just spawned/died between snapshots, fall back to whichever is active
        if (pB.active) {
            outPos = pB.position;
            outCapsuleHeightCm = capsuleHeightForStance(pB.stanceFlags);
            return true;
        }
        return false;
    }

    const uint64_t spanMs = nextSnap->timestampMs - prevSnap->timestampMs;
    const float alpha = (spanMs > 0)
        ? std::clamp(static_cast<float>(targetMs - prevSnap->timestampMs) / static_cast<float>(spanMs), 0.0f, 1.0f)
        : 0.0f;

    outPos.x = pA.position.x + (pB.position.x - pA.position.x) * alpha;
    outPos.y = pA.position.y + (pB.position.y - pA.position.y) * alpha;
    outPos.z = pA.position.z + (pB.position.z - pA.position.z) * alpha;

    // Interpolate capsule height smoothly between stances
    const float hA = capsuleHeightForStance(pA.stanceFlags);
    const float hB = capsuleHeightForStance(pB.stanceFlags);
    outCapsuleHeightCm = hA + (hB - hA) * alpha;
    return true;
}

bool LagCompensator::rayIntersectsCapsule(
    const net::Vec3f& rayOrigin,
    const net::Vec3f& rayDir,
    const net::Vec3f& capsuleBase,
    float capsuleHeightCm,
    float capsuleRadiusCm,
    float& outHitDistCm) noexcept
{
    // Normalize rayDir defensively
    const float dirLenSq = rayDir.x * rayDir.x + rayDir.y * rayDir.y + rayDir.z * rayDir.z;
    if (dirLenSq < 1e-8f) {
        return false;
    }
    const float invDirLen = 1.0f / std::sqrt(dirLenSq);
    const net::Vec3f d{rayDir.x * invDirLen, rayDir.y * invDirLen, rayDir.z * invDirLen};

    // Capsule core vertical segment: A = base + (0,0,r), B = base + (0,0,max(r, h-r))
    const float r = std::max(1.0f, capsuleRadiusCm);
    const float zLow  = capsuleBase.z + r;
    const float zHigh = std::max(zLow, capsuleBase.z + capsuleHeightCm - r);

    const net::Vec3f segA{capsuleBase.x, capsuleBase.y, zLow};
    const net::Vec3f segB{capsuleBase.x, capsuleBase.y, zHigh};
    const net::Vec3f v{0.0f, 0.0f, segB.z - segA.z}; // segment vector along +Z

    // Closest points between ray P(t) = rayOrigin + t*d (t >= 0) and segment Q(s) = segA + s*v (0 <= s <= 1)
    const net::Vec3f w{rayOrigin.x - segA.x, rayOrigin.y - segA.y, rayOrigin.z - segA.z};
    const float a = 1.0f; // dot(d, d) == 1
    const float b = d.z * v.z;
    const float c = v.z * v.z;
    const float e = w.x * d.x + w.y * d.y + w.z * d.z; // dot(d, w)
    const float f = w.z * v.z;                          // dot(v, w)

    const float denom = a * c - b * b;
    float sN = 0.0f;
    float sD = denom;
    float tN = 0.0f;
    float tD = denom;

    if (denom < 1e-6f) {
        // Ray is nearly parallel to vertical capsule axis
        tN = 0.0f;
        tD = 1.0f;
        sN = f;
        sD = c;
    } else {
        tN = b * f - c * e;
        sN = a * f - b * e;
        if (tN < 0.0f) {
            tN = 0.0f;
            sN = f;
            sD = c;
        }
    }

    if (sN < 0.0f) {
        sN = 0.0f;
        tN = -e;
        tD = a;
        if (tN < 0.0f) tN = 0.0f;
    } else if (sN > sD) {
        sN = sD;
        tN = -e + b;
        tD = a;
        if (tN < 0.0f) tN = 0.0f;
    }

    const float sc = (std::abs(sN) < 1e-6f || sD < 1e-6f) ? 0.0f : (sN / sD);
    const float tc = (std::abs(tN) < 1e-6f || tD < 1e-6f) ? 0.0f : (tN / tD);

    const net::Vec3f closestOnRay{
        rayOrigin.x + d.x * tc,
        rayOrigin.y + d.y * tc,
        rayOrigin.z + d.z * tc
    };
    const net::Vec3f closestOnSeg{
        segA.x,
        segA.y,
        segA.z + v.z * sc
    };

    const float dx = closestOnRay.x - closestOnSeg.x;
    const float dy = closestOnRay.y - closestOnSeg.y;
    const float dz = closestOnRay.z - closestOnSeg.z;
    const float distSq = dx * dx + dy * dy + dz * dz;

    if (distSq <= r * r) {
        outHitDistCm = tc;
        return true;
    }
    return false;
}

} // namespace chernobyl::server

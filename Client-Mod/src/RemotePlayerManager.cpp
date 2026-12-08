#include "RemotePlayerManager.hpp"

#ifdef USE_LIVE_DUMPER7_SDK
#include <Unreal/UObjectGlobals.hpp>
#include <Unreal/UObject.hpp>
#include <Unreal/UFunction.hpp>
#else
#include "MockUE5SDK.hpp"
#endif

#include <algorithm>

namespace chernobyl::client {

namespace {

struct UeVector {
    double x;
    double y;
    double z;
};

struct UeRotator {
    double pitch;
    double yaw;
    double roll;
};

} // namespace

void RemotePlayerManager::onPlayerStateReceived(
    uint64_t serverTimestampMs,
    const net::S2C_PlayerStatePacket& state) noexcept
{
    if (state.playerId == net::kInvalidPlayerId || state.playerId == localPlayerId_ ||
        state.playerId >= net::kMaxLobbyPlayers)
    {
        return;
    }
    RemotePlayerProxy& proxy = proxies_[state.playerId];
    if (!proxy.active) {
        proxy.active   = true;
        proxy.playerId = state.playerId;
        proxy.interpolator.reset();
        spawnProxyActor(proxy);
    }

    // Track the entity's replication cadence (near ~60Hz, mid ~20Hz, far ~5Hz)
    // and widen its interpolation window to cover at least two intervals.
    if (proxy.lastSnapshotMs != 0 && serverTimestampMs > proxy.lastSnapshotMs) {
        const float deltaMs = static_cast<float>(serverTimestampMs - proxy.lastSnapshotMs);
        if (deltaMs > 0.0f && deltaMs <= 1000.0f) {
            proxy.observedIntervalMs = (proxy.observedIntervalMs <= 0.0f)
                ? deltaMs
                : (0.75f * proxy.observedIntervalMs + 0.25f * deltaMs);
            applyInterpolationDelay(proxy);
        }
    }
    proxy.lastSnapshotMs = serverTimestampMs;

    proxy.interpolator.pushSnapshot(serverTimestampMs, state);
}

void RemotePlayerManager::applyInterpolationDelay(RemotePlayerProxy& proxy) noexcept {
    const float desiredMs = static_cast<float>(
        std::max(baseInterpolationDelayMs_, static_cast<uint32_t>(proxy.observedIntervalMs * 2.0f + 0.5f)));
    const float currentMs = static_cast<float>(proxy.interpolator.interpolationDelayMs());
    // Slew toward the target so a cadence change never snaps the sampled pose.
    const float step = std::clamp(desiredMs - currentMs, -4.0f, 4.0f);
    proxy.interpolator.setInterpolationDelayMs(
        static_cast<uint32_t>(currentMs + step + 0.5f));
}

void RemotePlayerManager::tickInterpolation(uint64_t renderTimeMs) noexcept {
    InterpolatedPose pose{};
    for (auto& proxy : proxies_) {
        if (!proxy.active || proxy.actor == nullptr) {
            continue;
        }

        if (!proxy.interpolator.sampleInterpolated(renderTimeMs, pose)) {
            continue;
        }

        proxy.targetYawDeg   = pose.yawDeg;
        proxy.targetPitchDeg = pose.pitchDeg;
        proxy.stanceFlags    = pose.stanceFlags;

        if (proxy.equippedWeaponId != pose.equippedWeaponId) {
            proxy.equippedWeaponId = pose.equippedWeaponId;
            applyEquippedWeaponMesh(proxy, pose.equippedWeaponId);
        }

        applyTransformAndStance(proxy, pose.position);
    }
}

void RemotePlayerManager::spawnProxyActor(RemotePlayerProxy& proxy) noexcept {
    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Spawn BP_Stalker2Character_C via UWorld::SpawnActor and strip AIController
    // Using UE4SS reflection lookup as placeholder until Dumper-7 CppSDK is generated.
    (void)proxy;
}

void RemotePlayerManager::applyTransformAndStance(RemotePlayerProxy& proxy, const net::Vec3f& pos) noexcept {
    if (proxy.actor == nullptr) {
        return;
    }

    if (auto** rootPtr = proxy.actor->GetValuePtrByPropertyName<RC::Unreal::UObject*>(STR("RootComponent"))) {
        if (*rootPtr != nullptr) {
            if (auto* loc = (*rootPtr)->GetValuePtrByPropertyName<UeVector>(STR("RelativeLocation"))) {
                loc->x = static_cast<double>(pos.x);
                loc->y = static_cast<double>(pos.y);
                loc->z = static_cast<double>(pos.z);
            }
            if (auto* rot = (*rootPtr)->GetValuePtrByPropertyName<UeRotator>(STR("RelativeRotation"))) {
                rot->yaw = static_cast<double>(proxy.targetYawDeg);
            }
        }
    }

    if (auto** movePtr = proxy.actor->GetValuePtrByPropertyName<RC::Unreal::UObject*>(STR("CharMoveComp"))) {
        if (*movePtr != nullptr) {
            if (auto* crouched = (*movePtr)->GetValuePtrByPropertyName<bool>(STR("bIsCrouched"))) {
                *crouched = ((proxy.stanceFlags & (net::FLAG_CROUCHING | net::FLAG_SLIDING)) != 0);
            }
        }
    }
}

void RemotePlayerManager::applyEquippedWeaponMesh(RemotePlayerProxy& proxy, uint16_t weaponId) noexcept {
    if (proxy.actor == nullptr) {
        return;
    }
    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Call weapon equip UFunction or swap SkeletalMeshComponent asset by weaponId
    (void)weaponId;
}

} // namespace chernobyl::client

#include "RemotePlayerManager.hpp"

#ifdef USE_LIVE_DUMPER7_SDK
#include <Unreal/UObjectGlobals.hpp>
#include <Unreal/UObject.hpp>
#include <Unreal/UFunction.hpp>
#else
#include "MockUE5SDK.hpp"
#endif

#include <algorithm>

namespace chornobyl::client {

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

    proxy.interpolator.pushSnapshot(serverTimestampMs, state);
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

} // namespace chornobyl::client

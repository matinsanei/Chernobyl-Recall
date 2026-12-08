#include "LobbyLoadoutManager.hpp"

#include <cstdio>
#include <cstring>

namespace chernobyl::client {

void LobbyLoadoutManager::initializeLobbyStaging() noexcept {
#ifndef USE_LIVE_DUMPER7_SDK
    anomalyNiagara_.SetAsset(&anomalySys_);
    smokeNiagara_.SetAsset(&smokeSys_);
    snowNiagara_.SetAsset(&snowSys_);
    snowNiagara_.Activate(true);
#endif
    switchCameraView(LobbyCameraView::MainCharacterView);
}

bool LobbyLoadoutManager::upsertSquadMember(
    uint16_t playerId,
    const char* callsign,
    bool ready) noexcept
{
    if (playerId == net::kInvalidPlayerId) {
        return false;
    }

    int freeIdx = -1;
    for (std::size_t i = 0; i < kMaxSquadSize; ++i) {
        if (squad_[i].active && squad_[i].playerId == playerId) {
            squad_[i].ready = ready;
            if (callsign != nullptr) {
                std::snprintf(squad_[i].callsign.data(), squad_[i].callsign.size(), "%s", callsign);
            }
            return true;
        }
        if (!squad_[i].active && freeIdx == -1) {
            freeIdx = static_cast<int>(i);
        }
    }

    if (freeIdx < 0) {
        return false; // Squad full (max 4)
    }

    SquadMemberSlot& slot = squad_[static_cast<std::size_t>(freeIdx)];
    slot.active   = true;
    slot.ready    = ready;
    slot.playerId = playerId;
    if (callsign != nullptr) {
        std::snprintf(slot.callsign.data(), slot.callsign.size(), "%s", callsign);
    }
    return true;
}

void LobbyLoadoutManager::removeSquadMember(uint16_t playerId) noexcept {
    for (auto& slot : squad_) {
        if (slot.active && slot.playerId == playerId) {
            slot = SquadMemberSlot{};
            return;
        }
    }
}

void LobbyLoadoutManager::setLocalReady(bool ready) noexcept {
    localReady_ = ready;
}

bool LobbyLoadoutManager::selectPrimaryWeapon(uint16_t weaponDefId) noexcept {
    if (net::classifyItemDef(weaponDefId) != net::ItemCategory::PrimaryWeapon) {
        return false;
    }
    localLoadout_.primaryWeaponId = weaponDefId;
#ifndef USE_LIVE_DUMPER7_SDK
    (void)weaponMesh_.AttachToSocket(STR("Socket_PrimaryWeapon"), weaponDefId);
    previewCapture_.CaptureScene();
#endif
    triggerBarrelSmoke();
    return true;
}

bool LobbyLoadoutManager::selectSecondaryWeapon(uint16_t weaponDefId) noexcept {
    if (net::classifyItemDef(weaponDefId) != net::ItemCategory::SecondaryWeapon) {
        return false;
    }
    localLoadout_.secondaryWeaponId = weaponDefId;
    return true;
}

bool LobbyLoadoutManager::equipAttachment(
    uint16_t opticId,
    uint16_t suppressorId,
    uint16_t extMagId) noexcept
{
    if (localLoadout_.primaryWeaponId == 0) {
        return false;
    }
    attachments_.opticId       = opticId;
    attachments_.suppressorId  = suppressorId;
    attachments_.extendedMagId = extMagId;
#ifndef USE_LIVE_DUMPER7_SDK
    if (suppressorId != 0) {
        (void)weaponMesh_.AttachToSocket(STR("Socket_Muzzle"), suppressorId);
    }
    previewCapture_.CaptureScene();
#endif
    return true;
}

void LobbyLoadoutManager::reconcileFromServer(const net::PlayerLoadout& serverLoadout) noexcept {
    localLoadout_ = serverLoadout;
#ifndef USE_LIVE_DUMPER7_SDK
    if (localLoadout_.primaryWeaponId != 0) {
        (void)weaponMesh_.AttachToSocket(STR("Socket_PrimaryWeapon"), localLoadout_.primaryWeaponId);
    }
#endif
}

void LobbyLoadoutManager::switchCameraView(LobbyCameraView view) noexcept {
    cameraView_ = view;
#ifndef USE_LIVE_DUMPER7_SDK
    switch (view) {
        case LobbyCameraView::MainCharacterView:
            lobbyCamera_.SetActorLocationAndRotation({180.0, -40.0, 145.0}, {-5.0, 165.0, 0.0});
            break;
        case LobbyCameraView::WeaponBenchZoom:
            lobbyCamera_.SetActorLocationAndRotation({75.0, 20.0, 110.0}, {-12.0, 90.0, 0.0});
            break;
        case LobbyCameraView::SquadOverview:
            lobbyCamera_.SetActorLocationAndRotation({420.0, -180.0, 220.0}, {-15.0, 140.0, 0.0});
            break;
    }
#endif
}

void LobbyLoadoutManager::triggerAnomalySparks() noexcept {
#ifndef USE_LIVE_DUMPER7_SDK
    anomalyNiagara_.Activate(true);
#endif
}

void LobbyLoadoutManager::triggerBarrelSmoke() noexcept {
#ifndef USE_LIVE_DUMPER7_SDK
    smokeNiagara_.Activate(true);
#endif
}

void LobbyLoadoutManager::setAmbientSnowActive(bool active) noexcept {
#ifndef USE_LIVE_DUMPER7_SDK
    if (active) {
        snowNiagara_.Activate(false);
    } else {
        snowNiagara_.Deactivate();
    }
#else
    (void)active;
#endif
}

std::size_t LobbyLoadoutManager::activeSquadCount() const noexcept {
    std::size_t count = 0;
    for (const auto& s : squad_) {
        if (s.active) ++count;
    }
    return count;
}

} // namespace chernobyl::client

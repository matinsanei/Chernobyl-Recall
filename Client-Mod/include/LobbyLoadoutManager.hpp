#pragma once

// /Client-Mod/include/LobbyLoadoutManager.hpp
// In-Engine 3D Pre-Match Lobby, 4-Player Squad Staging, Weapon Attachment Assembly,
// and UE 5.5.4 Niagara / Camera controller (via MockUE5SDK or live Dumper-7).

#include "GameTypes.hpp"
#include "NetworkPackets.hpp"

#ifdef USE_LIVE_DUMPER7_SDK
#include <Unreal/UObject.hpp>
#else
#include "MockUE5SDK.hpp"
#endif

#include <array>
#include <cstdint>

namespace chernobyl::client {

inline constexpr std::size_t kMaxSquadSize = 4;

enum class LobbyCameraView : uint8_t {
    MainCharacterView = 0,
    WeaponBenchZoom   = 1,
    SquadOverview     = 2,
};

struct WeaponAttachments {
    uint16_t opticId       = 0;
    uint16_t suppressorId  = 0;
    uint16_t extendedMagId = 0;
};

struct SquadMemberSlot {
    bool                 active   = false;
    bool                 ready    = false;
    uint16_t             playerId = net::kInvalidPlayerId;
    std::array<char, 24> callsign{};
    net::PlayerLoadout   loadout{};
};

class LobbyLoadoutManager {
public:
    LobbyLoadoutManager() noexcept = default;

    void initializeLobbyStaging() noexcept;

    /// Squad management (up to 4 players in campfire/bunker staging).
    [[nodiscard]] bool upsertSquadMember(uint16_t playerId, const char* callsign, bool ready) noexcept;
    void removeSquadMember(uint16_t playerId) noexcept;
    void setLocalReady(bool ready) noexcept;

    /// Weapon & attachment selection with item category validation.
    [[nodiscard]] bool selectPrimaryWeapon(uint16_t weaponDefId) noexcept;
    [[nodiscard]] bool selectSecondaryWeapon(uint16_t weaponDefId) noexcept;
    [[nodiscard]] bool equipAttachment(uint16_t opticId, uint16_t suppressorId, uint16_t extMagId) noexcept;

    /// Server-authoritative reconciliation: rejects invalid local edits if server overrides.
    void reconcileFromServer(const net::PlayerLoadout& serverLoadout) noexcept;

    /// 3D Lobby Camera & Niagara VFX controls.
    void switchCameraView(LobbyCameraView view) noexcept;
    void triggerAnomalySparks() noexcept;
    void triggerBarrelSmoke() noexcept;
    void setAmbientSnowActive(bool active) noexcept;

    [[nodiscard]] bool isLocalReady() const noexcept { return localReady_; }
    [[nodiscard]] LobbyCameraView currentCameraView() const noexcept { return cameraView_; }
    [[nodiscard]] const net::PlayerLoadout& localLoadout() const noexcept { return localLoadout_; }
    [[nodiscard]] const WeaponAttachments& attachments() const noexcept { return attachments_; }
    [[nodiscard]] std::size_t activeSquadCount() const noexcept;
    [[nodiscard]] const SquadMemberSlot* squadMember(std::size_t index) const noexcept {
        return (index < kMaxSquadSize) ? &squad_[index] : nullptr;
    }

#ifndef USE_LIVE_DUMPER7_SDK
    [[nodiscard]] const RC::Unreal::UNiagaraComponent& anomalyNiagara() const noexcept { return anomalyNiagara_; }
    [[nodiscard]] const RC::Unreal::UNiagaraComponent& smokeNiagara() const noexcept { return smokeNiagara_; }
    [[nodiscard]] const RC::Unreal::UNiagaraComponent& snowNiagara() const noexcept { return snowNiagara_; }
    [[nodiscard]] const RC::Unreal::USkeletalMeshComponent& weaponMesh() const noexcept { return weaponMesh_; }
    [[nodiscard]] const RC::Unreal::ACameraActor& lobbyCamera() const noexcept { return lobbyCamera_; }
#endif

private:
    std::array<SquadMemberSlot, kMaxSquadSize> squad_{};
    net::PlayerLoadout  localLoadout_{};
    WeaponAttachments   attachments_{};
    bool                localReady_ = false;
    LobbyCameraView     cameraView_ = LobbyCameraView::MainCharacterView;

#ifndef USE_LIVE_DUMPER7_SDK
    RC::Unreal::UNiagaraSystem         anomalySys_{STR("/Game/ChernobylRecall/VFX/NS_AnomalySparks")};
    RC::Unreal::UNiagaraSystem         smokeSys_{STR("/Game/ChernobylRecall/VFX/NS_BarrelSmoke")};
    RC::Unreal::UNiagaraSystem         snowSys_{STR("/Game/ChernobylRecall/VFX/NS_LobbySnow")};
    RC::Unreal::UNiagaraComponent      anomalyNiagara_{};
    RC::Unreal::UNiagaraComponent      smokeNiagara_{};
    RC::Unreal::UNiagaraComponent      snowNiagara_{};
    RC::Unreal::USkeletalMeshComponent weaponMesh_{};
    RC::Unreal::ACameraActor           lobbyCamera_{};
    RC::Unreal::USceneCaptureComponent2D previewCapture_{};
#endif
};

} // namespace chernobyl::client

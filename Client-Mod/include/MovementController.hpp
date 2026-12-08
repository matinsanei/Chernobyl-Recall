#pragma once

#include "GameTypes.hpp"
#include "NetworkPackets.hpp"

#include <cstdint>

namespace RC::Unreal {
class UObject;
}

namespace chernobyl::client {

struct LocalMovementSample {
    net::Vec3f position{};
    net::Vec3f velocity{};
    float      yawDeg         = 0.0f;
    float      pitchDeg       = 0.0f;
    uint16_t   stanceFlags    = net::FLAG_NONE;
    uint8_t    currentStamina = 100;
    uint8_t    slidePhase     = 0;
};

/// Hooks BP_Stalker2Character_C -> CharMoveComp (UCharacterMovementComponent)
/// to read transforms and execute client-side Tactical Slide & Stamina-Gated Slide Cancel.
class MovementController {
public:
    /// Polls local player state and steps tactical slide / slide-cancel logic on Game Thread.
    /// Zero heap allocations.
    void tick(float dtSec, bool sprintPressed, bool crouchPressed, bool jumpPressed) noexcept;

    [[nodiscard]] const LocalMovementSample& latestSample() const noexcept { return sample_; }

    /// Applies authoritative stamina correction from server state.
    void syncAuthoritativeStamina(uint8_t serverStamina) noexcept;

private:
    [[nodiscard]] RC::Unreal::UObject* resolveLocalPlayer() noexcept;
    void applyTacticalSlideImpulse(RC::Unreal::UObject* moveComp, float forwardYawDeg) noexcept;
    void applySlideCancelReset(RC::Unreal::UObject* character, RC::Unreal::UObject* moveComp) noexcept;
    void applyCameraRollTilt(RC::Unreal::UObject* character, float rollDegrees) noexcept;

    LocalMovementSample sample_{};
    bool                isSliding_      = false;
    float               slideTimerSec_  = 0.0f;
    float               staminaFloat_   = 100.0f;
    bool                prevCrouch_     = false;
    bool                prevJump_       = false;
};

} // namespace chernobyl::client

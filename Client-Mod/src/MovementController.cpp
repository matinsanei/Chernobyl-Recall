#include "MovementController.hpp"

#ifdef USE_LIVE_DUMPER7_SDK
#include <Unreal/UObjectGlobals.hpp>
#include <Unreal/UObject.hpp>
#include <Unreal/UFunction.hpp>
#else
#include "MockUE5SDK.hpp"
#endif

#include <algorithm>
#include <cmath>

namespace chernobyl::client {

namespace {

constexpr float kSlideDurationSec      = 0.65f;
constexpr float kSlideImpulseSpeedCm   = 980.0f;
constexpr float kBaseSprintSpeedCm     = 660.0f;
constexpr float kStandingHalfHeightCm  = 88.0f;
constexpr float kCameraSlideRollDeg    = -8.5f;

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

RC::Unreal::UObject* MovementController::resolveLocalPlayer() noexcept {
    // Verified S.T.A.L.K.E.R. 2 player Blueprint class name
    return RC::Unreal::UObjectGlobals::FindFirstOf(STR("BP_Stalker2Character_C"));
}

void MovementController::tick(
    float dtSec,
    bool sprintPressed,
    bool crouchPressed,
    bool jumpPressed) noexcept
{
    RC::Unreal::UObject* character = resolveLocalPlayer();
    if (character == nullptr) {
        return;
    }

    // Verified S.T.A.L.K.E.R. 2 movement component property: CharMoveComp
    auto** moveCompPtr = character->GetValuePtrByPropertyName<RC::Unreal::UObject*>(STR("CharMoveComp"));
    if (moveCompPtr == nullptr || *moveCompPtr == nullptr) {
        return;
    }
    RC::Unreal::UObject* moveComp = *moveCompPtr;

    // Read Velocity & bIsCrouched from UCharacterMovementComponent
    if (const auto* vel = moveComp->GetValuePtrByPropertyName<UeVector>(STR("Velocity"))) {
        sample_.velocity = {
            static_cast<float>(vel->x),
            static_cast<float>(vel->y),
            static_cast<float>(vel->z),
        };
    }

    const bool* isCrouchedPtr = moveComp->GetValuePtrByPropertyName<bool>(STR("bIsCrouched"));
    const bool isCrouched = (isCrouchedPtr != nullptr) && *isCrouchedPtr;

    // Read RootComponent -> RelativeLocation / RelativeRotation via UE4SS reflection
    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Confirm RootComponent / K2_GetActorLocation offset in CppSDK
    if (auto** rootCompPtr = character->GetValuePtrByPropertyName<RC::Unreal::UObject*>(STR("RootComponent"))) {
        if (*rootCompPtr != nullptr) {
            if (const auto* loc = (*rootCompPtr)->GetValuePtrByPropertyName<UeVector>(STR("RelativeLocation"))) {
                sample_.position = {
                    static_cast<float>(loc->x),
                    static_cast<float>(loc->y),
                    static_cast<float>(loc->z),
                };
            }
            if (const auto* rot = (*rootCompPtr)->GetValuePtrByPropertyName<UeRotator>(STR("RelativeRotation"))) {
                sample_.yawDeg   = static_cast<float>(rot->yaw);
                sample_.pitchDeg = static_cast<float>(rot->pitch);
            }
        }
    }

    // Stamina-gated Tactical Slide & Slide Cancel state machine
    uint16_t flags = net::FLAG_GROUNDED;
    if (isCrouched) {
        flags |= net::FLAG_CROUCHING;
    }
    if (sprintPressed) {
        flags |= net::FLAG_SPRINTING;
    }

    const bool crouchEdge = crouchPressed && !prevCrouch_;
    const bool jumpEdge   = jumpPressed && !prevJump_;
    prevCrouch_ = crouchPressed;
    prevJump_   = jumpPressed;

    // Trigger Tactical Slide: Sprinting + Crouch edge + sufficient stamina
    if (!isSliding_ && sprintPressed && crouchEdge &&
        staminaFloat_ >= static_cast<float>(net::kSlideStaminaCost))
    {
        isSliding_     = true;
        slideTimerSec_ = 0.0f;
        staminaFloat_ -= static_cast<float>(net::kSlideStaminaCost);
        applyTacticalSlideImpulse(moveComp, sample_.yawDeg);
        applyCameraRollTilt(character, kCameraSlideRollDeg);
    }

    if (isSliding_) {
        slideTimerSec_ += dtSec;
        flags |= net::FLAG_SLIDING;

        // Instant Slide Cancel: Jump or second Crouch mid-slide, gated by stamina
        if ((jumpEdge || crouchEdge) && slideTimerSec_ > 0.08f &&
            staminaFloat_ >= static_cast<float>(net::kSlideCancelStaminaCost))
        {
            staminaFloat_ -= static_cast<float>(net::kSlideCancelStaminaCost);
            isSliding_     = false;
            slideTimerSec_ = 0.0f;
            flags |= net::FLAG_SLIDE_CANCEL;
            applySlideCancelReset(character, moveComp);
            applyCameraRollTilt(character, 0.0f);
        } else if (slideTimerSec_ >= kSlideDurationSec) {
            isSliding_     = false;
            slideTimerSec_ = 0.0f;
            applyCameraRollTilt(character, 0.0f);
        }
    } else if (!sprintPressed) {
        staminaFloat_ = std::min(100.0f, staminaFloat_ + 14.0f * dtSec);
    } else {
        staminaFloat_ = std::max(0.0f, staminaFloat_ - 8.0f * dtSec);
    }

    sample_.stanceFlags    = flags;
    sample_.currentStamina = static_cast<uint8_t>(staminaFloat_);
    sample_.slidePhase     = isSliding_
        ? static_cast<uint8_t>(std::min(255.0f, (slideTimerSec_ / kSlideDurationSec) * 255.0f))
        : 0;
}

void MovementController::syncAuthoritativeStamina(uint8_t serverStamina) noexcept {
    // Reconcile if client drifts significantly from server-validated stamina
    if (std::abs(static_cast<int>(staminaFloat_) - static_cast<int>(serverStamina)) > 15) {
        staminaFloat_ = static_cast<float>(serverStamina);
    }
}

void MovementController::applyTacticalSlideImpulse(RC::Unreal::UObject* moveComp, float forwardYawDeg) noexcept {
    const float rad = forwardYawDeg * 0.0174532925f;
    if (auto* vel = moveComp->GetValuePtrByPropertyName<UeVector>(STR("Velocity"))) {
        vel->x = std::cos(rad) * kSlideImpulseSpeedCm;
        vel->y = std::sin(rad) * kSlideImpulseSpeedCm;
    }
}

void MovementController::applySlideCancelReset(
    RC::Unreal::UObject* character,
    RC::Unreal::UObject* moveComp) noexcept
{
    if (auto* isCrouched = moveComp->GetValuePtrByPropertyName<bool>(STR("bIsCrouched"))) {
        *isCrouched = false;
    }
    if (auto* maxWalk = moveComp->GetValuePtrByPropertyName<float>(STR("MaxWalkSpeed"))) {
        *maxWalk = kBaseSprintSpeedCm;
    }
    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Confirm CapsuleComponent & UnCrouch UFunction on BP_Stalker2Character_C
    if (auto** capsulePtr = character->GetValuePtrByPropertyName<RC::Unreal::UObject*>(STR("CapsuleComponent"))) {
        if (*capsulePtr != nullptr) {
            if (auto* halfHeight = (*capsulePtr)->GetValuePtrByPropertyName<float>(STR("CapsuleHalfHeight"))) {
                *halfHeight = kStandingHalfHeightCm;
            }
        }
    }
}

void MovementController::applyCameraRollTilt(RC::Unreal::UObject* character, float rollDegrees) noexcept {
    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Confirm FirstPersonCameraComponent / PlayerCameraManager property name
    if (auto** camPtr = character->GetValuePtrByPropertyName<RC::Unreal::UObject*>(STR("FirstPersonCameraComponent"))) {
        if (*camPtr != nullptr) {
            if (auto* rot = (*camPtr)->GetValuePtrByPropertyName<UeRotator>(STR("RelativeRotation"))) {
                rot->roll = static_cast<double>(rollDegrees);
            }
        }
    }
}

} // namespace chernobyl::client

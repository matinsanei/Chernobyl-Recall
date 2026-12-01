#pragma once

// /Client-Mod/include/MockUE5SDK.hpp
// Non-destructive UE 5.5.4 / UE4SS / Dumper-7 Mock SDK Shim.
// Allows /Client-Mod to compile and pass unit tests standalone on Linux & Windows
// when USE_LIVE_DUMPER7_SDK is not defined.

#ifndef USE_LIVE_DUMPER7_SDK

#include <cstdint>
#include <cwchar>
#include <string_view>

#ifndef STR
#define STR(x) L##x
#endif

namespace RC {
enum class LoopAction {
    Continue = 0,
    Break    = 1,
};

class CppUserModBase {
public:
    virtual ~CppUserModBase() = default;
    virtual void on_unreal_init() {}
    virtual void on_update() {}

    const wchar_t* ModName        = nullptr;
    const wchar_t* ModVersion     = nullptr;
    const wchar_t* ModDescription = nullptr;
    const wchar_t* ModAuthors     = nullptr;
};
} // namespace RC

namespace RC::Unreal {

struct FVector {
    double x = 0.0;
    double y = 0.0;
    double z = 0.0;
};

struct FRotator {
    double pitch = 0.0;
    double yaw   = 0.0;
    double roll  = 0.0;
};

struct FName {
    std::wstring_view name{};
    [[nodiscard]] std::wstring_view ToString() const noexcept { return name; }
};

class UClass {
public:
    FName className{};
    [[nodiscard]] const FName& GetNamePrivate() const noexcept { return className; }
};

class UFunction {};

class UObject {
public:
    virtual ~UObject() = default;

    // Mock storage for BP_Stalker2Character_C / CharMoveComp / RootComponent properties
    UObject* mockCharMoveComp = nullptr;
    UObject* mockRootComp     = nullptr;
    FVector  mockVec{};
    FRotator mockRot{};
    bool     mockIsCrouched   = false;
    float    mockFloat        = 0.0f;

    template <typename T>
#if defined(_MSC_VER)
    // MSVC emits a false-positive C4702 for this if-constexpr reflection mock.
#pragma warning(push)
#pragma warning(disable : 4702)
#endif
    [[nodiscard]] T* GetValuePtrByPropertyName(const wchar_t* propName) noexcept {
        if (propName == nullptr) return nullptr;
        if constexpr (std::is_same_v<T, UObject*>) {
            if (std::wcscmp(propName, L"CharMoveComp") == 0) return &mockCharMoveComp;
            if (std::wcscmp(propName, L"RootComponent") == 0) return &mockRootComp;
        } else if constexpr (std::is_same_v<T, bool>) {
            if (std::wcscmp(propName, L"bIsCrouched") == 0) return &mockIsCrouched;
        } else if constexpr (std::is_same_v<T, float>) {
            return &mockFloat;
        } else if constexpr (sizeof(T) == sizeof(FVector) && alignof(T) == alignof(FVector)) {
            if (std::wcscmp(propName, L"Velocity") == 0 || std::wcscmp(propName, L"RelativeLocation") == 0) {
                return reinterpret_cast<T*>(&mockVec);
            }
            if (std::wcscmp(propName, L"RelativeRotation") == 0) {
                return reinterpret_cast<T*>(&mockRot);
            }
        }
        return nullptr;
    }
#if defined(_MSC_VER)
#pragma warning(pop)
#endif

    void ProcessEvent(UFunction* /*fn*/, void* /*parms*/) noexcept {}

    [[nodiscard]] UClass* GetClassPrivate() const noexcept { return nullptr; }
};

namespace UObjectGlobals {
inline UObject* FindFirstOf(const wchar_t* className) noexcept {
    if (className != nullptr && std::wcscmp(className, L"BP_Stalker2Character_C") == 0) {
        static UObject s_mockRoot{};
        static UObject s_mockMove{};
        static UObject s_mockChar{};
        s_mockChar.mockCharMoveComp = &s_mockMove;
        s_mockChar.mockRootComp     = &s_mockRoot;
        return &s_mockChar;
    }
    return nullptr;
}

template <typename Fn>
inline void ForEachUObject(Fn&& /*callback*/) noexcept {}
} // namespace UObjectGlobals

// ---------------------------------------------------------------------------
// 3D Pre-Match Lobby Mock Abstractions (Niagara, SkeletalMesh Sockets, Camera)
// ---------------------------------------------------------------------------
class UNiagaraSystem {
public:
    const wchar_t* systemPath = nullptr;
};

class UNiagaraComponent {
public:
    void SetAsset(UNiagaraSystem* sys) noexcept { asset_ = sys; }
    void Activate(bool reset = false) noexcept { (void)reset; active_ = true; ++activateCount_; }
    void Deactivate() noexcept { active_ = false; }

    [[nodiscard]] bool isActive() const noexcept { return active_; }
    [[nodiscard]] int activationCount() const noexcept { return activateCount_; }
    [[nodiscard]] UNiagaraSystem* asset() const noexcept { return asset_; }

private:
    UNiagaraSystem* asset_         = nullptr;
    bool            active_        = false;
    int             activateCount_ = 0;
};

class USkeletalMeshComponent {
public:
    bool AttachToSocket(const wchar_t* socketName, uint16_t itemId) noexcept {
        if (socketName == nullptr || itemId == 0) return false;
        attachedSocket_ = socketName;
        attachedItemId_ = itemId;
        return true;
    }

    [[nodiscard]] const wchar_t* attachedSocket() const noexcept { return attachedSocket_; }
    [[nodiscard]] uint16_t attachedItemId() const noexcept { return attachedItemId_; }

private:
    const wchar_t* attachedSocket_ = nullptr;
    uint16_t       attachedItemId_ = 0;
};

class USceneCaptureComponent2D {
public:
    void CaptureScene() noexcept { ++captureCount_; }
    [[nodiscard]] int captureCount() const noexcept { return captureCount_; }

private:
    int captureCount_ = 0;
};

class ACameraActor {
public:
    void SetActorLocationAndRotation(const FVector& loc, const FRotator& rot) noexcept {
        location_ = loc;
        rotation_ = rot;
    }

    [[nodiscard]] const FVector& location() const noexcept { return location_; }
    [[nodiscard]] const FRotator& rotation() const noexcept { return rotation_; }

private:
    FVector  location_{};
    FRotator rotation_{};
};

} // namespace RC::Unreal

#endif // USE_LIVE_DUMPER7_SDK

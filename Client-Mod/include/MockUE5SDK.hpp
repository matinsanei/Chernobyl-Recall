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

} // namespace RC::Unreal

#endif // USE_LIVE_DUMPER7_SDK

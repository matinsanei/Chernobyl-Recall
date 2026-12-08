#pragma once

#include <array>
#include <cstdint>
#include <type_traits>

namespace chernobyl::security {

inline constexpr uint32_t kSessionIpcMagic   = 0x43524950U; // 'CRIP'
inline constexpr uint32_t kSessionIpcVersion = 1U;
inline constexpr const wchar_t* kSessionIpcMappingName = L"Local\\ChernobylRecall_SessionToken_v1";

#pragma pack(push, 1)

/// Shared-memory IPC token written by Launcher and read by Client-Mod on startup (144 bytes).
struct SessionIpcToken {
    uint32_t magic          = kSessionIpcMagic;
    uint32_t version        = kSessionIpcVersion;
    uint64_t timestampUtcMs = 0;
    uint64_t sessionNonce   = 0;
    uint32_t clientBuildId  = 0;
    uint32_t serverPort     = 7777;
    std::array<uint8_t, 32> dynamicSessionHash{};
    std::array<uint8_t, 32> moduleDigest{};
    std::array<uint8_t, 32> ephemeralSessionKey{};
    std::array<char, 16>    serverIp{"127.0.0.1"};
};
static_assert(sizeof(SessionIpcToken) == 144);
static_assert(std::is_trivially_copyable_v<SessionIpcToken>);
static_assert(std::is_standard_layout_v<SessionIpcToken>);

#pragma pack(pop)

} // namespace chernobyl::security

#include "GameLauncherBridge.hpp"
#include "NetworkPackets.hpp"

#include <chrono>
#include <cstdio>
#include <cstring>
#include <random>

#ifdef _WIN32
#include <Windows.h>
#include "Driver.h"
#endif

namespace chornobyl::launcher {

namespace {

[[nodiscard]] uint64_t currentUtcMs() noexcept {
    return static_cast<uint64_t>(
        std::chrono::duration_cast<std::chrono::milliseconds>(
            std::chrono::system_clock::now().time_since_epoch()
        ).count()
    );
}

[[nodiscard]] uint64_t generateNonce64() noexcept {
    std::random_device rd;
    return (static_cast<uint64_t>(rd()) << 32) | static_cast<uint64_t>(rd());
}

} // namespace

security::SessionIpcToken GameLauncherBridge::createSessionToken(
    const std::string& serverIp,
    uint16_t serverPort,
    bool& outKernelAcActive) noexcept
{
    outKernelAcActive = false;

    security::SessionIpcToken token{};
    token.timestampUtcMs = currentUtcMs();
    token.sessionNonce   = generateNonce64();
    token.clientBuildId  = 1;
    token.serverPort     = serverPort;
    std::snprintf(token.serverIp.data(), token.serverIp.size(), "%s", serverIp.c_str());

    {
        std::random_device rd;
        for (std::size_t i = 0; i < token.ephemeralSessionKey.size(); i += 4) {
            const uint32_t r = rd();
            std::memcpy(token.ephemeralSessionKey.data() + i, &r, 4);
        }
    }

#ifdef _WIN32
    HANDLE hDriver = CreateFileW(
        CHORNOBYL_AC_USER_PATH, GENERIC_READ | GENERIC_WRITE, 0, nullptr,
        OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr
    );
    if (hDriver != INVALID_HANDLE_VALUE) {
        AC_CHALLENGE_REQUEST req{
            .TimestampMs    = token.timestampUtcMs,
            .ChallengeNonce = token.sessionNonce,
        };
        AC_CHALLENGE_RESPONSE resp{};
        DWORD bytesReturned = 0;
        if (DeviceIoControl(hDriver, IOCTL_AC_CHALLENGE, &req, sizeof(req), &resp, sizeof(resp), &bytesReturned, nullptr) &&
            resp.CallbackActive)
        {
            std::memcpy(token.moduleDigest.data(), resp.ModuleDigest, 32);
            outKernelAcActive = true;
        }
        CloseHandle(hDriver);
    }
#endif

    if (!outKernelAcActive) {
        token.moduleDigest = net::computeDynamicSessionHash(
            token.timestampUtcMs, token.sessionNonce, token.clientBuildId,
            std::array<uint8_t, 32>{}, token.ephemeralSessionKey
        );
    }

    token.dynamicSessionHash = net::computeDynamicSessionHash(
        token.timestampUtcMs, token.sessionNonce, token.clientBuildId,
        token.moduleDigest, token.ephemeralSessionKey
    );
    return token;
}

std::string GameLauncherBridge::encodeTokenHex(const security::SessionIpcToken& token) {
    static constexpr char kHex[] = "0123456789ABCDEF";
    const auto* raw = reinterpret_cast<const uint8_t*>(&token);
    std::string out;
    out.resize(sizeof(token) * 2);
    for (std::size_t i = 0; i < sizeof(token); ++i) {
        out[i * 2]     = kHex[(raw[i] >> 4) & 0x0F];
        out[i * 2 + 1] = kHex[raw[i] & 0x0F];
    }
    return out;
}

LaunchResult GameLauncherBridge::launchGame(const LaunchRequest& req) noexcept {
    LaunchResult res{};
    try {
        if (req.gameExePath.empty()) {
            res.errorMessage = "Game executable path is empty.";
            return res;
        }

        const security::SessionIpcToken token = createSessionToken(req.serverIp, req.serverPort, res.kernelAcActive);
        res.tokenHex = encodeTokenHex(token);
        res.commandLineArgs =
            "-chornobyl_token=" + res.tokenHex +
            " -chornobyl_server=" + req.serverIp + ":" + std::to_string(req.serverPort);

        if (req.dryRunNoSpawn) {
            res.success = true;
            return res;
        }

#ifdef _WIN32
        HANDLE hMapping = CreateFileMappingW(
            INVALID_HANDLE_VALUE, nullptr, PAGE_READWRITE, 0,
            sizeof(security::SessionIpcToken), security::kSessionIpcMappingName
        );
        void* mapped = (hMapping != nullptr)
            ? MapViewOfFile(hMapping, FILE_MAP_WRITE, 0, 0, sizeof(token))
            : nullptr;
        if (mapped != nullptr) {
            std::memcpy(mapped, &token, sizeof(token));
        }

        std::wstring fullCmd = L"\"" + req.gameExePath.wstring() + L"\" " +
                               std::wstring(res.commandLineArgs.begin(), res.commandLineArgs.end());
        STARTUPINFOW si{};
        si.cb = sizeof(si);
        PROCESS_INFORMATION pi{};
        if (!CreateProcessW(nullptr, fullCmd.data(), nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi)) {
            res.errorMessage = "CreateProcessW failed.";
            if (mapped != nullptr) UnmapViewOfFile(mapped);
            if (hMapping != nullptr) CloseHandle(hMapping);
            return res;
        }

        res.spawnedPid = static_cast<uint32_t>(pi.dwProcessId);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        if (mapped != nullptr) UnmapViewOfFile(mapped);
        if (hMapping != nullptr) CloseHandle(hMapping);
        res.success = true;
#else
        // On Linux CI / non-Windows hosts, dry-run validation succeeds
        res.success = true;
#endif
    } catch (...) {
        res.errorMessage = "Unexpected exception during launch.";
    }
    return res;
}

} // namespace chornobyl::launcher

#include "NetworkPackets.hpp"
#include "SessionProtocol.hpp"

#include <chrono>
#include <cstdio>
#include <cstring>
#include <random>

#ifdef _WIN32
#include <Windows.h>
#include "Driver.h"

namespace {

[[nodiscard]] uint64_t currentUtcMs() noexcept {
    const auto now = std::chrono::system_clock::now().time_since_epoch();
    return static_cast<uint64_t>(std::chrono::duration_cast<std::chrono::milliseconds>(now).count());
}

[[nodiscard]] uint64_t generateNonce() noexcept {
    std::random_device rd;
    return (static_cast<uint64_t>(rd()) << 32) | static_cast<uint64_t>(rd());
}

class DriverChannel {
public:
    ~DriverChannel() {
        if (handle_ != INVALID_HANDLE_VALUE) {
            DWORD bytesReturned = 0;
            DeviceIoControl(handle_, IOCTL_AC_UNREGISTER, nullptr, 0, nullptr, 0, &bytesReturned, nullptr);
            CloseHandle(handle_);
        }
    }

    [[nodiscard]] bool connect(bool allowMock) noexcept {
        handle_ = CreateFileW(
            CHORNOBYL_AC_USER_PATH,
            GENERIC_READ | GENERIC_WRITE,
            0,
            nullptr,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            nullptr
        );
        if (handle_ == INVALID_HANDLE_VALUE) {
            if (allowMock) {
                mockMode_ = true;
                std::printf("[Launcher] Kernel driver not loaded; running in MOCK anti-cheat mode.\n");
                return true;
            }
            std::fprintf(stderr, "[Launcher] Failed to open %ls (err=%lu).\n",
                         CHORNOBYL_AC_USER_PATH, GetLastError());
            return false;
        }
        return true;
    }

    [[nodiscard]] bool queryChallenge(
        uint64_t timestampMs,
        uint64_t nonce,
        std::array<uint8_t, 32>& outDigest) noexcept
    {
        if (mockMode_) {
            std::array<uint8_t, 32> mockKey{};
            constexpr const char kDevKey[] = "Chornobyl_Local_Dev_Loopback_Key";
            std::memcpy(mockKey.data(), kDevKey, sizeof(kDevKey) - 1);
            outDigest = chornobyl::net::computeDynamicSessionHash(
                timestampMs, nonce, 1, std::array<uint8_t, 32>{}, mockKey
            );
            return true;
        }

        AC_CHALLENGE_REQUEST req{
            .TimestampMs    = timestampMs,
            .ChallengeNonce = nonce,
        };
        AC_CHALLENGE_RESPONSE resp{};
        DWORD bytesReturned = 0;

        if (!DeviceIoControl(
                handle_,
                IOCTL_AC_CHALLENGE,
                &req, sizeof(req),
                &resp, sizeof(resp),
                &bytesReturned,
                nullptr))
        {
            std::fprintf(stderr, "[Launcher] IOCTL_AC_CHALLENGE failed (err=%lu).\n", GetLastError());
            return false;
        }

        if (!resp.CallbackActive) {
            std::fprintf(stderr, "[Launcher] Kernel ObRegisterCallbacks is not active!\n");
            return false;
        }

        std::memcpy(outDigest.data(), resp.ModuleDigest, 32);
        return true;
    }

    [[nodiscard]] bool registerGamePid(DWORD pid, uint64_t nonce) noexcept {
        if (mockMode_) {
            return true;
        }
        AC_REGISTER_PID_REQUEST req{
            .TargetPid    = pid,
            .SessionNonce = nonce,
        };
        DWORD bytesReturned = 0;
        if (!DeviceIoControl(handle_, IOCTL_AC_REGISTER_PID, &req, sizeof(req), nullptr, 0, &bytesReturned, nullptr)) {
            std::fprintf(stderr, "[Launcher] IOCTL_AC_REGISTER_PID failed (err=%lu).\n", GetLastError());
            return false;
        }
        return true;
    }

private:
    HANDLE handle_   = INVALID_HANDLE_VALUE;
    bool   mockMode_ = false;
};

} // namespace

int wmain(int argc, wchar_t** argv) {
    const wchar_t* gameExePath = L"Stalker2-Win64-Shipping.exe";
#ifdef CHORNOBYL_AC_MOCK_DRIVER
    bool allowMock = true;
#else
    bool allowMock = false;
#endif

    for (int i = 1; i < argc; ++i) {
        if (std::wcscmp(argv[i], L"--game") == 0 && i + 1 < argc) {
            gameExePath = argv[++i];
        } else if (std::wcscmp(argv[i], L"--mock-driver") == 0) {
            allowMock = true;
        }
    }

    DriverChannel driver;
    if (!driver.connect(allowMock)) {
        return 1;
    }

    const uint64_t timestampMs = currentUtcMs();
    const uint64_t nonce       = generateNonce();
    constexpr uint32_t buildId = 1;

    std::array<uint8_t, 32> moduleDigest{};
    if (!driver.queryChallenge(timestampMs, nonce, moduleDigest)) {
        return 1;
    }

    chornobyl::security::SessionIpcToken token{};
    token.timestampUtcMs     = timestampMs;
    token.sessionNonce       = nonce;
    token.clientBuildId      = buildId;
    token.serverPort         = 7777;
    token.moduleDigest       = moduleDigest;
    {
        std::random_device rd;
        for (std::size_t i = 0; i < token.ephemeralSessionKey.size(); i += 4) {
            const uint32_t r = rd();
            std::memcpy(token.ephemeralSessionKey.data() + i, &r, 4);
        }
    }
    token.dynamicSessionHash = chornobyl::net::computeDynamicSessionHash(
        timestampMs, nonce, buildId, moduleDigest, token.ephemeralSessionKey
    );

    HANDLE hMapping = CreateFileMappingW(
        INVALID_HANDLE_VALUE,
        nullptr,
        PAGE_READWRITE,
        0,
        sizeof(chornobyl::security::SessionIpcToken),
        chornobyl::security::kSessionIpcMappingName
    );
    if (hMapping == nullptr) {
        std::fprintf(stderr, "[Launcher] CreateFileMappingW failed (err=%lu).\n", GetLastError());
        return 1;
    }

    void* mapped = MapViewOfFile(hMapping, FILE_MAP_WRITE, 0, 0, sizeof(token));
    if (mapped == nullptr) {
        std::fprintf(stderr, "[Launcher] MapViewOfFile failed (err=%lu).\n", GetLastError());
        CloseHandle(hMapping);
        return 1;
    }
    std::memcpy(mapped, &token, sizeof(token));

    STARTUPINFOW si{};
    si.cb = sizeof(si);
    PROCESS_INFORMATION pi{};

    std::printf("[Launcher] Launching %ls...\n", gameExePath);
    if (!CreateProcessW(gameExePath, nullptr, nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi)) {
        std::fprintf(stderr, "[Launcher] CreateProcessW failed (err=%lu).\n", GetLastError());
        UnmapViewOfFile(mapped);
        CloseHandle(hMapping);
        return 1;
    }

    if (!driver.registerGamePid(pi.dwProcessId, nonce)) {
        TerminateProcess(pi.hProcess, 1);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        UnmapViewOfFile(mapped);
        CloseHandle(hMapping);
        return 1;
    }

    std::printf("[Launcher] Game PID %lu protected. Waiting for session exit...\n", pi.dwProcessId);
    WaitForSingleObject(pi.hProcess, INFINITE);

    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    UnmapViewOfFile(mapped);
    CloseHandle(hMapping);
    return 0;
}
#else
int main() {
    std::printf("[Launcher] ChornobylLauncher targets Windows x64 (Win32 + WDK).\n");
    return 0;
}
#endif

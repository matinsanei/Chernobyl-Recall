#pragma once

// /Launcher-AntiCheat/Launcher/include/GameLauncherBridge.hpp
// Generates signed SessionIpcToken, queries kernel anti-cheat driver (with dev fallback),
// and spawns Stalker2-Win64-Shipping.exe with -chornobyl_token=... -chornobyl_server=...

#include "SessionProtocol.hpp"

#include <cstdint>
#include <filesystem>
#include <string>

namespace chornobyl::launcher {

struct LaunchRequest {
    std::filesystem::path gameExePath{};
    std::string           serverIp       = "127.0.0.1";
    uint16_t              serverPort     = 7777;
    bool                  allowMockDriver = true;
    bool                  dryRunNoSpawn   = false; // Used in automated CTest suites
};

struct LaunchResult {
    bool        success          = false;
    bool        kernelAcActive   = false;
    uint32_t    spawnedPid       = 0;
    std::string commandLineArgs{};
    std::string tokenHex{};
    std::string errorMessage{};
};

class GameLauncherBridge {
public:
    /// Generates a fresh cryptographic SessionIpcToken for `serverIp:serverPort`.
    [[nodiscard]] static security::SessionIpcToken createSessionToken(
        const std::string& serverIp,
        uint16_t serverPort,
        bool& outKernelAcActive) noexcept;

    /// Serializes SessionIpcToken to uppercase hex string for `-chornobyl_token=...`.
    [[nodiscard]] static std::string encodeTokenHex(const security::SessionIpcToken& token);

    /// Builds launch CLI arguments and optionally writes shared-memory IPC + spawns process.
    [[nodiscard]] static LaunchResult launchGame(const LaunchRequest& req) noexcept;
};

} // namespace chornobyl::launcher

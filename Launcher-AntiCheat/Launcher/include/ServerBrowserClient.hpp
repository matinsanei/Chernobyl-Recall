#pragma once

// /Launcher-AntiCheat/Launcher/include/ServerBrowserClient.hpp
// Live Master-Server UDP browser & RTT ping client with simulated offline fallback.

#include "MasterServerPackets.hpp"

#include <cstdint>
#include <string>
#include <vector>

namespace chernobyl::launcher {

struct ServerBrowserEntry {
    std::string          name{};
    std::string          ip{};
    uint16_t             port           = 7777;
    master::MapCropZone  zone           = master::MapCropZone::Pripyat;
    uint16_t             currentPlayers = 0;
    uint16_t             maxPlayers     = 100;
    uint32_t             tickRateHz     = 60;
    uint32_t             pingMs         = 0;
    uint64_t             matchTicket    = 0;
    bool                 isOfflineMock  = false;
};

class ServerBrowserClient {
public:
    /// Queries `masterIp:masterPort` for an active lobby matching `preferredZone`,
    /// measuring UDP RTT ping. Falls back to a simulated community server list if unreachable.
    [[nodiscard]] static std::vector<ServerBrowserEntry> queryServers(
        const std::string& masterIp,
        uint16_t masterPort,
        master::MapCropZone preferredZone = master::MapCropZone::Any,
        uint32_t timeoutMs = 600) noexcept;

    /// Returns a deterministic offline server list filtered by `preferredZone`.
    [[nodiscard]] static std::vector<ServerBrowserEntry> offlineFallbackServers(
        master::MapCropZone preferredZone = master::MapCropZone::Any);

    [[nodiscard]] static const char* zoneName(master::MapCropZone z) noexcept;
};

} // namespace chernobyl::launcher

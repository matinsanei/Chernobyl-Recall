#include "ServerBrowserClient.hpp"
#include "NetworkPackets.hpp"

#include <enet/enet.h>

#include <array>
#include <chrono>
#include <cstdio>
#include <cstring>

namespace chornobyl::launcher {

namespace {

[[nodiscard]] uint64_t nowUtcMs() noexcept {
    return static_cast<uint64_t>(
        std::chrono::duration_cast<std::chrono::milliseconds>(
            std::chrono::system_clock::now().time_since_epoch()
        ).count()
    );
}

} // namespace

const char* ServerBrowserClient::zoneName(master::MapCropZone z) noexcept {
    switch (z) {
        case master::MapCropZone::Pripyat:      return "Pripyat";
        case master::MapCropZone::DugaRadar:    return "Duga Radar";
        case master::MapCropZone::YanovStation: return "Yanov Station";
        case master::MapCropZone::JupiterPlant: return "Jupiter Plant";
        case master::MapCropZone::Any:
        default:                                return "All Zones";
    }
}

std::vector<ServerBrowserEntry> ServerBrowserClient::offlineFallbackServers(master::MapCropZone preferredZone) {
    const std::vector<ServerBrowserEntry> all{
        {"[EU-Central] Pripyat Hardcore #01", "127.0.0.1", 7777, master::MapCropZone::Pripyat, 74, 100, 60, 24, 0, true},
        {"[EU-West] Duga Radar Squads #02",  "127.0.0.1", 7778, master::MapCropZone::DugaRadar, 58, 100, 60, 31, 0, true},
        {"[NA-East] Yanov Winter #03",       "127.0.0.1", 7779, master::MapCropZone::YanovStation, 41, 100, 60, 48, 0, true},
    };
    if (preferredZone == master::MapCropZone::Any) {
        return all;
    }
    std::vector<ServerBrowserEntry> filtered;
    for (const auto& s : all) {
        if (s.zone == preferredZone) {
            filtered.push_back(s);
        }
    }
    return filtered;
}

std::vector<ServerBrowserEntry> ServerBrowserClient::queryServers(
    const std::string& masterIp,
    uint16_t masterPort,
    master::MapCropZone preferredZone,
    uint32_t timeoutMs) noexcept
{
    try {
        if (enet_initialize() != 0) {
            return offlineFallbackServers(preferredZone);
        }

        ENetHost* client = enet_host_create(nullptr, 1, 2, 0, 0);
        if (client == nullptr) {
            enet_deinitialize();
            return offlineFallbackServers(preferredZone);
        }

        ENetAddress addr{};
        enet_address_set_host(&addr, masterIp.c_str());
        addr.port = masterPort;

        ENetPeer* peer = enet_host_connect(client, &addr, 2, 0);
        if (peer == nullptr) {
            enet_host_destroy(client);
            enet_deinitialize();
            return offlineFallbackServers(preferredZone);
        }

        const auto tStart = std::chrono::steady_clock::now();
        ENetEvent ev{};
        bool connected = false;
        const auto deadline = tStart + std::chrono::milliseconds(timeoutMs);
        while (std::chrono::steady_clock::now() < deadline) {
            if (enet_host_service(client, &ev, 20) > 0 && ev.type == ENET_EVENT_TYPE_CONNECT) {
                connected = true;
                break;
            }
        }

        if (!connected) {
            enet_peer_reset(peer);
            enet_host_destroy(client);
            enet_deinitialize();
            return offlineFallbackServers(preferredZone);
        }

        const uint64_t ts    = nowUtcMs();
        const uint64_t nonce = 0x42424242ULL;
        std::array<uint8_t, 32> devKey{};
        constexpr const char kDevKey[] = "Chornobyl_Local_Dev_Loopback_Key";
        std::memcpy(devKey.data(), kDevKey, sizeof(kDevKey) - 1);

        master::ClientMatchmakeReqPacket req{};
        req.protocolBuildHash  = net::kProtocolBuildHash;
        req.clientBuildId      = 1;
        req.timestampUtcMs     = ts;
        req.sessionNonce       = nonce;
        req.preferredZone      = preferredZone;
        req.dynamicSessionHash = net::computeDynamicSessionHash(ts, nonce, req.clientBuildId, std::array<uint8_t, 32>{}, devKey);
        std::snprintf(req.playerCallsign.data(), req.playerCallsign.size(), "LauncherQuery");

        std::array<std::byte, net::kMaxPacketBytes> txBuf{};
        const std::size_t bytes = master::serializeMasterPacket(
            txBuf, master::MasterPacketType::ClientMatchmakeRequest, 1, ts, req
        );
        if (bytes > 0) {
            if (ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, ENET_PACKET_FLAG_RELIABLE)) {
                enet_peer_send(peer, 1, pkt);
            }
        }

        std::vector<ServerBrowserEntry> results;
        const auto respDeadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeoutMs);
        while (std::chrono::steady_clock::now() < respDeadline) {
            if (enet_host_service(client, &ev, 20) > 0 && ev.type == ENET_EVENT_TYPE_RECEIVE) {
                const auto rttMs = static_cast<uint32_t>(
                    std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - tStart).count()
                );
                const std::span<const std::byte> dg(reinterpret_cast<const std::byte*>(ev.packet->data), ev.packet->dataLength);
                if (const auto hdr = master::parseMasterHeader(dg)) {
                    if (const auto resp = master::parseMasterPayload<master::ClientMatchmakeRespPacket>(dg, *hdr)) {
                        if (resp->status == master::MatchmakeStatus::Success) {
                            results.push_back(ServerBrowserEntry{
                                .name           = std::string("Live ") + zoneName(resp->zone) + " Lobby",
                                .ip             = resp->serverIp.data(),
                                .port           = resp->serverPort,
                                .zone           = resp->zone,
                                .currentPlayers = resp->currentLobbyPlayers,
                                .maxPlayers     = 100,
                                .tickRateHz     = 60,
                                .pingMs         = (rttMs == 0) ? 1 : rttMs,
                                .matchTicket    = resp->matchTicket,
                                .isOfflineMock  = false,
                            });
                        }
                    }
                }
                enet_packet_destroy(ev.packet);
                break;
            }
        }

        enet_peer_disconnect_now(peer, 0);
        enet_host_destroy(client);
        enet_deinitialize();
        return results.empty() ? offlineFallbackServers(preferredZone) : results;
    } catch (...) {
        return offlineFallbackServers(preferredZone);
    }
}

} // namespace chornobyl::launcher

#pragma once

// /Shared/MasterServerPackets.hpp
// Wire protocol packets for Master Server <-> Dedicated Game Server
// and Client / Launcher <-> Master Server matchmaking.
// C++20, packed, zero-allocation, trivially copyable.

#include "GameTypes.hpp"
#include "NetworkPackets.hpp"

#include <array>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <span>
#include <type_traits>

namespace chornobyl::master {

inline constexpr uint16_t kMasterProtocolMagic   = 0x4D53; // 'MS'
inline constexpr uint16_t kMasterProtocolVersion = 3;
inline constexpr uint16_t kDefaultMasterPort     = 17770;
inline constexpr uint64_t kServerHeartbeatTimeoutMs = 10000; // 10s timeout
inline constexpr uint64_t kServerRegistrationWindowMs = 60000; // Replay window
inline constexpr std::size_t kMaxRegisteredServers = 64;

enum class MasterPacketType : uint8_t {
    Invalid                  = 0x00,

    // GameServer -> MasterServer (Registration & Telemetry)
    ServerRegisterRequest    = 0x01,
    ServerRegisterResponse   = 0x02,
    ServerHeartbeatRequest   = 0x03,
    ServerHeartbeatResponse  = 0x04,

    // Client/Launcher -> MasterServer (Matchmaking & Discovery)
    ClientMatchmakeRequest   = 0x10,
    ClientMatchmakeResponse  = 0x11,
};

enum class MapCropZone : uint8_t {
    Any           = 0,
    Pripyat       = 1,
    DugaRadar     = 2,
    YanovStation  = 3,
    JupiterPlant  = 4,
};

enum class MatchmakeStatus : uint8_t {
    Success            = 0,
    Queued             = 1,
    NoServersAvailable = 2,
    RejectedAuth       = 3,
    ServerFull         = 4,
};

#pragma pack(push, 1)

struct MasterPacketHeader {
    uint16_t         magic          = kMasterProtocolMagic;
    uint16_t         version        = kMasterProtocolVersion;
    MasterPacketType type           = MasterPacketType::Invalid;
    uint16_t         payloadSize    = 0;
    uint32_t         sequenceNumber = 0;
    uint64_t         timestampMs    = 0;
};
static_assert(sizeof(MasterPacketHeader) == 19);

// ---------------------------------------------------------------------------
// Game Server Registration & Telemetry Packets
// ---------------------------------------------------------------------------

struct ServerRegisterReqPacket {
    uint16_t          gamePort       = 0;
    MapCropZone       zone           = MapCropZone::Pripyat;
    uint16_t          maxPlayers     = 100;
    uint16_t          currentPlayers = 0;
    net::MatchState   matchState     = net::MatchState::Lobby;
    float             avgTickMs      = 16.66f;
    std::array<char, 32> serverName{};
    uint64_t          registrationNonce = 0; // Random per attempt; replay-cache key
    uint64_t          timestampUtcMs = 0;
    std::array<uint8_t, 32> authDigest{}; // HMAC-SHA256 over the fields above
};
static_assert(sizeof(ServerRegisterReqPacket) == 92);

struct ServerRegisterRespPacket {
    uint8_t  success              = 0; // 1 = registered
    uint32_t assignedServerId     = 0;
    uint16_t heartbeatIntervalSec = 2;
};
static_assert(sizeof(ServerRegisterRespPacket) == 7);

struct ServerHeartbeatReqPacket {
    uint32_t        serverId       = 0;
    uint16_t        currentPlayers = 0;
    net::MatchState matchState     = net::MatchState::Lobby;
    float           avgTickMs      = 16.66f;
    uint64_t        timestampUtcMs = 0;
};
static_assert(sizeof(ServerHeartbeatReqPacket) == 19);

struct ServerHeartbeatRespPacket {
    uint8_t acknowledged = 1;
    uint8_t command      = 0; // 0 = continue, 1 = shutdown
};
static_assert(sizeof(ServerHeartbeatRespPacket) == 2);

// ---------------------------------------------------------------------------
// Client Matchmaking & Queue Assignment Packets
// ---------------------------------------------------------------------------

struct ClientMatchmakeReqPacket {
    uint32_t                protocolBuildHash = net::kProtocolBuildHash;
    uint32_t                clientBuildId     = 1;
    uint64_t                timestampUtcMs    = 0;
    uint64_t                sessionNonce      = 0;
    std::array<uint8_t, 32> dynamicSessionHash{};
    MapCropZone             preferredZone     = MapCropZone::Any;
    std::array<char, 24>    playerCallsign{};
};
static_assert(sizeof(ClientMatchmakeReqPacket) == 81);
static_assert(alignof(ClientMatchmakeReqPacket) == 1);

struct ClientMatchmakeRespPacket {
    MatchmakeStatus      status              = MatchmakeStatus::NoServersAvailable;
    std::array<char, 16> serverIp{};
    uint16_t             serverPort          = 0;
    uint64_t             matchTicket         = 0;
    MapCropZone          zone                = MapCropZone::Any;
    uint16_t             currentLobbyPlayers = 0;
};
static_assert(sizeof(ClientMatchmakeRespPacket) == 30);

#pragma pack(pop)

static_assert(std::is_trivially_copyable_v<MasterPacketHeader>);
static_assert(std::is_trivially_copyable_v<ServerRegisterReqPacket>);
static_assert(std::is_trivially_copyable_v<ServerRegisterRespPacket>);
static_assert(std::is_trivially_copyable_v<ServerHeartbeatReqPacket>);
static_assert(std::is_trivially_copyable_v<ServerHeartbeatRespPacket>);
static_assert(std::is_trivially_copyable_v<ClientMatchmakeReqPacket>);
static_assert(std::is_trivially_copyable_v<ClientMatchmakeRespPacket>);

// ---------------------------------------------------------------------------
// Serialization / Deserialization Helpers
// ---------------------------------------------------------------------------

template <typename TPayload>
[[nodiscard]] inline std::size_t serializeMasterPacket(
    std::span<std::byte> outBuffer,
    MasterPacketType type,
    uint32_t sequenceNumber,
    uint64_t timestampMs,
    const TPayload& payload) noexcept
{
    static_assert(std::is_trivially_copyable_v<TPayload>);
    const std::size_t required = sizeof(MasterPacketHeader) + sizeof(TPayload);
    if (outBuffer.size() < required) {
        return 0;
    }

    MasterPacketHeader hdr{};
    hdr.magic          = kMasterProtocolMagic;
    hdr.version        = kMasterProtocolVersion;
    hdr.type           = type;
    hdr.payloadSize    = static_cast<uint16_t>(sizeof(TPayload));
    hdr.sequenceNumber = sequenceNumber;
    hdr.timestampMs    = timestampMs;

    std::memcpy(outBuffer.data(), &hdr, sizeof(MasterPacketHeader));
    std::memcpy(outBuffer.data() + sizeof(MasterPacketHeader), &payload, sizeof(TPayload));
    return required;
}

[[nodiscard]] inline std::optional<MasterPacketHeader> parseMasterHeader(
    std::span<const std::byte> datagram) noexcept
{
    if (datagram.size() < sizeof(MasterPacketHeader)) {
        return std::nullopt;
    }
    MasterPacketHeader hdr{};
    std::memcpy(&hdr, datagram.data(), sizeof(MasterPacketHeader));
    if (hdr.magic != kMasterProtocolMagic || hdr.version != kMasterProtocolVersion) {
        return std::nullopt;
    }
    if (datagram.size() < sizeof(MasterPacketHeader) + hdr.payloadSize) {
        return std::nullopt;
    }
    return hdr;
}

template <typename TPayload>
[[nodiscard]] inline std::optional<TPayload> parseMasterPayload(
    std::span<const std::byte> datagram,
    const MasterPacketHeader& hdr) noexcept
{
    static_assert(std::is_trivially_copyable_v<TPayload>);
    if (hdr.payloadSize != sizeof(TPayload)) {
        return std::nullopt;
    }
    TPayload payload{};
    std::memcpy(&payload, datagram.data() + sizeof(MasterPacketHeader), sizeof(TPayload));
    return payload;
}

// ---------------------------------------------------------------------------
// Server registration authentication (HMAC-SHA256 over name|port|zone|time)
// ---------------------------------------------------------------------------

/// Signs every field the master copies into the listing, not just the identity,
/// so replaying a sniffed registration cannot tamper with player counts/state.
/// The random registration nonce is tracked by the master to reject replays
/// from any source address within the freshness window.
[[nodiscard]] constexpr std::array<uint8_t, 32> computeServerRegistrationProof(
    const std::array<char, 32>& serverName,
    uint16_t gamePort,
    MapCropZone zone,
    uint16_t maxPlayers,
    uint16_t currentPlayers,
    net::MatchState matchState,
    float avgTickMs,
    uint64_t registrationNonce,
    uint64_t timestampUtcMs,
    std::span<const uint8_t> authKey) noexcept
{
    std::array<uint8_t, 32 + 2 + 1 + 2 + 2 + 1 + 4 + 8 + 8> message{};
    for (std::size_t i = 0; i < serverName.size(); ++i) {
        message[i] = static_cast<uint8_t>(static_cast<unsigned char>(serverName[i]));
    }
    message[32] = static_cast<uint8_t>(gamePort & 0xFFU);
    message[33] = static_cast<uint8_t>((gamePort >> 8) & 0xFFU);
    message[34] = static_cast<uint8_t>(zone);
    message[35] = static_cast<uint8_t>(maxPlayers & 0xFFU);
    message[36] = static_cast<uint8_t>((maxPlayers >> 8) & 0xFFU);
    message[37] = static_cast<uint8_t>(currentPlayers & 0xFFU);
    message[38] = static_cast<uint8_t>((currentPlayers >> 8) & 0xFFU);
    message[39] = static_cast<uint8_t>(matchState);

    const uint32_t avgTickBits = std::bit_cast<uint32_t>(avgTickMs);
    for (std::size_t i = 0; i < 4; ++i) {
        message[40 + i] = static_cast<uint8_t>((avgTickBits >> (i * 8)) & 0xFFU);
    }
    for (std::size_t i = 0; i < 8; ++i) {
        message[44 + i] = static_cast<uint8_t>((registrationNonce >> (i * 8)) & 0xFFU);
        message[52 + i] = static_cast<uint8_t>((timestampUtcMs >> (i * 8)) & 0xFFU);
    }
    return chornobyl::crypto::hmacSha256(authKey, message);
}

} // namespace chornobyl::master

#pragma once

#include "GameTypes.hpp"
#include "NetcodeQos.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <span>
#include <type_traits>

namespace chernobyl::crypto {

/// Constant-time 32-byte digest comparison (prevents timing side-channels).
[[nodiscard]] inline bool constantTimeEqual(
    std::span<const uint8_t, 32> a,
    std::span<const uint8_t, 32> b) noexcept
{
    uint8_t diff = 0;
    for (std::size_t i = 0; i < 32; ++i) {
        diff |= static_cast<uint8_t>(a[i] ^ b[i]);
    }
    return diff == 0;
}

/// Zero-dependency, zero-allocation SHA-256 (FIPS 180-4).
[[nodiscard]] constexpr std::array<uint8_t, 32> sha256(std::span<const uint8_t> data) noexcept {
    constexpr std::array<uint32_t, 64> kRoundConstants{
        0x428a2f98U, 0x71374491U, 0xb5c0fbcfU, 0xe9b5dba5U, 0x3956c25bU, 0x59f111f1U, 0x923f82a4U, 0xab1c5ed5U,
        0xd807aa98U, 0x12835b01U, 0x243185beU, 0x550c7dc3U, 0x72be5d74U, 0x80deb1feU, 0x9bdc06a7U, 0xc19bf174U,
        0xe49b69c1U, 0xefbe4786U, 0x0fc19dc6U, 0x240ca1ccU, 0x2de92c6fU, 0x4a7484aaU, 0x5cb0a9dcU, 0x76f988daU,
        0x983e5152U, 0xa831c66dU, 0xb00327c8U, 0xbf597fc7U, 0xc6e00bf3U, 0xd5a79147U, 0x06ca6351U, 0x14292967U,
        0x27b70a85U, 0x2e1b2138U, 0x4d2c6dfcU, 0x53380d13U, 0x650a7354U, 0x766a0abbU, 0x81c2c92eU, 0x92722c85U,
        0xa2bfe8a1U, 0xa81a664bU, 0xc24b8b70U, 0xc76c51a3U, 0xd192e819U, 0xd6990624U, 0xf40e3585U, 0x106aa070U,
        0x19a4c116U, 0x1e376c08U, 0x2748774cU, 0x34b0bcb5U, 0x391c0cb3U, 0x4ed8aa4aU, 0x5b9cca4fU, 0x682e6ff3U,
        0x748f82eeU, 0x78a5636fU, 0x84c87814U, 0x8cc70208U, 0x90befffaU, 0xa4506cebU, 0xbef9a3f7U, 0xc67178f2U,
    };

    auto rotr = [](uint32_t x, uint32_t n) noexcept -> uint32_t {
        return (x >> n) | (x << (32U - n));
    };

    std::array<uint32_t, 8> state{
        0x6a09e667U, 0xbb67ae85U, 0x3c6ef372U, 0xa54ff53aU,
        0x510e527fU, 0x9b05688cU, 0x1f83d9abU, 0x5be0cd19U,
    };

    auto compressBlock = [&](const std::array<uint8_t, 64>& block) noexcept {
        std::array<uint32_t, 64> w{};
        for (std::size_t i = 0; i < 16; ++i) {
            w[i] = (static_cast<uint32_t>(block[i * 4]) << 24) |
                   (static_cast<uint32_t>(block[i * 4 + 1]) << 16) |
                   (static_cast<uint32_t>(block[i * 4 + 2]) << 8) |
                   static_cast<uint32_t>(block[i * 4 + 3]);
        }
        for (std::size_t i = 16; i < 64; ++i) {
            const uint32_t s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
            const uint32_t s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16] + s0 + w[i - 7] + s1;
        }

        uint32_t a = state[0], b = state[1], c = state[2], d = state[3];
        uint32_t e = state[4], f = state[5], g = state[6], h = state[7];

        for (std::size_t i = 0; i < 64; ++i) {
            const uint32_t S1    = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
            const uint32_t ch    = (e & f) ^ ((~e) & g);
            const uint32_t temp1 = h + S1 + ch + kRoundConstants[i] + w[i];
            const uint32_t S0    = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
            const uint32_t maj   = (a & b) ^ (a & c) ^ (b & c);
            const uint32_t temp2 = S0 + maj;

            h = g; g = f; f = e; e = d + temp1;
            d = c; c = b; b = a; a = temp1 + temp2;
        }

        state[0] += a; state[1] += b; state[2] += c; state[3] += d;
        state[4] += e; state[5] += f; state[6] += g; state[7] += h;
    };

    std::array<uint8_t, 64> block{};
    std::size_t blockLen = 0;

    for (const uint8_t byte : data) {
        block[blockLen++] = byte;
        if (blockLen == 64) {
            compressBlock(block);
            blockLen = 0;
        }
    }

    block[blockLen++] = 0x80;
    if (blockLen > 56) {
        while (blockLen < 64) {
            block[blockLen++] = 0;
        }
        compressBlock(block);
        blockLen = 0;
    }
    while (blockLen < 56) {
        block[blockLen++] = 0;
    }

    const uint64_t bitLen = static_cast<uint64_t>(data.size()) * 8ULL;
    for (std::size_t i = 0; i < 8; ++i) {
        block[56 + i] = static_cast<uint8_t>((bitLen >> ((7 - i) * 8)) & 0xFFU);
    }
    compressBlock(block);

    std::array<uint8_t, 32> digest{};
    for (std::size_t i = 0; i < 8; ++i) {
        digest[i * 4]     = static_cast<uint8_t>((state[i] >> 24) & 0xFFU);
        digest[i * 4 + 1] = static_cast<uint8_t>((state[i] >> 16) & 0xFFU);
        digest[i * 4 + 2] = static_cast<uint8_t>((state[i] >> 8) & 0xFFU);
        digest[i * 4 + 3] = static_cast<uint8_t>(state[i] & 0xFFU);
    }
    return digest;
}

/// Zero-allocation HMAC-SHA256 (RFC 2104) for up to 256-byte messages.
[[nodiscard]] constexpr std::array<uint8_t, 32> hmacSha256(
    std::span<const uint8_t> key,
    std::span<const uint8_t> message) noexcept
{
    std::array<uint8_t, 64> keyBlock{};
    if (key.size() > 64) {
        const auto hashedKey = sha256(key);
        for (std::size_t i = 0; i < 32; ++i) {
            keyBlock[i] = hashedKey[i];
        }
    } else {
        for (std::size_t i = 0; i < key.size(); ++i) {
            keyBlock[i] = key[i];
        }
    }

    std::array<uint8_t, 64 + 256> innerBuf{};
    for (std::size_t i = 0; i < 64; ++i) {
        innerBuf[i] = static_cast<uint8_t>(keyBlock[i] ^ 0x36U);
    }
    const std::size_t msgLen = (message.size() <= 256) ? message.size() : 256;
    for (std::size_t i = 0; i < msgLen; ++i) {
        innerBuf[64 + i] = message[i];
    }
    const auto innerHash = sha256(std::span<const uint8_t>(innerBuf.data(), 64 + msgLen));

    std::array<uint8_t, 64 + 32> outerBuf{};
    for (std::size_t i = 0; i < 64; ++i) {
        outerBuf[i] = static_cast<uint8_t>(keyBlock[i] ^ 0x5CU);
    }
    for (std::size_t i = 0; i < 32; ++i) {
        outerBuf[64 + i] = innerHash[i];
    }
    return sha256(outerBuf);
}

} // namespace chernobyl::crypto

namespace chernobyl::net {

inline constexpr uint16_t kProtocolMagic   = 0x4352; // 'CR'
inline constexpr uint16_t kProtocolVersion = 3;
inline constexpr std::size_t kMaxPacketBytes = 1200;
inline constexpr uint16_t kInvalidPlayerId = 0xFFFF;
inline constexpr uint16_t kMaxLobbyPlayers = 100;
inline constexpr std::size_t kLootBatchCapacity = 40;

/// ENet channel assignments (must match Docs/INFRASTRUCTURE_SPEC.md).
enum class NetworkChannel : uint8_t {
    Control  = 0, // Reliable: Handshake, MatchState, Heartbeat, Disconnect
    Movement = 1, // Unreliable Sequenced: High-frequency player transforms & inputs
    Gameplay = 2, // Reliable: Combat, Loot, Loadout, Emission, AntiCamp
};
inline constexpr std::size_t kChannelCount = 3;

/// Network opcodes for all Client <-> Server UDP messages.
enum class PacketType : uint8_t {
    Invalid               = 0x00,

    // Channel 0: Control & Security (0x01 - 0x0F)
    C2S_Handshake         = 0x01,
    S2C_HandshakeAck      = 0x02,
    S2C_Disconnect        = 0x03,
    C2S_Heartbeat         = 0x04,
    S2C_HeartbeatAck      = 0x05,
    S2C_MatchState        = 0x06,
    C2S_Hello             = 0x07,
    S2C_AuthChallenge     = 0x08,
    C2S_AuthResponse      = 0x09,
    C2S_NetworkPing       = 0x0A,
    S2C_NetworkPong       = 0x0B,
    S2C_NetStats          = 0x0C,
    C2S_ClientAck         = 0x0D,

    // Channel 1: Movement & Stance State (0x10 - 0x2F)
    C2S_PlayerInput       = 0x10,
    S2C_PlayerState       = 0x11,
    S2C_PlayerStateBatch  = 0x12,

    // Channel 2: Combat, Loot, Loadout, Zone & Anti-Camping (0x30 - 0x6F)
    C2S_WeaponFire        = 0x30,
    S2C_HitConfirm        = 0x31,
    S2C_PlayerEliminated  = 0x32,
    C2S_LootInteract      = 0x33,
    S2C_LootSpawnBatch    = 0x34,
    S2C_LootStateUpdate   = 0x35,
    S2C_LoadoutSync       = 0x36,
    S2C_EmissionZone      = 0x50,
    S2C_AntiCampEvent     = 0x51,
};

enum class MatchState : uint8_t {
    Lobby  = 0,
    Active = 1,
    Ended  = 2,
};

#pragma pack(push, 1)

/// Common fixed-size header prepended to every UDP datagram (20 bytes).
struct PacketHeader {
    uint16_t       magic          = kProtocolMagic;
    uint16_t       version        = kProtocolVersion;
    PacketType     type           = PacketType::Invalid;
    NetworkChannel channel        = NetworkChannel::Control;
    uint16_t       payloadSize    = 0;
    uint32_t       sequenceNumber = 0;
    uint64_t       timestampMs    = 0;
};
static_assert(sizeof(PacketHeader) == 20);

// -----------------------------------------------------------------------------
// Channel 0: Connection Handshake, Cryptographic Heartbeat & Match State
// -----------------------------------------------------------------------------

struct C2S_HelloPacket {
    uint32_t                protocolVersion   = kProtocolVersion;
    uint32_t                protocolBuildHash = 0; // Must match kProtocolBuildHash
    uint32_t                clientBuildId     = 1;
    uint64_t                launchTimestampMs = 0;
    std::array<uint8_t, 32> moduleIntegrityDigest{};
    std::array<char, 24>    playerCallsign{};
};
static_assert(sizeof(C2S_HelloPacket) == 76);
static_assert(alignof(C2S_HelloPacket) == 1);

struct S2C_AuthChallengePacket {
    std::array<uint8_t, 16> challengeNonce{}; // 128-bit CSPRNG server challenge
    uint64_t                serverTimestampMs = 0;
};
static_assert(sizeof(S2C_AuthChallengePacket) == 24);
static_assert(alignof(S2C_AuthChallengePacket) == 1);

struct C2S_AuthResponsePacket {
    std::array<uint8_t, 16> challengeNonce{};
    uint64_t                clientTimestampMs = 0;
    std::array<uint8_t, 32> responseSignature{};
};
static_assert(sizeof(C2S_AuthResponsePacket) == 56);
static_assert(alignof(C2S_AuthResponsePacket) == 1);

struct C2S_HandshakePacket {
    uint32_t clientBuildId  = 0;
    uint32_t clientTickRate = 60;
    uint64_t timestampUtcMs = 0;
    uint64_t sessionNonce   = 0;
    std::array<uint8_t, 32> dynamicSessionHash{};
    std::array<char, 24>    playerCallsign{};
};
static_assert(sizeof(C2S_HandshakePacket) == 80);

enum class HandshakeStatus : uint8_t {
    Accepted            = 0,
    RejectedVersion     = 1,
    RejectedAntiCheat   = 2,
    RejectedServerFull  = 3,
    RejectedTimeout     = 4,
    RejectedRateLimited = 5, // Retry with backoff; connection is kept open
};

struct S2C_HandshakeAckPacket {
    HandshakeStatus status           = HandshakeStatus::RejectedVersion;
    MatchState      matchState       = MatchState::Lobby;
    uint16_t        assignedPlayerId = kInvalidPlayerId;
    uint32_t        serverTickRate   = 60;
    uint64_t        serverTimeMs     = 0;
    uint64_t        sessionSalt      = 0;
};
static_assert(sizeof(S2C_HandshakeAckPacket) == 24);

struct S2C_MatchStatePacket {
    MatchState state        = MatchState::Lobby;
    uint8_t    reserved     = 0;
    uint16_t   alivePlayers = 0;
    uint64_t   serverTimeMs = 0;
};
static_assert(sizeof(S2C_MatchStatePacket) == 12);

struct HeartbeatPacket {
    uint64_t clientTimeMs   = 0;
    uint64_t challengeNonce = 0;
    std::array<uint8_t, 32> responseDigest{};
};
static_assert(sizeof(HeartbeatPacket) == 48);

enum class DisconnectReason : uint8_t {
    ServerShutdown = 0,
    ProtocolError  = 1,
    RateLimited    = 2,
    AntiCheatKick  = 3,
    MatchEnded     = 4,
};

/// Server -> Client graceful disconnect with an explicit reason (4 bytes).
struct S2C_DisconnectPacket {
    DisconnectReason reason     = DisconnectReason::ServerShutdown;
    uint8_t          reserved0  = 0;
    uint16_t         reserved1  = 0;
};
static_assert(sizeof(S2C_DisconnectPacket) == 4);

/// Client -> Server RTT probe (12 bytes). Echoed back verbatim for measurement.
struct C2S_NetworkPingPacket {
    uint64_t clientSendMs = 0;
    uint32_t clientTick   = 0;
};
static_assert(sizeof(C2S_NetworkPingPacket) == 12);

/// Server -> Client RTT probe reply (24 bytes).
struct S2C_NetworkPongPacket {
    uint64_t clientSendMs       = 0; // Echoed client timestamp
    uint64_t serverRecvMs       = 0;
    uint32_t serverTick         = 0;
    uint32_t lastAckedSnapshot  = 0;
};
static_assert(sizeof(S2C_NetworkPongPacket) == 24);

/// Client -> Server snapshot acknowledgement + client-side quality report (12 bytes).
struct C2S_ClientAckPacket {
    uint32_t ackedSnapshotSeq = 0;
    uint16_t rttMs            = 0;
    uint16_t jitterMs         = 0;
    uint16_t lossPermille     = 0;
    uint16_t reserved         = 0;
};
static_assert(sizeof(C2S_ClientAckPacket) == 12);

/// Server -> Client authoritative connection-quality report (24 bytes).
struct S2C_NetStatsPacket {
    uint16_t tickRate          = 60;
    uint16_t activePlayers     = 0;
    uint16_t alivePlayers      = 0;
    uint16_t yourRttMs         = 0;
    uint16_t yourJitterMs      = 0;
    uint16_t yourLossPermille  = 0;
    uint32_t serverTick        = 0;
    float    avgTickTimeMs     = 16.66f;
    uint32_t serverTxBytesPerSec = 0;
};
static_assert(sizeof(S2C_NetStatsPacket) == 24);

// -----------------------------------------------------------------------------
// Channel 1: Full Player Transform, Stance & Tactical Slide State
// -----------------------------------------------------------------------------

/// Client -> Server movement & stance input state (36 bytes).
struct C2S_PlayerInputPacket {
    uint32_t inputSequence    = 0;
    uint32_t clientTick       = 0;
    Vec3f    position{};
    Vec3i16  velocity{};
    uint16_t yawQuantized     = 0;
    uint16_t pitchQuantized   = 0;
    uint16_t stanceFlags      = FLAG_NONE;
    uint8_t  currentStamina   = 100; // 0..100
    uint8_t  slidePhase       = 0;
    uint16_t equippedWeaponId = 0;
};
static_assert(sizeof(C2S_PlayerInputPacket) == 36);

/// Server -> Client replicated player state (36 bytes).
struct S2C_PlayerStatePacket {
    uint16_t playerId         = kInvalidPlayerId;
    uint16_t stanceFlags      = FLAG_NONE;
    uint32_t lastAckedInput   = 0;
    Vec3f    position{};
    Vec3i16  velocity{};
    uint16_t yawQuantized     = 0;
    uint16_t pitchQuantized   = 0;
    uint8_t  currentStamina   = 100; // 0..100
    uint8_t  health           = 100; // 0..100
    uint8_t  radiation        = 0;   // 0..100
    uint8_t  slidePhase       = 0;
    uint16_t equippedWeaponId = 0;
};
static_assert(sizeof(S2C_PlayerStatePacket) == 36);

/// Fixed header prefixed to a variable-length batch of S2C_PlayerStatePacket
/// entries (16 bytes). Batching amortises the 20-byte PacketHeader across up to
/// kSnapshotBatchMaxEntries players and is the primary outbound bandwidth win.
struct S2C_PlayerStateBatchHeader {
    uint32_t snapshotSeq = 0;
    uint64_t serverTimeMs = 0;
    uint16_t observerId   = kInvalidPlayerId;
    uint16_t entryCount   = 0;
};
static_assert(sizeof(S2C_PlayerStateBatchHeader) == 16);

/// Worst-case serialized size of a full batch inside a single datagram.
inline constexpr std::size_t kMaxStateBatchDatagramBytes =
    sizeof(PacketHeader) + sizeof(S2C_PlayerStateBatchHeader)
    + kSnapshotBatchMaxEntries * sizeof(S2C_PlayerStatePacket);
static_assert(kMaxStateBatchDatagramBytes <= kMaxPacketBytes,
              "State batch exceeds safe MTU; reduce kSnapshotBatchMaxEntries");

// -----------------------------------------------------------------------------
// Channel 2: Combat, World Loot, Loadout, Emission & Anti-Camping
// -----------------------------------------------------------------------------

struct C2S_WeaponFirePacket {
    uint32_t shotSequence            = 0;
    uint32_t clientTick              = 0;
    uint16_t weaponId                = 0;
    uint8_t  fireMode                = 0;
    uint8_t  ammoRemaining           = 0;
    Vec3f    muzzleOrigin{};
    Vec3f    aimDirection{};
    uint64_t clientRenderTimestampMs = 0; // Target historical timestamp for lag compensation
};
static_assert(sizeof(C2S_WeaponFirePacket) == 44);

enum class HitZone : uint8_t {
    None   = 0,
    Head   = 1,
    Thorax = 2,
    Limb   = 3,
    Armor  = 4,
};

struct S2C_HitConfirmPacket {
    uint16_t attackerId        = kInvalidPlayerId;
    uint16_t victimId          = kInvalidPlayerId;
    uint16_t damageDealt       = 0;
    uint16_t victimHealthAfter = 0;
    HitZone  hitZone           = HitZone::None;
    uint8_t  isKill            = 0;
    uint16_t reserved          = 0;
};
static_assert(sizeof(S2C_HitConfirmPacket) == 12);

/// Client -> Server pickup request for a specific world loot instance (8 bytes).
struct C2S_LootInteractPacket {
    uint32_t lootInstanceId = 0;
    uint32_t clientTick     = 0;
};
static_assert(sizeof(C2S_LootInteractPacket) == 8);

/// Server -> Client batch of spawned world loot items (844 bytes).
struct S2C_LootSpawnBatchPacket {
    uint16_t batchIndex = 0;
    uint16_t itemCount  = 0;
    std::array<WorldLootItem, kLootBatchCapacity> items{};
};
static_assert(sizeof(S2C_LootSpawnBatchPacket) == 844);

/// Server -> All Clients authoritative loot state update (8 bytes).
struct S2C_LootStateUpdatePacket {
    uint32_t lootInstanceId = 0;
    uint16_t looterPlayerId = kInvalidPlayerId;
    uint8_t  isLooted       = 0;
    uint8_t  reserved       = 0;
};
static_assert(sizeof(S2C_LootStateUpdatePacket) == 8);

/// Server -> Client authoritative loadout, health & radiation sync (24 bytes).
struct S2C_LoadoutSyncPacket {
    uint16_t      targetPlayerId = kInvalidPlayerId;
    uint8_t       health         = 100;
    uint8_t       radiation      = 0;
    PlayerLoadout loadout{};
};
static_assert(sizeof(S2C_LoadoutSyncPacket) == 24);

enum class EmissionState : uint8_t {
    Waiting   = 0,
    Shrinking = 1,
    Surge     = 2,
};

struct S2C_EmissionZonePacket {
    uint8_t       phase            = 0;
    EmissionState state            = EmissionState::Waiting;
    uint16_t      alivePlayers     = 0;
    Vec2f         currentCenter{};
    float         currentRadius    = 0.0f;
    Vec2f         targetCenter{};
    float         targetRadius     = 0.0f;
    float         timeRemainingSec = 0.0f;
};
static_assert(sizeof(S2C_EmissionZonePacket) == 32);

enum class AntiCampType : uint8_t {
    PdaRadioPing         = 0,
    RadiationPocketSpawn = 1,
    AnomalySurgeWarning  = 2,
};

struct S2C_AntiCampEventPacket {
    AntiCampType type           = AntiCampType::PdaRadioPing;
    uint8_t      severity       = 1;
    uint16_t     targetPlayerId = kInvalidPlayerId;
    Vec3f        worldLocation{};
    float        radiusMeters   = 5.0f;
    float        durationSec    = 15.0f;
};
static_assert(sizeof(S2C_AntiCampEventPacket) == 24);

#pragma pack(pop)

// -----------------------------------------------------------------------------
// Zero-Allocation Serialization, Validation & Quantization Helpers
// -----------------------------------------------------------------------------

template <typename T>
concept WirePacket = std::is_trivially_copyable_v<T> && std::is_standard_layout_v<T>;

/// Compile-time FNV-1a protocol build hash over magic, version, and core wire packet sizes.
/// Any mismatched struct layout or protocol version across Client/Server/Master is rejected immediately.
[[nodiscard]] consteval uint32_t computeProtocolBuildHash() noexcept {
    constexpr uint32_t kFnvOffset = 2166136261U;
    constexpr uint32_t kFnvPrime  = 16777619U;
    uint32_t h = kFnvOffset;
    auto mix = [&](uint32_t v) noexcept {
        for (int i = 0; i < 4; ++i) {
            h ^= static_cast<uint8_t>((v >> (i * 8)) & 0xFFU);
            h *= kFnvPrime;
        }
    };
    mix(kProtocolMagic);
    mix(kProtocolVersion);
    mix(static_cast<uint32_t>(sizeof(PacketHeader)));
    mix(static_cast<uint32_t>(sizeof(C2S_HelloPacket)));
    mix(static_cast<uint32_t>(sizeof(S2C_AuthChallengePacket)));
    mix(static_cast<uint32_t>(sizeof(C2S_AuthResponsePacket)));
    mix(static_cast<uint32_t>(sizeof(C2S_PlayerInputPacket)));
    mix(static_cast<uint32_t>(sizeof(S2C_PlayerStatePacket)));
    mix(static_cast<uint32_t>(sizeof(C2S_WeaponFirePacket)));
    mix(static_cast<uint32_t>(sizeof(S2C_HitConfirmPacket)));
    mix(static_cast<uint32_t>(sizeof(S2C_LootSpawnBatchPacket)));
    mix(static_cast<uint32_t>(sizeof(S2C_PlayerStateBatchHeader)));
    mix(static_cast<uint32_t>(sizeof(C2S_NetworkPingPacket)));
    mix(static_cast<uint32_t>(sizeof(S2C_NetworkPongPacket)));
    mix(static_cast<uint32_t>(sizeof(C2S_ClientAckPacket)));
    mix(static_cast<uint32_t>(sizeof(S2C_NetStatsPacket)));
    return h;
}
inline constexpr uint32_t kProtocolBuildHash = computeProtocolBuildHash();

// -----------------------------------------------------------------------------
// Variable-length Snapshot Batch Serialization (zero-allocation)
// -----------------------------------------------------------------------------

inline constexpr std::size_t kStateBatchPayloadHeaderBytes = sizeof(S2C_PlayerStateBatchHeader);

/// Serializes PacketHeader + batch header + packed player entries into `outBuffer`.
/// Returns total bytes written, or 0 on insufficient capacity.
[[nodiscard]] inline std::size_t serializePlayerStateBatch(
    std::span<std::byte> outBuffer,
    uint32_t sequenceNumber,
    uint64_t timestampMs,
    uint32_t snapshotSeq,
    uint16_t observerId,
    std::span<const S2C_PlayerStatePacket> entries) noexcept
{
    const std::size_t count = std::min(entries.size(), kSnapshotBatchMaxEntries);
    const std::size_t total = sizeof(PacketHeader) + kStateBatchPayloadHeaderBytes
                            + count * sizeof(S2C_PlayerStatePacket);
    if (outBuffer.size() < total) {
        return 0;
    }

    const PacketHeader header{
        .magic          = kProtocolMagic,
        .version        = kProtocolVersion,
        .type           = PacketType::S2C_PlayerStateBatch,
        .channel        = NetworkChannel::Movement,
        .payloadSize    = static_cast<uint16_t>(kStateBatchPayloadHeaderBytes
                                                + count * sizeof(S2C_PlayerStatePacket)),
        .sequenceNumber = sequenceNumber,
        .timestampMs    = timestampMs,
    };
    const S2C_PlayerStateBatchHeader batchHeader{
        .snapshotSeq  = snapshotSeq,
        .serverTimeMs = timestampMs,
        .observerId   = observerId,
        .entryCount   = static_cast<uint16_t>(count),
    };

    std::memcpy(outBuffer.data(), &header, sizeof(PacketHeader));
    std::memcpy(outBuffer.data() + sizeof(PacketHeader), &batchHeader, sizeof(batchHeader));
    if (count > 0) {
        std::memcpy(outBuffer.data() + sizeof(PacketHeader) + kStateBatchPayloadHeaderBytes,
                    entries.data(), count * sizeof(S2C_PlayerStatePacket));
    }
    return total;
}

struct ParsedPlayerStateBatch {
    S2C_PlayerStateBatchHeader header{};
    std::span<const std::byte> entriesBytes{};
};

/// Validates and views a variable-length state batch. Rejects malformed counts,
/// mismatched payload sizes, and oversize batches.
[[nodiscard]] inline std::optional<ParsedPlayerStateBatch> parsePlayerStateBatch(
    std::span<const std::byte> datagram,
    const PacketHeader& packetHeader) noexcept
{
    const std::size_t payloadSize = static_cast<std::size_t>(packetHeader.payloadSize);
    if (payloadSize < kStateBatchPayloadHeaderBytes) {
        return std::nullopt;
    }
    if (datagram.size() < sizeof(PacketHeader) + payloadSize) {
        return std::nullopt;
    }

    S2C_PlayerStateBatchHeader batchHeader{};
    std::memcpy(&batchHeader, datagram.data() + sizeof(PacketHeader), sizeof(batchHeader));

    if (batchHeader.entryCount > kSnapshotBatchMaxEntries) {
        return std::nullopt;
    }
    const std::size_t expected = kStateBatchPayloadHeaderBytes
                               + static_cast<std::size_t>(batchHeader.entryCount) * sizeof(S2C_PlayerStatePacket);
    if (payloadSize != expected) {
        return std::nullopt;
    }

    std::span<const std::byte> entries = datagram.subspan(
        sizeof(PacketHeader) + kStateBatchPayloadHeaderBytes,
        static_cast<std::size_t>(batchHeader.entryCount) * sizeof(S2C_PlayerStatePacket));
    return ParsedPlayerStateBatch{.header = batchHeader, .entriesBytes = entries};
}

/// Copies packed wire entries into an aligned caller-provided array (memcpy-safe).
[[nodiscard]] inline std::size_t extractPlayerStateBatchEntries(
    const ParsedPlayerStateBatch& batch,
    std::span<S2C_PlayerStatePacket> outEntries) noexcept
{
    const std::size_t count = std::min<std::size_t>(batch.header.entryCount, outEntries.size());
    if (count == 0) {
        return 0;
    }
    std::memcpy(outEntries.data(), batch.entriesBytes.data(), count * sizeof(S2C_PlayerStatePacket));
    return count;
}

/// Finite-float validation helpers to reject NaN/Inf fuzzer or exploit payloads.
[[nodiscard]] inline bool isFiniteFloat(float v) noexcept {
    return std::isfinite(v);
}

[[nodiscard]] inline bool isFiniteVec3f(const Vec3f& v) noexcept {
    return std::isfinite(v.x) && std::isfinite(v.y) && std::isfinite(v.z);
}

[[nodiscard]] inline bool isFiniteVec2f(const Vec2f& v) noexcept {
    return std::isfinite(v.x) && std::isfinite(v.y);
}

// NOTE: Zero hardcoded secrets in /Shared! All HMAC functions require an explicit
// runtime/ephemeral session key supplied by the Launcher, Kernel Driver, or Server.

template <WirePacket PayloadT>
[[nodiscard]] inline std::size_t serializePacket(
    std::span<std::byte> outBuffer,
    PacketType type,
    NetworkChannel channel,
    uint32_t sequenceNumber,
    uint64_t timestampMs,
    const PayloadT& payload) noexcept
{
    constexpr std::size_t totalSize = sizeof(PacketHeader) + sizeof(PayloadT);
    static_assert(totalSize <= kMaxPacketBytes, "Packet exceeds safe MTU limit");

    if (outBuffer.size() < totalSize) {
        return 0;
    }

    const PacketHeader header{
        .magic          = kProtocolMagic,
        .version        = kProtocolVersion,
        .type           = type,
        .channel        = channel,
        .payloadSize    = static_cast<uint16_t>(sizeof(PayloadT)),
        .sequenceNumber = sequenceNumber,
        .timestampMs    = timestampMs,
    };

    std::memcpy(outBuffer.data(), &header, sizeof(PacketHeader));
    std::memcpy(outBuffer.data() + sizeof(PacketHeader), &payload, sizeof(PayloadT));
    return totalSize;
}

[[nodiscard]] inline std::optional<PacketHeader> parseHeader(std::span<const std::byte> datagram) noexcept {
    if (datagram.size() < sizeof(PacketHeader)) {
        return std::nullopt;
    }

    PacketHeader header{};
    std::memcpy(&header, datagram.data(), sizeof(PacketHeader));

    if (header.magic != kProtocolMagic || header.version != kProtocolVersion) {
        return std::nullopt;
    }
    if (datagram.size() < sizeof(PacketHeader) + header.payloadSize) {
        return std::nullopt;
    }
    return header;
}

template <WirePacket PayloadT>
[[nodiscard]] inline std::optional<PayloadT> parsePayload(
    std::span<const std::byte> datagram,
    const PacketHeader& header) noexcept
{
    if (header.payloadSize != sizeof(PayloadT)) {
        return std::nullopt;
    }
    if (datagram.size() < sizeof(PacketHeader) + sizeof(PayloadT)) {
        return std::nullopt;
    }

    PayloadT payload{};
    std::memcpy(&payload, datagram.data() + sizeof(PacketHeader), sizeof(PayloadT));
    return payload;
}

[[nodiscard]] constexpr std::array<uint8_t, 32> computeAuthChallengeResponse(
    std::span<const uint8_t, 16> challengeNonce,
    uint64_t serverTimestampMs,
    std::span<const uint8_t, 32> moduleDigest,
    std::span<const uint8_t> sessionKey) noexcept
{
    std::array<uint8_t, 16 + 8 + 32> msg{};
    for (std::size_t i = 0; i < 16; ++i) {
        msg[i] = challengeNonce[i];
    }
    for (std::size_t i = 0; i < 8; ++i) {
        msg[16 + i] = static_cast<uint8_t>((serverTimestampMs >> (i * 8)) & 0xFFU);
    }
    for (std::size_t i = 0; i < 32; ++i) {
        msg[24 + i] = moduleDigest[i];
    }
    return crypto::hmacSha256(sessionKey, msg);
}

[[nodiscard]] constexpr std::array<uint8_t, 32> computeDynamicSessionHash(
    uint64_t timestampUtcMs,
    uint64_t sessionNonce,
    uint32_t clientBuildId,
    std::span<const uint8_t, 32> moduleDigest,
    std::span<const uint8_t> hmacKey) noexcept
{
    std::array<uint8_t, 8 + 8 + 4 + 32> msg{};
    for (std::size_t i = 0; i < 8; ++i) {
        msg[i]     = static_cast<uint8_t>((timestampUtcMs >> (i * 8)) & 0xFFU);
        msg[8 + i] = static_cast<uint8_t>((sessionNonce >> (i * 8)) & 0xFFU);
    }
    for (std::size_t i = 0; i < 4; ++i) {
        msg[16 + i] = static_cast<uint8_t>((clientBuildId >> (i * 8)) & 0xFFU);
    }
    for (std::size_t i = 0; i < 32; ++i) {
        msg[20 + i] = moduleDigest[i];
    }
    return crypto::hmacSha256(hmacKey, msg);
}

[[nodiscard]] constexpr std::array<uint8_t, 32> computeHeartbeatResponse(
    uint64_t sessionSalt,
    uint64_t challengeNonce,
    uint64_t clientTimeMs,
    std::span<const uint8_t> hmacKey) noexcept
{
    std::array<uint8_t, 24> msg{};
    for (std::size_t i = 0; i < 8; ++i) {
        msg[i]      = static_cast<uint8_t>((sessionSalt >> (i * 8)) & 0xFFU);
        msg[8 + i]  = static_cast<uint8_t>((challengeNonce >> (i * 8)) & 0xFFU);
        msg[16 + i] = static_cast<uint8_t>((clientTimeMs >> (i * 8)) & 0xFFU);
    }
    return crypto::hmacSha256(hmacKey, msg);
}

[[nodiscard]] constexpr uint16_t quantizeYaw(float yawDegrees) noexcept {
    float wrapped = yawDegrees - 360.0f * static_cast<float>(static_cast<int32_t>(yawDegrees / 360.0f));
    if (wrapped < 0.0f) {
        wrapped += 360.0f;
    }
    return static_cast<uint16_t>((wrapped / 360.0f) * 65535.0f + 0.5f);
}

[[nodiscard]] constexpr float dequantizeYaw(uint16_t q) noexcept {
    return (static_cast<float>(q) / 65535.0f) * 360.0f;
}

[[nodiscard]] constexpr uint16_t quantizePitch(float pitchDegrees) noexcept {
    if (pitchDegrees > 90.0f)  pitchDegrees = 90.0f;
    if (pitchDegrees < -90.0f) pitchDegrees = -90.0f;
    return static_cast<uint16_t>(((pitchDegrees + 90.0f) / 180.0f) * 65535.0f + 0.5f);
}

[[nodiscard]] constexpr float dequantizePitch(uint16_t q) noexcept {
    return (static_cast<float>(q) / 65535.0f) * 180.0f - 90.0f;
}

[[nodiscard]] constexpr Vec3i16 quantizeVelocity(float vx, float vy, float vz) noexcept {
    auto clampI16 = [](float v) noexcept -> int16_t {
        if (v > 32767.0f)  return 32767;
        if (v < -32767.0f) return -32767;
        return static_cast<int16_t>(v);
    };
    return Vec3i16{clampI16(vx), clampI16(vy), clampI16(vz)};
}

inline constexpr float kCmToMeters = 0.01f;
inline constexpr float kMetersToCm = 100.0f;

[[nodiscard]] constexpr float cmToMeters(float cm) noexcept {
    return cm * kCmToMeters;
}

[[nodiscard]] constexpr float metersToCm(float meters) noexcept {
    return meters * kMetersToCm;
}

} // namespace chernobyl::net

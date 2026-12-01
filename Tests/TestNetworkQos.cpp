#include "TestHarness.hpp"
#include "MasterServerPackets.hpp"
#include "NetcodeQos.hpp"
#include "NetworkPackets.hpp"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <span>

using namespace chornobyl::net;
using namespace chornobyl::master;

// ---------------------------------------------------------------------------
// Compile-Time Layout Audit for the v3 Netcode QoS wire surface
// ---------------------------------------------------------------------------
static_assert(sizeof(S2C_DisconnectPacket) == 4 && alignof(S2C_DisconnectPacket) == 1);
static_assert(sizeof(C2S_NetworkPingPacket) == 12);
static_assert(sizeof(S2C_NetworkPongPacket) == 24);
static_assert(sizeof(C2S_ClientAckPacket) == 12);
static_assert(sizeof(S2C_NetStatsPacket) == 24);
static_assert(sizeof(S2C_PlayerStateBatchHeader) == 16);
static_assert(sizeof(ServerRegisterReqPacket) == 92);
static_assert(kMaxStateBatchDatagramBytes <= kMaxPacketBytes);

int main() {
    // -----------------------------------------------------------------------
    // SequenceWindow: ordering, duplicates, replay, bounded reordering
    // -----------------------------------------------------------------------
    {
        SequenceWindow window;
        CH_EXPECT_TRUE(window.accept(10));
        CH_EXPECT_TRUE(window.accept(11));
        CH_EXPECT_FALSE(window.accept(11)); // duplicate
        CH_EXPECT_TRUE(window.accept(12));
        CH_EXPECT_FALSE(window.accept(12)); // replay

        CH_EXPECT_TRUE(window.accept(100));  // large forward jump
        CH_EXPECT_FALSE(window.accept(100)); // duplicate
        CH_EXPECT_TRUE(window.accept(99));   // reordered within window
        CH_EXPECT_FALSE(window.accept(99));  // duplicate
        CH_EXPECT_FALSE(window.accept(10));  // older than 64-entry window

        window.reset();
        CH_EXPECT_TRUE(window.accept(0));
        CH_EXPECT_FALSE(window.accept(0));
    }

    // -----------------------------------------------------------------------
    // SequenceWindow: 32-bit serial-number wraparound (RFC 1982)
    // -----------------------------------------------------------------------
    {
        SequenceWindow wrap;
        CH_EXPECT_TRUE(wrap.accept(0xFFFFFFFEu));
        CH_EXPECT_TRUE(wrap.accept(0xFFFFFFFFu));
        CH_EXPECT_TRUE(wrap.accept(0u)); // Newer across the wrap boundary
        CH_EXPECT_TRUE(wrap.accept(1u));
        CH_EXPECT_FALSE(wrap.accept(1u));
        CH_EXPECT_FALSE(wrap.accept(0xFFFFFF00u)); // Too far behind
    }

    // -----------------------------------------------------------------------
    // TokenBucket: burst, refill, and permissive default
    // -----------------------------------------------------------------------
    {
        TokenBucket unlimited;
        CH_EXPECT_TRUE(unlimited.tryConsume(1000, 1000.0f)); // unconfigured == unlimited

        TokenBucket bucket;
        bucket.configure(10.0f, 2.0f);
        CH_EXPECT_TRUE(bucket.tryConsume(1000));  // burst token 1
        CH_EXPECT_TRUE(bucket.tryConsume(1000));  // burst token 2
        CH_EXPECT_FALSE(bucket.tryConsume(1000)); // exhausted
        CH_EXPECT_TRUE(bucket.tryConsume(1100));  // +1 token after 100ms
        CH_EXPECT_FALSE(bucket.tryConsume(1100));

        bucket.configure(0.0f, 1.0f); // zero rate => disabled/unlimited
        CH_EXPECT_TRUE(bucket.tryConsume(1200, 50.0f));
    }

    // -----------------------------------------------------------------------
    // RttEstimator: RFC 6298 smoothing, jitter and loss accounting
    // -----------------------------------------------------------------------
    {
        RttEstimator estimator;
        estimator.onSample(100.0f);
        CH_EXPECT_NEAR(estimator.srttMs(), 100.0, 0.01);
        CH_EXPECT_NEAR(estimator.jitterMs(), 0.0, 0.01); // no artificial RTT/2 seed

        estimator.onSample(120.0f);
        CH_EXPECT_NEAR(estimator.srttMs(), 102.5, 0.01);  // 0.875*100 + 0.125*120
        CH_EXPECT_NEAR(estimator.jitterMs(), 5.0, 0.01);  // 0.75*0 + 0.25*|100-120|

        estimator.onSample(-5.0f);
        CH_EXPECT_TRUE(estimator.srttMs() <= 102.5); // clamped, never negative

        for (int i = 0; i < 4; ++i) estimator.recordSent();
        for (int i = 0; i < 3; ++i) estimator.recordReceived();
        CH_EXPECT_EQ(estimator.lossPermille(), static_cast<uint16_t>(250));

        estimator.reset();
        CH_EXPECT_FALSE(estimator.hasSample());
        CH_EXPECT_EQ(estimator.lossPermille(), static_cast<uint16_t>(0));
    }

    // -----------------------------------------------------------------------
    // Interest management: distance tiers and priority selection
    // -----------------------------------------------------------------------
    {
        CH_EXPECT_NEAR(interestGainPerSecSq(2000.0f * 2000.0f), kPriorityGainNearPerSec, 0.01);
        CH_EXPECT_NEAR(interestGainPerSecSq(5000.0f * 5000.0f), kPriorityGainMidPerSec, 0.01);
        CH_EXPECT_NEAR(interestGainPerSecSq(100000.0f * 100000.0f), kPriorityGainFarPerSec, 0.01);
        CH_EXPECT_EQ(interestGainPerSecSq(300000.0f * 300000.0f), 0.0f);

        PrioritySelection selection(3);
        selection.insert(1, 1.0f);
        selection.insert(2, 3.0f);
        selection.insert(3, 2.0f);
        selection.insert(4, 0.5f); // cannot beat the current minimum
        CH_EXPECT_EQ(selection.size(), static_cast<std::size_t>(3));
        CH_EXPECT_EQ(selection.playerIdAt(0), static_cast<uint16_t>(2));
        CH_EXPECT_EQ(selection.playerIdAt(1), static_cast<uint16_t>(3));

        selection.insert(5, 4.0f); // evicts lowest-priority entry
        CH_EXPECT_EQ(selection.size(), static_cast<std::size_t>(3));
        CH_EXPECT_EQ(selection.playerIdAt(0), static_cast<uint16_t>(5));
        CH_EXPECT_EQ(selection.playerIdAt(2), static_cast<uint16_t>(3));
    }

    // -----------------------------------------------------------------------
    // Contention fairness: with more near targets than batch slots, resetting
    // shipped priorities must rotate every target in within a few ticks.
    // (Regression test for the near-tier priority starvation defect.)
    // -----------------------------------------------------------------------
    {
        constexpr std::size_t kTargets = 30;
        constexpr std::size_t kCapacity = 24;
        std::array<float, kTargets> priority{};
        std::array<int, kTargets> shipped{};

        for (int tick = 0; tick < 4; ++tick) {
            PrioritySelection selection(kCapacity);
            for (std::size_t id = 0; id < kTargets; ++id) {
                priority[id] = std::min(priority[id] + 2.0f, kPriorityMaxAccum); // near tier @60Hz
                if (priority[id] >= kPriorityThreshold) {
                    selection.insert(static_cast<uint16_t>(id), priority[id]);
                }
            }
            for (std::size_t i = 0; i < selection.size(); ++i) {
                priority[selection.playerIdAt(i)] = 0.0f; // shipped entries reset
                ++shipped[selection.playerIdAt(i)];
            }
        }

        int minShips = shipped[0];
        int maxShips = shipped[0];
        for (std::size_t id = 0; id < kTargets; ++id) {
            CH_EXPECT_TRUE(shipped[id] >= 1); // nobody invisible under contention
            minShips = std::min(minShips, shipped[id]);
            maxShips = std::max(maxShips, shipped[id]);
        }
        CH_EXPECT_TRUE((maxShips - minShips) <= 2); // bounded fairness skew
    }

    // -----------------------------------------------------------------------
    // Variable-length state batch round-trip + malformed input rejection
    // -----------------------------------------------------------------------
    {
        std::array<std::byte, kMaxPacketBytes> buffer{};
        std::array<S2C_PlayerStatePacket, 3> entries{};
        entries[0].playerId = 7;
        entries[0].health   = 90;
        entries[0].position = Vec3f{100.0f, 200.0f, 30.0f};
        entries[1].playerId = 8;
        entries[1].health   = 45;
        entries[2].playerId = 9;
        entries[2].stanceFlags = FLAG_CROUCHING;

        const std::size_t bytes = serializePlayerStateBatch(
            buffer, 1, 123456, 42, 7,
            std::span<const S2C_PlayerStatePacket>(entries.data(), entries.size()));
        CH_EXPECT_EQ(bytes, sizeof(PacketHeader) + sizeof(S2C_PlayerStateBatchHeader)
                                 + 3 * sizeof(S2C_PlayerStatePacket));

        const auto header = parseHeader(std::span<const std::byte>(buffer.data(), bytes));
        CH_EXPECT_TRUE(header.has_value());
        if (header.has_value()) {
            CH_EXPECT_EQ(static_cast<uint8_t>(header->type),
                         static_cast<uint8_t>(PacketType::S2C_PlayerStateBatch));

            const auto parsed = parsePlayerStateBatch(
                std::span<const std::byte>(buffer.data(), bytes), *header);
            CH_EXPECT_TRUE(parsed.has_value());
            if (parsed.has_value()) {
                CH_EXPECT_EQ(parsed->header.snapshotSeq, static_cast<uint32_t>(42));
                CH_EXPECT_EQ(parsed->header.observerId, static_cast<uint16_t>(7));
                CH_EXPECT_EQ(parsed->header.entryCount, static_cast<uint16_t>(3));

                std::array<S2C_PlayerStatePacket, kSnapshotBatchMaxEntries> extracted{};
                const std::size_t count = extractPlayerStateBatchEntries(*parsed, extracted);
                CH_EXPECT_EQ(count, static_cast<std::size_t>(3));
                CH_EXPECT_EQ(extracted[0].playerId, static_cast<uint16_t>(7));
                CH_EXPECT_EQ(extracted[0].health, static_cast<uint8_t>(90));
                CH_EXPECT_NEAR(extracted[0].position.y, 200.0, 0.001);
                CH_EXPECT_EQ(extracted[2].stanceFlags, static_cast<uint16_t>(FLAG_CROUCHING));
            }
        }

        // Corrupt entryCount inside the batch header => parser rejects.
        auto malformed = buffer;
        const std::size_t entryCountOffset = sizeof(PacketHeader) + 4 + 8 + 2;
        malformed[entryCountOffset]      = std::byte{0xFF};
        malformed[entryCountOffset + 1]  = std::byte{0x00};
        if (const auto mh = parseHeader(std::span<const std::byte>(malformed.data(), bytes))) {
            CH_EXPECT_FALSE(parsePlayerStateBatch(
                std::span<const std::byte>(malformed.data(), bytes), *mh).has_value());
        } else {
            CH_EXPECT_TRUE(false);
        }

        // Truncated datagram is rejected.
        if (const auto th = parseHeader(std::span<const std::byte>(buffer.data(), bytes - 1))) {
            CH_EXPECT_FALSE(parsePlayerStateBatch(
                std::span<const std::byte>(buffer.data(), bytes - 1), *th).has_value());
        } else {
            CH_EXPECT_TRUE(true); // parseHeader may reject outright
        }

        // Oversized batch is clamped by the serializer.
        std::array<S2C_PlayerStatePacket, kSnapshotBatchMaxEntries + 8> tooMany{};
        const std::size_t clamped = serializePlayerStateBatch(
            buffer, 2, 1, 43, 7,
            std::span<const S2C_PlayerStatePacket>(tooMany.data(), tooMany.size()));
        CH_EXPECT_EQ(clamped, sizeof(PacketHeader) + sizeof(S2C_PlayerStateBatchHeader)
                                  + kSnapshotBatchMaxEntries * sizeof(S2C_PlayerStatePacket));
    }

    // -----------------------------------------------------------------------
    // Master registration HMAC proof (tamper detection)
    // -----------------------------------------------------------------------
    {
        std::array<uint8_t, 32> key{};
        key.fill(0x55);

        std::array<char, 32> name{};
        std::snprintf(name.data(), name.size(), "Pripyat_Node_01");

        constexpr uint64_t kNonce = 0x1122334455667788ULL;

        const auto proof = computeServerRegistrationProof(
            name, 7777, MapCropZone::Pripyat, 100, 42, MatchState::Lobby, 16.66f,
            kNonce, 1700000000000ULL, key);
        const auto proofAgain = computeServerRegistrationProof(
            name, 7777, MapCropZone::Pripyat, 100, 42, MatchState::Lobby, 16.66f,
            kNonce, 1700000000000ULL, key);
        CH_EXPECT_TRUE(chornobyl::crypto::constantTimeEqual(proof, proofAgain));

        const auto proofOtherPort = computeServerRegistrationProof(
            name, 7778, MapCropZone::Pripyat, 100, 42, MatchState::Lobby, 16.66f,
            kNonce, 1700000000000ULL, key);
        CH_EXPECT_FALSE(chornobyl::crypto::constantTimeEqual(proof, proofOtherPort));

        const auto proofOtherPlayers = computeServerRegistrationProof(
            name, 7777, MapCropZone::Pripyat, 100, 43, MatchState::Lobby, 16.66f,
            kNonce, 1700000000000ULL, key);
        CH_EXPECT_FALSE(chornobyl::crypto::constantTimeEqual(proof, proofOtherPlayers));

        const auto proofOtherTime = computeServerRegistrationProof(
            name, 7777, MapCropZone::Pripyat, 100, 42, MatchState::Lobby, 16.66f,
            kNonce, 1700000000001ULL, key);
        CH_EXPECT_FALSE(chornobyl::crypto::constantTimeEqual(proof, proofOtherTime));

        const auto proofOtherNonce = computeServerRegistrationProof(
            name, 7777, MapCropZone::Pripyat, 100, 42, MatchState::Lobby, 16.66f,
            kNonce + 1, 1700000000000ULL, key);
        CH_EXPECT_FALSE(chornobyl::crypto::constantTimeEqual(proof, proofOtherNonce));

        // A full 32-byte, non-NUL-terminated name must still produce a stable proof
        // (the master verifies the raw bytes and never rewrites the field).
        std::array<char, 32> fullName{};
        fullName.fill('A');
        const auto fullNameProof1 = computeServerRegistrationProof(
            fullName, 7777, MapCropZone::Pripyat, 100, 42, MatchState::Lobby, 16.66f,
            kNonce, 1700000000000ULL, key);
        const auto fullNameProof2 = computeServerRegistrationProof(
            fullName, 7777, MapCropZone::Pripyat, 100, 42, MatchState::Lobby, 16.66f,
            kNonce, 1700000000000ULL, key);
        CH_EXPECT_TRUE(chornobyl::crypto::constantTimeEqual(fullNameProof1, fullNameProof2));

        auto badKey = key;
        badKey[0] ^= 0x01;
        const auto proofBadKey = computeServerRegistrationProof(
            name, 7777, MapCropZone::Pripyat, 100, 42, MatchState::Lobby, 16.66f,
            kNonce, 1700000000000ULL, badKey);
        CH_EXPECT_FALSE(chornobyl::crypto::constantTimeEqual(proof, proofBadKey));

        // Registration payload round-trip with the new signed fields.
        std::array<std::byte, kMaxPacketBytes> buffer{};
        ServerRegisterReqPacket reg{};
        reg.gamePort          = 7777;
        reg.zone              = MapCropZone::Pripyat;
        reg.maxPlayers        = 100;
        reg.currentPlayers    = 42;
        reg.matchState        = MatchState::Lobby;
        reg.avgTickMs         = 16.66f;
        reg.registrationNonce = kNonce;
        reg.timestampUtcMs    = 1700000000000ULL;
        reg.authDigest        = proof;
        std::memcpy(reg.serverName.data(), name.data(), name.size());

        const std::size_t n = serializeMasterPacket(
            buffer, MasterPacketType::ServerRegisterRequest, 1, 1000, reg);
        const auto hdr = parseMasterHeader(std::span<const std::byte>(buffer.data(), n));
        CH_EXPECT_TRUE(hdr.has_value());
        if (hdr.has_value()) {
            const auto parsed = parseMasterPayload<ServerRegisterReqPacket>(
                std::span<const std::byte>(buffer.data(), n), *hdr);
            CH_EXPECT_TRUE(parsed.has_value());
            if (parsed.has_value()) {
                CH_EXPECT_EQ(parsed->timestampUtcMs, 1700000000000ULL);
                CH_EXPECT_TRUE(chornobyl::crypto::constantTimeEqual(parsed->authDigest, proof));
            }
        }
    }

    CH_TEST_SUMMARY("TestNetworkQos");
}

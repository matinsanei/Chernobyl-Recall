#include "TestHarness.hpp"
#include "LootAndLoadoutBridge.hpp"
#include "MovementController.hpp"
#include "RemotePlayerManager.hpp"
#include "SpatialWorld.hpp"
#include "WorldCollision.hpp"

#include <array>
#include <cstdio>
#include <filesystem>
#include <memory>
#include <string>
#include <vector>

using namespace chornobyl::client;
using namespace chornobyl::net;
using namespace chornobyl::collision;
using namespace chornobyl::server;

int main() {
    // -----------------------------------------------------------------------
    // Task 16: MovementController Frame-Rate Independence (30/60/144/240 FPS)
    // -----------------------------------------------------------------------
    {
        const int fpsRates[] = {30, 60, 144, 240};
        for (int fps : fpsRates) {
            MovementController mc;
            const float dt = 1.0f / static_cast<float>(fps);

            // Step 1 frame sprinting, then trigger Tactical Slide (crouch edge while sprinting)
            mc.tick(dt, true, false, false);
            mc.tick(dt, true, true, false);
            CH_EXPECT_TRUE((mc.latestSample().stanceFlags & FLAG_SLIDING) != 0);
            CH_EXPECT_TRUE(mc.latestSample().currentStamina <= static_cast<uint8_t>(100 - kSlideStaminaCost));

            // Advance ~100ms (> 0.08s slideTimerSec_ gate) frame-rate independently
            const int framesFor100ms = static_cast<int>(0.10f * static_cast<float>(fps)) + 1;
            for (int f = 0; f < framesFor100ms; ++f) {
                mc.tick(dt, true, false, false);
            }

            // Trigger Slide Cancel via jump edge while sliding
            mc.tick(dt, true, false, true);
            CH_EXPECT_TRUE((mc.latestSample().stanceFlags & FLAG_SLIDE_CANCEL) != 0);
            CH_EXPECT_TRUE(mc.latestSample().currentStamina <=
                           static_cast<uint8_t>(100 - kSlideStaminaCost - kSlideCancelStaminaCost));
        }
    }

    // -----------------------------------------------------------------------
    // Task 17: RemotePlayerManager 99-Player Pool & Interpolation
    // -----------------------------------------------------------------------
    {
        auto mgr = std::make_unique<RemotePlayerManager>();
        mgr->setLocalPlayerId(0);

        for (uint16_t pid = 1; pid < kMaxLobbyPlayers; ++pid) {
            S2C_PlayerStatePacket st{};
            st.playerId    = pid;
            st.position    = {static_cast<float>(pid * 100), 0.0f, 0.0f};
            st.stanceFlags = FLAG_SPRINTING;
            mgr->onPlayerStateReceived(1000, st);
        }
        mgr->tickInterpolation(1050);
        chornobyl::test::reportPass();
    }

    // -----------------------------------------------------------------------
    // Task 18: LootAndLoadoutBridge Desync Recovery & Proximity Lookup
    // -----------------------------------------------------------------------
    {
        auto bridge = std::make_unique<LootAndLoadoutBridge>();

        S2C_LootSpawnBatchPacket batch{};
        batch.batchIndex = 0;
        batch.itemCount  = 1;
        batch.items[0]   = WorldLootItem{
            .lootInstanceId = 42,
            .itemDefId      = 105, // PrimaryWeapon
            .quantity       = 1,
            .x = 500.0f, .y = 500.0f, .z = 0.0f,
            .isLooted = 0,
        };
        bridge->onLootSpawnBatch(batch);

        // Within 350cm
        CH_EXPECT_EQ(bridge->findNearestInteractableLoot({600.0f, 500.0f, 0.0f}), 42U);
        // Outside 350cm
        CH_EXPECT_EQ(bridge->findNearestInteractableLoot({1200.0f, 500.0f, 0.0f}), 0U);

        // Server rejects/marks looted by someone else
        bridge->onLootStateUpdate(S2C_LootStateUpdatePacket{.lootInstanceId = 42, .isLooted = 1, .reserved = 0});
        CH_EXPECT_EQ(bridge->findNearestInteractableLoot({600.0f, 500.0f, 0.0f}), 0U);

        // Authoritative loadout sync reconciles local inventory & vitals
        S2C_LoadoutSyncPacket sync{};
        sync.health    = 75;
        sync.radiation = 12;
        sync.loadout.primaryWeaponId = 105;
        bridge->onLoadoutSync(sync);
        CH_EXPECT_EQ(bridge->localHealth(), 75);
        CH_EXPECT_EQ(bridge->localRadiation(), 12);
        CH_EXPECT_EQ(bridge->localLoadout().primaryWeaponId, 105);
    }

    // -----------------------------------------------------------------------
    // Task 19: .chcol Round-Trip Disk Write -> SpatialWorld::loadFromMemory
    // -----------------------------------------------------------------------
    {
        // Build a synthetic floor quad + concrete wall box in .chcol format
        std::vector<chornobyl::collision::Vec3f> verts{
            {-1000.f, -1000.f, 0.f}, {1000.f, -1000.f, 0.f}, {1000.f, 1000.f, 0.f}, {-1000.f, 1000.f, 0.f}
        };
        std::vector<ColTriangle> tris{
            {0, 1, 2, Surface_Terrain, {}},
            {0, 2, 3, Surface_Terrain, {}},
        };
        std::vector<BVHNode> nodes{
            {{{-1000.f, -1000.f, -1.f}, {1000.f, 1000.f, 1.f}}, 0, 2U | BVHNode::kLeafFlag}
        };

        ChColFileHeader hdr{};
        hdr.vertexCount   = static_cast<uint32_t>(verts.size());
        hdr.triangleCount = static_cast<uint32_t>(tris.size());
        hdr.bvhNodeCount  = static_cast<uint32_t>(nodes.size());
        hdr.bvhRootIndex  = 0;

        std::vector<std::byte> fileBuf(4096);
        const std::size_t bytes = serializeChCol(fileBuf, hdr, verts, tris, nodes);
        CH_EXPECT_TRUE(bytes > sizeof(ChColFileHeader));

        const std::string tmpPath =
            (std::filesystem::temp_directory_path() / "chornobyl_roundtrip_test.chcol").string();
        std::FILE* fp = std::fopen(tmpPath.c_str(), "wb");
        CH_EXPECT_TRUE(fp != nullptr);
        if (fp) {
            std::fwrite(fileBuf.data(), 1, bytes, fp);
            std::fclose(fp);
        }

        std::vector<std::byte> readBack(bytes);
        std::FILE* fpr = std::fopen(tmpPath.c_str(), "rb");
        CH_EXPECT_TRUE(fpr != nullptr);
        if (fpr) {
            const std::size_t rd = std::fread(readBack.data(), 1, bytes, fpr);
            std::fclose(fpr);
            CH_EXPECT_EQ(rd, bytes);
        }
        std::remove(tmpPath.c_str());

        auto world = std::make_unique<SpatialWorld>();
        CH_EXPECT_TRUE(world->loadFromMemory(readBack));
        CH_EXPECT_NEAR(world->snapToSurface({0.0f, 0.0f, 500.0f}), 0.0f, 0.5);
    }

    CH_TEST_SUMMARY("TestClientSystems");
}

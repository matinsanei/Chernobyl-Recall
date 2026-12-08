#include "TestHarness.hpp"
#include "LagCompensator.hpp"
#include "SpatialWorld.hpp"

#include <array>
#include <chrono>
#include <cmath>
#include <memory>

using namespace chernobyl::server;
using namespace chernobyl::collision;
using namespace chernobyl::net;

int main() {
    // -----------------------------------------------------------------------
    // Task 7: BVH Raycaster Edge Cases & O(log N) Performance
    // -----------------------------------------------------------------------
    {
        auto worldPtr = std::make_unique<SpatialWorld>();
        SpatialWorld& world = *worldPtr;
        world.generateTestArena();
        CH_EXPECT_TRUE(world.isLoaded());

        // 1. Axis-parallel ray (+X, +Y, -Z) where two components of dir are 0 (invDir = Inf)
        {
            const auto hitX = world.raycastWorld({1500.0f, 3750.0f, 150.0f}, {1.0f, 0.0f, 0.0f}, 5000.0f);
            CH_EXPECT_TRUE(hitX.has_value());
            const auto hitZ = world.raycastWorld({-15000.0f, 0.0f, 500.0f}, {0.0f, 0.0f, -1.0f}, 2000.0f);
            CH_EXPECT_TRUE(hitZ.has_value());
            if (hitZ.has_value()) {
                CH_EXPECT_NEAR(hitZ->hitPoint.z, 0.0f, 0.5);
            }
        }

        // 2. Zero-length / zero-direction ray (must not crash or NaN)
        {
            const auto hitZero = world.raycastWorld({0.0f, 0.0f, 100.0f}, {0.0f, 0.0f, 0.0f}, 1000.0f);
            CH_EXPECT_FALSE(hitZero.has_value());
            const auto hitMaxZero = world.raycastWorld({0.0f, 0.0f, 100.0f}, {1.0f, 0.0f, 0.0f}, 0.0f);
            CH_EXPECT_FALSE(hitMaxZero.has_value());
        }

        // 3. Origin inside AABB (inside Apartment Block A: X=[2000,4000], Y=[3000,4500], Z=[0,2400])
        {
            const auto hitInside = world.raycastWorld({3000.0f, 3750.0f, 150.0f}, {1.0f, 0.0f, 0.0f}, 5000.0f);
            CH_EXPECT_TRUE(hitInside.has_value());
        }

        // 4. Dense Pripyat benchmark (40,000+ triangles) < 0.05 ms (50 us) per raycast
        world.generatePripyatBenchmarkMesh(40000);
        CH_EXPECT_TRUE(world.triangleCount() >= 20000);

        constexpr uint32_t kRays = 5000;
        const auto t0 = std::chrono::steady_clock::now();
        uint32_t hits = 0;
        for (uint32_t i = 0; i < kRays; ++i) {
            const float ang = static_cast<float>(i) * 0.0174532925f;
            const chernobyl::collision::Vec3f orig{-20000.0f + static_cast<float>((i % 100) * 400), 0.0f, 200.0f};
            const chernobyl::collision::Vec3f dir{std::cos(ang), std::sin(ang), -0.02f};
            if (world.raycastWorld(orig, dir, 50000.0f).has_value()) {
                ++hits;
            }
        }
        const auto t1 = std::chrono::steady_clock::now();
        const double usPerRay = std::chrono::duration<double, std::micro>(t1 - t0).count() / kRays;
        std::printf("[TestSpatialAndLag] BVH %u tris: %.2f us/ray (hits=%u)\n",
                    world.triangleCount(), usPerRay, hits);
        CH_EXPECT_TRUE(usPerRay < 50.0);
    }

    // -----------------------------------------------------------------------
    // Task 8: Stance-Aware 250ms Lag Compensator Timeline Verification
    // -----------------------------------------------------------------------
    {
        auto lagPtr = std::make_unique<LagCompensator>();
        LagCompensator& lag = *lagPtr;

        // Simulate 60Hz ticks over 500ms (t=1000..1500ms)
        for (uint64_t t = 1000; t <= 1500; t += 16) {
            std::array<PlayerHitboxSnapshot, kMaxLobbyPlayers> snap{};
            const float progress = static_cast<float>(t - 1000) / 500.0f;
            uint16_t stance = FLAG_NONE; // Standing (180cm)
            if (t >= 1150 && t < 1300) stance = FLAG_CROUCHING; // 120cm
            if (t >= 1300) stance = FLAG_SLIDING;               // 85cm

            snap[2] = PlayerHitboxSnapshot{
                .active      = true,
                .position    = {progress * 1000.0f, 0.0f, 0.0f},
                .stanceFlags = stance,
            };
            lag.recordSnapshot(t, snap);
        }

        chernobyl::net::Vec3f pos{};
        float h = 0.0f;

        // 0ms RTT (t=1500 -> X=1000, sliding 85cm)
        CH_EXPECT_TRUE(lag.getRewoundPlayerPose(2, 1500, 1500, pos, h));
        CH_EXPECT_NEAR(pos.x, 960.0f, 50.0);
        CH_EXPECT_NEAR(h, kSlidingCapsuleHeightCm, 1.0);

        // 60ms RTT (t=1440 -> sliding)
        CH_EXPECT_TRUE(lag.getRewoundPlayerPose(2, 1500, 1440, pos, h));
        CH_EXPECT_NEAR(h, kSlidingCapsuleHeightCm, 1.0);

        // 250ms RTT (t=1250 -> crouching 120cm, X~500)
        CH_EXPECT_TRUE(lag.getRewoundPlayerPose(2, 1500, 1250, pos, h));
        CH_EXPECT_NEAR(pos.x, 500.0f, 35.0);
        CH_EXPECT_NEAR(h, kCrouchingCapsuleHeightCm, 1.0);

        // >250ms abuse attempt (client claims t=1050 at serverNow=1500 -> clamped to 1250ms!)
        chernobyl::net::Vec3f clampedPos{};
        float clampedH = 0.0f;
        CH_EXPECT_TRUE(lag.getRewoundPlayerPose(2, 1500, 1050, clampedPos, clampedH));
        CH_EXPECT_NEAR(clampedPos.x, pos.x, 1.0);
        CH_EXPECT_NEAR(clampedH, h, 1.0);
    }

    CH_TEST_SUMMARY("TestSpatialAndLag");
}

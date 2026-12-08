#include "TestHarness.hpp"
#include "GameTypes.hpp"
#include "NetworkPackets.hpp"

#include <cmath>

using namespace chernobyl::net;

int main() {
    // 1. Extreme map coordinate precision (+/- 500,000 UE units) -> error < 0.5 cm
    constexpr float kExtremes[] = {-500000.0f, -250000.5f, 0.0f, 123456.25f, 500000.0f};
    for (float x : kExtremes) {
        for (float y : kExtremes) {
            const Vec3f pos{x, y, 1620.0f};
            // Verify float32 ULP at 500,000cm is well below 0.5 cm
            const float nextVal = std::nextafter(x, x + 1.0f);
            const float ulpErr  = std::abs(nextVal - x);
            CH_EXPECT_TRUE(ulpErr < 0.5f);
            CH_EXPECT_EQ(pos.x, x);
        }
    }

    // 2. Yaw quantization precision (0..360 deg, error < 0.01 deg)
    for (int deg = -720; deg <= 720; deg += 15) {
        const float raw = static_cast<float>(deg) + 0.37f;
        const uint16_t q = quantizeYaw(raw);
        const float dq = dequantizeYaw(q);
        float expected = std::fmod(raw, 360.0f);
        if (expected < 0.0f) expected += 360.0f;
        float diff = std::abs(dq - expected);
        if (diff > 180.0f) diff = 360.0f - diff;
        CH_EXPECT_TRUE(diff < 0.01f);
    }

    // 3. Pitch quantization precision (clamped to [-90, +90], error < 0.005 deg)
    for (int p = -120; p <= 120; p += 10) {
        const float raw = static_cast<float>(p) + 0.25f;
        const uint16_t q = quantizePitch(raw);
        const float dq = dequantizePitch(q);
        const float clamped = (raw > 90.0f) ? 90.0f : ((raw < -90.0f) ? -90.0f : raw);
        CH_EXPECT_NEAR(dq, clamped, 0.005);
    }

    // 4. Velocity quantization clamping & precision
    const Vec3i16 vel = quantizeVelocity(1800.4f, -50000.0f, 50000.0f);
    CH_EXPECT_EQ(vel.vx, 1800);
    CH_EXPECT_EQ(vel.vy, -32767);
    CH_EXPECT_EQ(vel.vz, 32767);

    // 5. ItemCategory classification boundaries
    CH_EXPECT_EQ(classifyItemDef(100), ItemCategory::PrimaryWeapon);
    CH_EXPECT_EQ(classifyItemDef(201), ItemCategory::SecondaryWeapon);
    CH_EXPECT_EQ(classifyItemDef(305), ItemCategory::Armor);
    CH_EXPECT_EQ(classifyItemDef(410), ItemCategory::Helmet);
    CH_EXPECT_EQ(classifyItemDef(550), ItemCategory::Artifact);
    CH_EXPECT_EQ(classifyItemDef(610), ItemCategory::Medkit);
    CH_EXPECT_EQ(classifyItemDef(660), ItemCategory::Bandage);
    CH_EXPECT_EQ(classifyItemDef(710), ItemCategory::PrimaryAmmo);
    CH_EXPECT_EQ(classifyItemDef(760), ItemCategory::SecondaryAmmo);
    CH_EXPECT_EQ(classifyItemDef(999), ItemCategory::Unknown);

    CH_TEST_SUMMARY("TestGameTypes");
}

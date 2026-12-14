#include "NetworkPackets.hpp"
#include "UnitParity.hpp"
#include "TestHarness.hpp"

#include <limits>

namespace {

void testRotationAndVelocityQuantizationParity() {
    const uint16_t qYaw = chernobyl::net::quantizeYaw(180.0f);
    const float yaw = chernobyl::net::dequantizeYaw(qYaw);
    CH_EXPECT_NEAR(yaw, 180.0f, 0.1f);

    const uint16_t qPitch = chernobyl::net::quantizePitch(-45.0f);
    const float pitch = chernobyl::net::dequantizePitch(qPitch);
    CH_EXPECT_NEAR(pitch, -45.0f, 0.1f);

    const auto vel = chernobyl::net::quantizeVelocity(1450.0f, -600.0f, 0.0f);
    CH_EXPECT_EQ(vel.vx, static_cast<int16_t>(1450));
    CH_EXPECT_EQ(vel.vy, static_cast<int16_t>(-600));
    CH_EXPECT_EQ(vel.vz, static_cast<int16_t>(0));
}

void testWorldBoundsAndSanitizeMeters() {
    using namespace chernobyl::net;

    static_assert(kWorldMinMeters == -20000.0f);
    static_assert(kWorldMaxMeters == 20000.0f);
    static_assert(kAoiNearRadiusMeters == 25.0f);
    static_assert(kAoiMidRadiusMeters == 150.0f);
    static_assert(kAoiCullRadiusMeters == 2000.0f);
    static_assert(kMaxHorizontalSpeedMps == 18.0f);

    static_assert(sanitizeMeters(1234.5f) == 1234.5f);
    static_assert(sanitizeMeters(25000.0f) == 20000.0f);
    static_assert(sanitizeMeters(-25000.0f) == -20000.0f);
    static_assert(sanitizeMeters(std::numeric_limits<float>::quiet_NaN()) == 0.0f);
    static_assert(sanitizeMeters(std::numeric_limits<float>::infinity()) == 0.0f);
    static_assert(sanitizeMeters(-std::numeric_limits<float>::infinity()) == 0.0f);
    static_assert(noexcept(sanitizeMeters(0.0f)));
    static_assert(noexcept(clampWorldMeters(0.0f)));

    CH_EXPECT_EQ(clampWorldMeters(0.0f), 0.0f);
    CH_EXPECT_EQ(clampWorldMeters(20000.0f), 20000.0f);
    CH_EXPECT_EQ(clampWorldMeters(-20000.0f), -20000.0f);
    CH_EXPECT_EQ(clampWorldMeters(99999.0f), 20000.0f);
    CH_EXPECT_EQ(clampWorldMeters(-99999.0f), -20000.0f);
    CH_EXPECT_EQ(clampWorldMeters(std::numeric_limits<float>::quiet_NaN()), 0.0f);
    CH_EXPECT_EQ(clampWorldMeters(std::numeric_limits<float>::infinity()), 0.0f);

    constexpr Vec2f clamped2d = clampWorldMeters(Vec2f{25000.0f, -30000.0f});
    static_assert(clamped2d.x == 20000.0f && clamped2d.y == -20000.0f);
    CH_EXPECT_EQ(clamped2d.x, 20000.0f);
    CH_EXPECT_EQ(clamped2d.y, -20000.0f);

    const Vec3f clamped3d = clampWorldMeters(Vec3f{
        std::numeric_limits<float>::quiet_NaN(),
        1500.0f,
        -std::numeric_limits<float>::infinity(),
    });
    CH_EXPECT_EQ(clamped3d.x, 0.0f);
    CH_EXPECT_EQ(clamped3d.y, 1500.0f);
    CH_EXPECT_EQ(clamped3d.z, 0.0f);
}

void testIsWithinAoiMeters() {
    using namespace chernobyl::net;

    static_assert(isWithinAoiMeters(Vec3f{0.0f, 0.0f, 0.0f}, Vec3f{25.0f, 0.0f, 0.0f}, kAoiNearRadiusMeters));
    static_assert(!isWithinAoiMeters(Vec3f{0.0f, 0.0f, 0.0f}, Vec3f{25.1f, 0.0f, 0.0f}, kAoiNearRadiusMeters));
    static_assert(isWithinAoiMeters(Vec2f{100.0f, 100.0f}, Vec2f{100.0f, 250.0f}, kAoiMidRadiusMeters));
    static_assert(!isWithinAoiMeters(Vec2f{0.0f, 0.0f}, Vec2f{0.0f, 0.0f}, -1.0f));
    static_assert(!isWithinAoiMeters(
        Vec3f{std::numeric_limits<float>::quiet_NaN(), 0.0f, 0.0f},
        Vec3f{0.0f, 0.0f, 0.0f},
        kAoiCullRadiusMeters));

    CH_EXPECT_TRUE(isWithinAoiMeters(Vec3f{0.0f, 0.0f, 0.0f}, Vec3f{1000.0f, 1000.0f, 1000.0f}));
    CH_EXPECT_FALSE(isWithinAoiMeters(Vec3f{0.0f, 0.0f, 0.0f}, Vec3f{2001.0f, 0.0f, 0.0f}));
    CH_EXPECT_FALSE(isWithinAoiMeters(
        Vec2f{0.0f, 0.0f},
        Vec2f{10.0f, 10.0f},
        std::numeric_limits<float>::infinity()));
}

void testQuantizePitchAndVelocitySafeParity() {
    using namespace chernobyl::net;

    // Finite values match NetworkPackets.hpp quantizePitch / quantizeVelocity
    CH_EXPECT_EQ(quantizePitchSafe(-45.0f), quantizePitch(-45.0f));
    CH_EXPECT_EQ(quantizePitchSafe(120.0f), quantizePitch(90.0f));
    CH_EXPECT_EQ(quantizePitchSafe(-120.0f), quantizePitch(-90.0f));

    // Non-finite values sanitize to 0 (matching Rust unit_parity.rs)
    static_assert(quantizePitchSafe(std::numeric_limits<float>::quiet_NaN()) == 0);
    static_assert(quantizePitchSafe(std::numeric_limits<float>::infinity()) == 0);
    static_assert(quantizePitchSafe(-std::numeric_limits<float>::infinity()) == 0);
    CH_EXPECT_EQ(quantizePitchSafe(std::numeric_limits<float>::quiet_NaN()), static_cast<uint16_t>(0));
    CH_EXPECT_EQ(quantizePitchSafe(std::numeric_limits<float>::infinity()), static_cast<uint16_t>(0));

    const auto finiteVel = quantizeVelocitySafe(1450.0f, -600.0f, 40000.0f);
    const auto expectedVel = quantizeVelocity(1450.0f, -600.0f, 40000.0f);
    CH_EXPECT_EQ(finiteVel.vx, expectedVel.vx);
    CH_EXPECT_EQ(finiteVel.vy, expectedVel.vy);
    CH_EXPECT_EQ(finiteVel.vz, expectedVel.vz);

    constexpr auto nonFiniteVel = quantizeVelocitySafe(
        std::numeric_limits<float>::quiet_NaN(),
        std::numeric_limits<float>::infinity(),
        -std::numeric_limits<float>::infinity());
    static_assert(nonFiniteVel.vx == 0 && nonFiniteVel.vy == 0 && nonFiniteVel.vz == 0);
    CH_EXPECT_EQ(nonFiniteVel.vx, static_cast<int16_t>(0));
    CH_EXPECT_EQ(nonFiniteVel.vy, static_cast<int16_t>(0));
    CH_EXPECT_EQ(nonFiniteVel.vz, static_cast<int16_t>(0));
}

} // namespace

int main() {
    testRotationAndVelocityQuantizationParity();
    testWorldBoundsAndSanitizeMeters();
    testIsWithinAoiMeters();
    testQuantizePitchAndVelocitySafeParity();
    CH_TEST_SUMMARY("TestUnitParity");
}

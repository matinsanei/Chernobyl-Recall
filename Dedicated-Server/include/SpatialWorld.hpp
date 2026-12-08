#pragma once

// /Dedicated-Server/include/SpatialWorld.hpp
// Zero-allocation BVH Raycaster, ground-height snapper,
// and synthetic test-arena generator for the headless authoritative server.

#include "WorldCollision.hpp"

#include <array>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <span>

namespace chernobyl::server {

/// Maximum triangles and BVH nodes held in the fixed-size server-side spatial world.
/// Sized for a single cropped sector (Pripyat or Duga); no heap allocations.
inline constexpr std::size_t kServerMaxVertices  = 131072;
inline constexpr std::size_t kServerMaxTriangles = 65536;
inline constexpr std::size_t kServerMaxBVHNodes  = 131072;
inline constexpr std::size_t kBVHStackDepth      = 64;

/// Weapon penetration power (mm steel equivalent), used in wall-occlusion test.
struct WeaponPenetration {
    uint16_t id  = 0;
    uint8_t  pen = 0; // 0 = no penetration, 255 = ignores all surfaces
};

/// Fixed-size, pre-allocated spatial world for the authoritative server.
/// Loaded once at startup from a .chcol file (or from generateTestArena()).
class SpatialWorld {
public:
    SpatialWorld() noexcept = default;

    SpatialWorld(const SpatialWorld&)            = delete;
    SpatialWorld& operator=(const SpatialWorld&) = delete;

    /// Load geometry from a memory-mapped .chcol buffer.
    /// Returns false if header is invalid or sizes exceed fixed pools.
    [[nodiscard]] bool loadFromMemory(std::span<const std::byte> chcolData) noexcept;

    /// Builds an in-memory synthetic Pripyat-style test arena:
    /// multi-storey apartment blocks, cover walls, terrain floor.
    /// No file I/O required — usable immediately for CI and loopback tests.
    void generateTestArena() noexcept;

    /// Builds a dense 20,000+ triangle synthetic Pripyat city district mesh
    /// for O(log N) BVH raycast performance benchmarking.
    void generatePripyatBenchmarkMesh(uint32_t targetTriangles = 20000) noexcept;

    /// Fast ray-vs-BVH intersection test (sub-50us on 50k+ tri worlds).
    /// Returns the first opaque surface hit along the ray, or nullopt if clear.
    [[nodiscard]] std::optional<collision::RayHit> raycast(
        collision::Vec3f origin,
        collision::Vec3f direction,
        float maxDistanceCm) const noexcept;

    [[nodiscard]] std::optional<collision::RayHit> raycastWorld(
        collision::Vec3f origin,
        collision::Vec3f direction,
        float maxDistanceCm) const noexcept {
        return raycast(origin, direction, maxDistanceCm);
    }

    /// Shoots a ray straight down (-Z) from origin to find ground/floor height.
    /// Returns the snapped Z coordinate, or origin.z if no surface found below.
    [[nodiscard]] float snapToSurface(collision::Vec3f origin) const noexcept;

    /// Checks whether a bullet from `muzzle` can hit `targetCenter` through walls.
    /// Accounts for weapon penetration vs surface resistance.
    /// Returns true if the shot is geometrically valid (no blocking surface).
    [[nodiscard]] bool validateShotLineOfSight(
        collision::Vec3f muzzle,
        collision::Vec3f targetCenter,
        uint8_t weaponPen) const noexcept;

    [[nodiscard]] bool isLoaded() const noexcept { return loaded_; }
    [[nodiscard]] uint32_t triangleCount() const noexcept { return triCount_; }
    [[nodiscard]] uint32_t bvhNodeCount() const noexcept { return bvhCount_; }
    [[nodiscard]] const collision::MapCropBounds& cropBounds() const noexcept { return cropBounds_; }

private:
    // --- BVH builder (called at load time, runs once) ----------------------
    void buildBVH() noexcept;
    uint32_t buildBVHNode(uint32_t nodeIndex, uint32_t* triIndices, uint32_t count) noexcept;
    [[nodiscard]] collision::AABB computeAABBForTris(const uint32_t* triIndices, uint32_t count) const noexcept;

    // --- BVH traversal helpers ---------------------------------------------
    [[nodiscard]] std::optional<collision::RayHit> raycastNode(
        uint32_t nodeIdx,
        const collision::Vec3f& origin,
        const collision::Vec3f& dir,
        const collision::Vec3f& invDir,
        float maxT) const noexcept;

    [[nodiscard]] std::optional<collision::RayHit> raycastTriangle(
        uint32_t triIndex,
        const collision::Vec3f& origin,
        const collision::Vec3f& dir,
        float maxT) const noexcept;

    // --- Geometry builder helpers ------------------------------------------
    uint32_t addVertex(collision::Vec3f v) noexcept;
    void addQuad(collision::Vec3f a, collision::Vec3f b, collision::Vec3f c, collision::Vec3f d,
                 uint8_t flags) noexcept;
    void addBox(collision::Vec3f minPt, collision::Vec3f maxPt, uint8_t flags) noexcept;

    // --- Fixed-size pre-allocated pools (zero heap allocations) ------------
    std::array<collision::Vec3f,      kServerMaxVertices>  vertices_{};
    std::array<collision::ColTriangle, kServerMaxTriangles> triangles_{};
    std::array<collision::BVHNode,    kServerMaxBVHNodes>  bvhNodes_{};
    // Scratch tri-index array: populated during BVH build, read during const raycast traversal.
    mutable std::array<uint32_t, kServerMaxTriangles> bvhScratch_{};

    uint32_t vtxCount_  = 0;
    uint32_t triCount_  = 0;
    uint32_t bvhCount_  = 0;
    uint32_t bvhRoot_   = 0;
    bool     loaded_    = false;

    collision::MapCropBounds cropBounds_{};
};

} // namespace chernobyl::server

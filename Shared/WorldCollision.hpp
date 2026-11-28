#pragma once

// /Shared/WorldCollision.hpp
// Zero-allocation, memory-mappable .chcol (Chornobyl Collision Map) binary format.
// This header is shared by /Dedicated-Server and /Client-Mod/CollisionDumper.
// No platform headers, no heap allocations, no UE or ENet includes.

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <span>
#include <type_traits>

namespace chornobyl::collision {

// ---------------------------------------------------------------------------
// File identity & limits
// ---------------------------------------------------------------------------
inline constexpr uint32_t kChColMagic       = 0x43484F43U; // 'CHOC'
inline constexpr uint16_t kChColVersion     = 1;
inline constexpr uint32_t kMaxTriangles     = 262144; // 256 k triangles
inline constexpr uint32_t kMaxBVHNodes      = 524288; // 512 k BVH nodes
inline constexpr uint32_t kMaxVertices      = 786432; // 768 k vertices (3 × tris)
inline constexpr float    kRayEpsilon       = 0.001f;
inline constexpr float    kGroundSnapDownCm = 50000.0f; // Max downward snap 500 m

// ---------------------------------------------------------------------------
// Surface material flags (packed into triangle metadata)
// ---------------------------------------------------------------------------
enum SurfaceFlags : uint8_t {
    Surface_Default     = 0,
    Surface_Terrain     = 1 << 0,
    Surface_Concrete    = 1 << 1,
    Surface_Metal       = 1 << 2,
    Surface_Wood        = 1 << 3,
    Surface_Water       = 1 << 4,
    Surface_NoBulletPen = 1 << 5, // Blocks all projectiles regardless of weapon
};

// Penetration resistance per surface (mm of steel equivalent).
// Bullets with weapon_pen > surface_pen_resistance pass through.
inline constexpr uint8_t kPenResistance[] = {
    0,  // Default
    10, // Terrain
    35, // Concrete
    20, // Metal
    8,  // Wood
    0,  // Water
    255,// NoBulletPen (absolute block)
};

// ---------------------------------------------------------------------------
// Primitive types (all #pragma pack(push,1), static_assert-verified)
// ---------------------------------------------------------------------------
#pragma pack(push, 1)

struct Vec3f {
    float x = 0.0f, y = 0.0f, z = 0.0f;

    [[nodiscard]] constexpr Vec3f operator+(const Vec3f& o) const noexcept { return {x+o.x, y+o.y, z+o.z}; }
    [[nodiscard]] constexpr Vec3f operator-(const Vec3f& o) const noexcept { return {x-o.x, y-o.y, z-o.z}; }
    [[nodiscard]] constexpr Vec3f operator*(float t)        const noexcept { return {x*t, y*t, z*t}; }
    [[nodiscard]] constexpr float dot(const Vec3f& o)       const noexcept { return x*o.x + y*o.y + z*o.z; }
    [[nodiscard]] constexpr Vec3f cross(const Vec3f& o)     const noexcept {
        return { y*o.z - z*o.y, z*o.x - x*o.z, x*o.y - y*o.x };
    }
    [[nodiscard]] constexpr Vec3f min(const Vec3f& o) const noexcept {
        return { x < o.x ? x : o.x, y < o.y ? y : o.y, z < o.z ? z : o.z };
    }
    [[nodiscard]] constexpr Vec3f max(const Vec3f& o) const noexcept {
        return { x > o.x ? x : o.x, y > o.y ? y : o.y, z > o.z ? z : o.z };
    }
};
static_assert(sizeof(Vec3f) == 12);

/// Axis-Aligned Bounding Box (AABB) with slab-test support (24 bytes).
struct AABB {
    Vec3f minPt{};
    Vec3f maxPt{};

    [[nodiscard]] constexpr Vec3f center()  const noexcept { return (minPt + maxPt) * 0.5f; }
    [[nodiscard]] constexpr Vec3f extents() const noexcept { return (maxPt - minPt) * 0.5f; }

    [[nodiscard]] constexpr bool contains(const Vec3f& p) const noexcept {
        return p.x >= minPt.x && p.x <= maxPt.x &&
               p.y >= minPt.y && p.y <= maxPt.y &&
               p.z >= minPt.z && p.z <= maxPt.z;
    }

    /// Williams et al. slab AABB-ray test; returns true if ray [origin, origin+dir*maxT] intersects.
    [[nodiscard]] bool rayIntersects(const Vec3f& origin, const Vec3f& invDir, float maxT) const noexcept {
        float tMin = 0.0f;
        float tMax = maxT;
        for (int i = 0; i < 3; ++i) {
            const float* mn = &minPt.x;
            const float* mx = &maxPt.x;
            const float* o  = &origin.x;
            const float* id = &invDir.x;
            const float t0 = (mn[i] - o[i]) * id[i];
            const float t1 = (mx[i] - o[i]) * id[i];
            tMin = (t0 < t1 ? t0 : t1) > tMin ? (t0 < t1 ? t0 : t1) : tMin;
            tMax = (t0 > t1 ? t0 : t1) < tMax ? (t0 > t1 ? t0 : t1) : tMax;
        }
        return tMin <= tMax;
    }

    void expand(const Vec3f& p) noexcept {
        minPt = minPt.min(p);
        maxPt = maxPt.max(p);
    }
    void expand(const AABB& o) noexcept {
        minPt = minPt.min(o.minPt);
        maxPt = maxPt.max(o.maxPt);
    }
    static AABB makeEmpty() noexcept {
        return { {1e30f,1e30f,1e30f}, {-1e30f,-1e30f,-1e30f} };
    }
};
static_assert(sizeof(AABB) == 24);

/// Compact flat triangle (12-byte indices into vertex array + 1-byte surface flags).
struct ColTriangle {
    uint32_t v0 = 0;
    uint32_t v1 = 0;
    uint32_t v2 = 0;
    uint8_t  surfaceFlags = Surface_Default;
    uint8_t  padding[3]{};
};
static_assert(sizeof(ColTriangle) == 16);

/// BVH node: internal nodes store left/right child indices; leaves store triangle range.
struct BVHNode {
    AABB     bounds{};
    uint32_t left          = 0; // child index (internal) or first triangle index (leaf)
    uint32_t right         = 0; // child index (internal) or triangle count | 0x80000000 (leaf flag)
    static constexpr uint32_t kLeafFlag = 0x80000000U;
    [[nodiscard]] bool isLeaf()     const noexcept { return (right & kLeafFlag) != 0; }
    [[nodiscard]] uint32_t triStart()  const noexcept { return left; }
    [[nodiscard]] uint32_t triCount()  const noexcept { return right & ~kLeafFlag; }
};
static_assert(sizeof(BVHNode) == 32);

/// Map crop bounding box and playzone metadata (40 bytes).
struct MapCropBounds {
    AABB   activeSector{};        // Hard outer play-zone boundary (UE centimetres)
    Vec3f  safeZoneCenter{};      // Current emission shrink center reference
    float  killBorderWidthCm = 0; // Radiation lethality margin outside activeSector
};
static_assert(sizeof(MapCropBounds) == 40);

/// .chcol file header. Followed by vertex, triangle, and BVH arrays.
/// Size = 4+2+2+4+4+4+4 + sizeof(MapCropBounds) = 24 + 40 = 64 bytes.
struct ChColFileHeader {
    uint32_t magic        = kChColMagic;
    uint16_t version      = kChColVersion;
    uint16_t flags        = 0;
    uint32_t vertexCount  = 0;
    uint32_t triangleCount = 0;
    uint32_t bvhNodeCount = 0;
    uint32_t bvhRootIndex = 0;
    MapCropBounds cropBounds{};
};
static_assert(sizeof(ChColFileHeader) == 64);

/// Raycast result (hit query output).
/// Layout with #pragma pack(1): uint8_t(1)+float(4)+Vec3f(12)+Vec3f(12)+uint32_t(4)+uint8_t(1) = 34 bytes.
struct RayHit {
    uint8_t  hit          = 0;     // 1 = hit, 0 = miss (uint8_t avoids bool padding issues)
    float    t            = 0.0f;  // Distance along ray (cm)
    Vec3f    hitPoint{};
    Vec3f    hitNormal{};
    uint32_t triangleIndex = 0;
    uint8_t  surfaceFlags  = Surface_Default;
};
static_assert(sizeof(RayHit) == 34);

#pragma pack(pop)

static_assert(std::is_trivially_copyable_v<ColTriangle>);
static_assert(std::is_trivially_copyable_v<BVHNode>);
static_assert(std::is_trivially_copyable_v<MapCropBounds>);
static_assert(std::is_trivially_copyable_v<ChColFileHeader>);
static_assert(std::is_trivially_copyable_v<RayHit>);

// ---------------------------------------------------------------------------
// .chcol binary layout (memory-mappable, little-endian):
//   [ChColFileHeader]                              92 bytes
//   [Vec3f vertices[header.vertexCount]]           12 * N bytes
//   [ColTriangle triangles[header.triangleCount]]  16 * N bytes
//   [BVHNode bvhNodes[header.bvhNodeCount]]        32 * N bytes
// ---------------------------------------------------------------------------

/// Writes a .chcol file into caller-supplied buffer. Returns bytes written, 0 on failure.
[[nodiscard]] inline std::size_t serializeChCol(
    std::span<std::byte> outBuf,
    const ChColFileHeader& header,
    std::span<const Vec3f> vertices,
    std::span<const ColTriangle> triangles,
    std::span<const BVHNode> bvhNodes) noexcept
{
    const std::size_t totalSize =
        sizeof(ChColFileHeader) +
        vertices.size()  * sizeof(Vec3f) +
        triangles.size() * sizeof(ColTriangle) +
        bvhNodes.size()  * sizeof(BVHNode);

    if (outBuf.size() < totalSize) {
        return 0;
    }

    std::size_t offset = 0;
    std::memcpy(outBuf.data() + offset, &header, sizeof(ChColFileHeader));
    offset += sizeof(ChColFileHeader);
    std::memcpy(outBuf.data() + offset, vertices.data(), vertices.size() * sizeof(Vec3f));
    offset += vertices.size() * sizeof(Vec3f);
    std::memcpy(outBuf.data() + offset, triangles.data(), triangles.size() * sizeof(ColTriangle));
    offset += triangles.size() * sizeof(ColTriangle);
    std::memcpy(outBuf.data() + offset, bvhNodes.data(), bvhNodes.size() * sizeof(BVHNode));
    return totalSize;
}

} // namespace chornobyl::collision

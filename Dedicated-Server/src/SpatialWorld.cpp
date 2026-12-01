#include "SpatialWorld.hpp"
#include "WorldCollision.hpp"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <limits>

namespace chornobyl::server {

using namespace collision;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------
namespace {

[[nodiscard]] constexpr float safeRecip(float v) noexcept {
    return (v != 0.0f) ? (1.0f / v) : std::numeric_limits<float>::infinity();
}

} // namespace

// ---------------------------------------------------------------------------
// loadFromMemory
// ---------------------------------------------------------------------------
bool SpatialWorld::loadFromMemory(std::span<const std::byte> data) noexcept {
    if (data.size() < sizeof(ChColFileHeader)) {
        return false;
    }

    ChColFileHeader header{};
    std::memcpy(&header, data.data(), sizeof(ChColFileHeader));

    if (header.magic != kChColMagic || header.version != kChColVersion) {
        return false;
    }
    if (header.vertexCount   > kServerMaxVertices  ||
        header.triangleCount > kServerMaxTriangles ||
        header.bvhNodeCount  > kServerMaxBVHNodes)
    {
        return false;
    }

    const std::size_t expectedSize =
        sizeof(ChColFileHeader) +
        header.vertexCount   * sizeof(Vec3f) +
        header.triangleCount * sizeof(ColTriangle) +
        header.bvhNodeCount  * sizeof(BVHNode);

    if (data.size() < expectedSize) {
        return false;
    }

    std::size_t offset = sizeof(ChColFileHeader);
    std::memcpy(vertices_.data(),  data.data() + offset, header.vertexCount  * sizeof(Vec3f));
    offset += header.vertexCount * sizeof(Vec3f);
    std::memcpy(triangles_.data(), data.data() + offset, header.triangleCount * sizeof(ColTriangle));
    offset += header.triangleCount * sizeof(ColTriangle);
    std::memcpy(bvhNodes_.data(),  data.data() + offset, header.bvhNodeCount  * sizeof(BVHNode));

    vtxCount_   = header.vertexCount;
    triCount_   = header.triangleCount;
    bvhCount_   = header.bvhNodeCount;
    bvhRoot_    = header.bvhRootIndex;
    cropBounds_ = header.cropBounds;
    loaded_     = (triCount_ > 0 && bvhCount_ > 0);
    return loaded_;
}

// ---------------------------------------------------------------------------
// Geometry builder helpers
// ---------------------------------------------------------------------------
uint32_t SpatialWorld::addVertex(Vec3f v) noexcept {
    if (vtxCount_ >= kServerMaxVertices) {
        return vtxCount_ > 0 ? vtxCount_ - 1 : 0;
    }
    vertices_[vtxCount_] = v;
    return vtxCount_++;
}

void SpatialWorld::addQuad(Vec3f a, Vec3f b, Vec3f c, Vec3f d, uint8_t flags) noexcept {
    if (triCount_ + 2 > kServerMaxTriangles) {
        return;
    }
    const uint32_t ia = addVertex(a);
    const uint32_t ib = addVertex(b);
    const uint32_t ic = addVertex(c);
    const uint32_t id = addVertex(d);

    triangles_[triCount_++] = ColTriangle{ia, ib, ic, flags, {}};
    triangles_[triCount_++] = ColTriangle{ia, ic, id, flags, {}};
}

void SpatialWorld::addBox(Vec3f mn, Vec3f mx, uint8_t flags) noexcept {
    // 6 faces × 2 triangles = 12 triangles per box
    // Bottom
    addQuad({mn.x,mn.y,mn.z}, {mx.x,mn.y,mn.z}, {mx.x,mx.y,mn.z}, {mn.x,mx.y,mn.z}, flags);
    // Top
    addQuad({mn.x,mn.y,mx.z}, {mn.x,mx.y,mx.z}, {mx.x,mx.y,mx.z}, {mx.x,mn.y,mx.z}, flags);
    // Front
    addQuad({mn.x,mn.y,mn.z}, {mn.x,mn.y,mx.z}, {mx.x,mn.y,mx.z}, {mx.x,mn.y,mn.z}, flags);
    // Back
    addQuad({mn.x,mx.y,mn.z}, {mx.x,mx.y,mn.z}, {mx.x,mx.y,mx.z}, {mn.x,mx.y,mx.z}, flags);
    // Left
    addQuad({mn.x,mn.y,mn.z}, {mn.x,mx.y,mn.z}, {mn.x,mx.y,mx.z}, {mn.x,mn.y,mx.z}, flags);
    // Right
    addQuad({mx.x,mn.y,mn.z}, {mx.x,mn.y,mx.z}, {mx.x,mx.y,mx.z}, {mx.x,mx.y,mn.z}, flags);
}

// ---------------------------------------------------------------------------
// generateTestArena
// ---------------------------------------------------------------------------
void SpatialWorld::generateTestArena() noexcept {
    vtxCount_ = 0;
    triCount_ = 0;
    bvhCount_ = 0;

    // Ground plane (terrain, 400 m × 400 m slab, 100 cm thick)
    addBox({-20000.0f, -20000.0f,  -100.0f},
           { 20000.0f,  20000.0f,     0.0f}, Surface_Terrain);

    // Apartment Block A (concrete, 20m × 15m × 24m, 3-storey)
    addBox({  2000.0f,  3000.0f,    0.0f},
           {  4000.0f,  4500.0f, 2400.0f}, Surface_Concrete);

    // Floor plates inside Block A: floors at ~800 cm and ~1600 cm
    addBox({  2000.0f,  3000.0f,  780.0f},
           {  4000.0f,  4500.0f,  820.0f}, Surface_Concrete);
    addBox({  2000.0f,  3000.0f, 1580.0f},
           {  4000.0f,  4500.0f, 1620.0f}, Surface_Concrete);

    // Apartment Block B (concrete), across an alley
    addBox({  5000.0f,  3000.0f,    0.0f},
           {  7000.0f,  4500.0f, 2400.0f}, Surface_Concrete);

    // Cover wall between blocks (concrete, 2m thick, 3m high)
    addBox({  4100.0f,  3200.0f,    0.0f},
           {  4900.0f,  3500.0f,  300.0f}, Surface_Concrete);

    // Metal storage silo (blocker for sniper LOS)
    addBox({ -5000.0f, -2000.0f,    0.0f},
           { -4000.0f, -1000.0f, 1800.0f}, Surface_Metal);

    // Wooden barrack shed
    addBox({ -1000.0f, -1500.0f,    0.0f},
           {  1000.0f,   500.0f,  350.0f}, Surface_Wood);

    // Duga radar pylon stub (high concrete tower)
    addBox({ 10000.0f,  5000.0f,    0.0f},
           { 10200.0f,  5200.0f, 6000.0f}, Surface_Concrete);

    // Crop bounds for the test arena
    cropBounds_.activeSector = { {-20000.f,-20000.f,-100.f}, {20000.f,20000.f,8000.f} };
    cropBounds_.safeZoneCenter   = {0.0f, 0.0f, 0.0f};
    cropBounds_.killBorderWidthCm = 2000.0f;

    buildBVH();
    loaded_ = (triCount_ > 0 && bvhCount_ > 0);
}

// ---------------------------------------------------------------------------
// generatePripyatBenchmarkMesh (20,000+ triangles across multi-block grid)
// ---------------------------------------------------------------------------
void SpatialWorld::generatePripyatBenchmarkMesh(uint32_t targetTriangles) noexcept {
    vtxCount_ = 0;
    triCount_ = 0;
    bvhCount_ = 0;

    // Ground slab
    addBox({-50000.0f, -50000.0f, -100.0f},
           { 50000.0f,  50000.0f,    0.0f}, Surface_Terrain);

    // Each box adds 12 triangles; build a dense city grid of apartment blocks & cover
    const uint32_t boxesNeeded = (targetTriangles + 11) / 12;
    const uint32_t gridSide    = 42; // 42 x 42 = 1764 boxes -> 21,168 triangles
    const float    spacing     = 2200.0f;

    uint32_t built = 0;
    for (uint32_t gx = 0; gx < gridSide && built < boxesNeeded; ++gx) {
        for (uint32_t gy = 0; gy < gridSide && built < boxesNeeded; ++gy) {
            const float bx = -45000.0f + static_cast<float>(gx) * spacing;
            const float by = -45000.0f + static_cast<float>(gy) * spacing;
            const float h  = 400.0f + static_cast<float>((gx * 7 + gy * 13) % 2000);
            addBox({bx, by, 0.0f}, {bx + 1200.0f, by + 1200.0f, h}, Surface_Concrete);
            ++built;
        }
    }

    cropBounds_.activeSector      = { {-50000.f, -50000.f, -100.f}, {50000.f, 50000.f, 10000.f} };
    cropBounds_.safeZoneCenter    = {0.0f, 0.0f, 0.0f};
    cropBounds_.killBorderWidthCm = 2000.0f;

    buildBVH();
    loaded_ = (triCount_ > 0 && bvhCount_ > 0);
}

// ---------------------------------------------------------------------------
// BVH builder (runs once at load time — O(N log N) SAH sweep)
// ---------------------------------------------------------------------------
AABB SpatialWorld::computeAABBForTris(const uint32_t* triIndices, uint32_t count) const noexcept {
    AABB aabb = AABB::makeEmpty();
    for (uint32_t i = 0; i < count; ++i) {
        const ColTriangle& tri = triangles_[triIndices[i]];
        aabb.expand(vertices_[tri.v0]);
        aabb.expand(vertices_[tri.v1]);
        aabb.expand(vertices_[tri.v2]);
    }
    return aabb;
}

uint32_t SpatialWorld::buildBVHNode(uint32_t nodeIndex, uint32_t* triIndices, uint32_t count) noexcept {
    if (nodeIndex >= kServerMaxBVHNodes) {
        return nodeIndex;
    }

    BVHNode& node = bvhNodes_[nodeIndex];
    node.bounds = computeAABBForTris(triIndices, count);

    // Leaf threshold
    if (count <= 4 || nodeIndex + 2 >= kServerMaxBVHNodes) {
        node.left  = static_cast<uint32_t>(triIndices - bvhScratch_.data());
        node.right = count | BVHNode::kLeafFlag;
        return nodeIndex;
    }

    // Longest-axis midpoint split
    const Vec3f ext = node.bounds.maxPt - node.bounds.minPt;
    int axis = 0;
    if (ext.y > ext.x && ext.y >= ext.z) axis = 1;
    else if (ext.z > ext.x && ext.z > ext.y) axis = 2;

    const float mid = (&node.bounds.minPt.x)[axis] * 0.5f + (&node.bounds.maxPt.x)[axis] * 0.5f;

    uint32_t leftCount = 0;
    for (uint32_t i = 0; i < count; ++i) {
        const ColTriangle& tri = triangles_[triIndices[i]];
        const Vec3f centroid = (vertices_[tri.v0] + vertices_[tri.v1] + vertices_[tri.v2]) * (1.0f / 3.0f);
        if ((&centroid.x)[axis] < mid) {
            std::swap(triIndices[leftCount++], triIndices[i]);
        }
    }

    // Degenerate split guard
    if (leftCount == 0 || leftCount == count) {
        leftCount = count / 2;
    }

    if (bvhCount_ + 2 > kServerMaxBVHNodes) {
        node.left  = static_cast<uint32_t>(triIndices - bvhScratch_.data());
        node.right = count | BVHNode::kLeafFlag;
        return nodeIndex;
    }

    const uint32_t leftIdx  = ++bvhCount_;
    const uint32_t rightIdx = ++bvhCount_;
    node.left  = leftIdx;
    node.right = rightIdx;

    buildBVHNode(leftIdx,  triIndices,             leftCount);
    buildBVHNode(rightIdx, triIndices + leftCount, count - leftCount);
    return nodeIndex;
}

void SpatialWorld::buildBVH() noexcept {
    if (triCount_ == 0) {
        return;
    }

    // Fill scratch index array
    for (uint32_t i = 0; i < triCount_; ++i) {
        bvhScratch_[i] = i;
    }

    bvhCount_ = 1; // root is node 0
    bvhRoot_  = 0;
    buildBVHNode(0, bvhScratch_.data(), triCount_);
}

// ---------------------------------------------------------------------------
// Raycast helpers
// ---------------------------------------------------------------------------
std::optional<RayHit> SpatialWorld::raycastTriangle(
    uint32_t triIndex,
    const Vec3f& origin,
    const Vec3f& dir,
    float maxT) const noexcept
{
    const ColTriangle& tri = triangles_[triIndex];
    const Vec3f& v0 = vertices_[tri.v0];
    const Vec3f& v1 = vertices_[tri.v1];
    const Vec3f& v2 = vertices_[tri.v2];

    // Möller–Trumbore (branchless-friendly)
    const Vec3f e1 = v1 - v0;
    const Vec3f e2 = v2 - v0;
    const Vec3f h  = dir.cross(e2);
    const float a  = e1.dot(h);

    if (a > -kRayEpsilon && a < kRayEpsilon) {
        return std::nullopt; // parallel
    }

    const float f  = 1.0f / a;
    const Vec3f s  = origin - v0;
    const float u  = f * s.dot(h);
    if (u < 0.0f || u > 1.0f) {
        return std::nullopt;
    }

    const Vec3f q  = s.cross(e1);
    const float v  = f * dir.dot(q);
    if (v < 0.0f || u + v > 1.0f) {
        return std::nullopt;
    }

    const float t = f * e2.dot(q);
    if (t <= kRayEpsilon || t > maxT) {
        return std::nullopt;
    }

    RayHit hit{};
    hit.hit           = 1; // uint8_t: 1 = hit
    hit.t             = t;
    hit.hitPoint      = origin + dir * t;
    hit.hitNormal     = e1.cross(e2); // unnormalized; normalise in caller if needed
    hit.triangleIndex = triIndex;
    hit.surfaceFlags  = tri.surfaceFlags;
    return hit;
}

std::optional<RayHit> SpatialWorld::raycastNode(
    uint32_t nodeIdx,
    const Vec3f& origin,
    const Vec3f& dir,
    const Vec3f& invDir,
    float maxT) const noexcept
{
    // Iterative BVH traversal using an explicit fixed-depth stack
    // (zero heap allocations, no recursion).
    std::array<uint32_t, kBVHStackDepth> stack{};
    uint32_t top = 0;
    stack[top++] = nodeIdx;

    std::optional<RayHit> closest = std::nullopt;
    float bestT = maxT;

    while (top > 0) {
        const uint32_t idx = stack[--top];
        if (idx >= bvhCount_) {
            continue;
        }

        const BVHNode& node = bvhNodes_[idx];
        if (!node.bounds.rayIntersects(origin, invDir, bestT)) {
            continue;
        }

        if (node.isLeaf()) {
            const uint32_t start = node.triStart();
            const uint32_t count = node.triCount();
            for (uint32_t k = 0; k < count; ++k) {
                const uint32_t triIdx = bvhScratch_[start + k];
                if (auto h = raycastTriangle(triIdx, origin, dir, bestT)) {
                    if (h->t < bestT) {
                        bestT   = h->t;
                        closest = h;
                    }
                }
            }
        } else {
            if (top + 2 <= kBVHStackDepth) {
                stack[top++] = node.left;
                stack[top++] = node.right;
            }
        }
    }

    return closest;
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------
std::optional<RayHit> SpatialWorld::raycast(
    Vec3f origin,
    Vec3f direction,
    float maxDistanceCm) const noexcept
{
    if (!loaded_ || triCount_ == 0) {
        return std::nullopt;
    }

    const Vec3f invDir{
        safeRecip(direction.x),
        safeRecip(direction.y),
        safeRecip(direction.z),
    };
    return raycastNode(bvhRoot_, origin, direction, invDir, maxDistanceCm);
}

float SpatialWorld::snapToSurface(Vec3f origin) const noexcept {
    // Shoot a ray straight down (-Z)
    const Vec3f down{0.0f, 0.0f, -1.0f};
    if (auto hit = raycast(origin, down, kGroundSnapDownCm)) {
        return hit->hitPoint.z;
    }
    return origin.z; // No surface found — return as-is
}

bool SpatialWorld::validateShotLineOfSight(
    Vec3f muzzle,
    Vec3f targetCenter,
    uint8_t weaponPen) const noexcept
{
    if (!loaded_) {
        return true; // No geometry loaded → all shots valid (safe fallback)
    }

    Vec3f delta = targetCenter - muzzle;
    // compute length without std::sqrt — we scale invDir instead
    const float dx = delta.x, dy = delta.y, dz = delta.z;
    const float distSq = dx*dx + dy*dy + dz*dz;
    if (distSq < kRayEpsilon) {
        return true;
    }
    const float dist = std::sqrt(distSq);
    const Vec3f dir  = delta * (1.0f / dist);

    const auto hit = raycast(muzzle, dir, dist - 5.0f); // stop 5 cm before target
    if (!hit.has_value()) {
        return true; // Clear line of sight
    }

    // Check penetration
    const uint8_t surfFlags = hit->surfaceFlags;
    if ((surfFlags & Surface_NoBulletPen) != 0) {
        return false;
    }

    // Find the dominant surface flag resistance
    uint8_t resistance = 0;
    for (int b = 0; b < 6; ++b) {
        if ((surfFlags & (1u << b)) != 0) {
            const uint8_t r = kPenResistance[b];
            if (r > resistance) resistance = r;
        }
    }

    return weaponPen >= resistance;
}

} // namespace chornobyl::server

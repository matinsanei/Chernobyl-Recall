#include "TestHarness.hpp"
#include "LagCompensator.hpp"
#include "LootManager.hpp"
#include "ServerCore.hpp"
#include "SpatialWorld.hpp"

#include <array>
#include <atomic>
#include <cstdlib>
#include <memory>
#include <new>

// ---------------------------------------------------------------------------
// Global operator new / delete trap for Zero-Allocation Hot-Loop Verification
// ---------------------------------------------------------------------------
namespace {

thread_local bool g_trapAllocations = false;
std::atomic<uint64_t> g_trappedAllocCount{0};

} // namespace

#if defined(__GNUC__) || defined(__clang__)
#define CH_NOINLINE [[gnu::noinline]]
#else
#define CH_NOINLINE
#endif

CH_NOINLINE void* operator new(std::size_t size) {
    if (g_trapAllocations) {
        g_trappedAllocCount.fetch_add(1, std::memory_order_relaxed);
    }
    void* p = std::malloc(size == 0 ? 1 : size);
    if (!p) throw std::bad_alloc();
    return p;
}

CH_NOINLINE void* operator new[](std::size_t size) {
    return ::operator new(size);
}

CH_NOINLINE void operator delete(void* ptr) noexcept {
    std::free(ptr);
}

CH_NOINLINE void operator delete(void* ptr, std::size_t) noexcept {
    std::free(ptr);
}

CH_NOINLINE void operator delete[](void* ptr) noexcept {
    std::free(ptr);
}

CH_NOINLINE void operator delete[](void* ptr, std::size_t) noexcept {
    std::free(ptr);
}

int main() {
    using namespace chornobyl::server;
    using namespace chornobyl::net;

    // 1. Construct heavyweight objects OUTSIDE the allocation trap (startup phase)
    ServerConfig cfg{};
    cfg.port = 17999; // Ephemeral test port
    auto server = std::make_unique<ServerCore>(cfg);
    CH_EXPECT_TRUE(server->initialize());

    auto world = std::make_unique<SpatialWorld>();
    world->generateTestArena();

    auto lagComp = std::make_unique<LagCompensator>();
    std::array<PlayerHitboxSnapshot, kMaxLobbyPlayers> snap{};
    snap[0] = PlayerHitboxSnapshot{.active = true, .position = {100.0f, 200.0f, 0.0f}, .stanceFlags = FLAG_SLIDING};

    auto loot = std::make_unique<LootManager>();
    loot->initializeMapLoot(12345ULL, 100);

    // 2. Enable global allocation trap for hot-loop operations
    g_trappedAllocCount.store(0, std::memory_order_relaxed);
    g_trapAllocations = true;

    for (int i = 0; i < 60; ++i) {
        server->tick(1.0f / 60.0f);
        (void)world->raycastWorld({-15000.0f, 0.0f, 100.0f}, {1.0f, 0.0f, 0.0f}, 20000.0f);
        lagComp->recordSnapshot(static_cast<uint64_t>(1000 + i * 16), snap);

        Vec3f outPos{};
        float outH = 0.0f;
        (void)lagComp->getRewoundPlayerPose(0, static_cast<uint64_t>(1000 + i * 16), static_cast<uint64_t>(1000 + i * 16), outPos, outH);

        PlayerLoadout loadout{};
        (void)loot->validateAndPickup(1, {0.0f, 0.0f, 0.0f}, true, loadout);
    }

    g_trapAllocations = false;

    const uint64_t allocs = g_trappedAllocCount.load(std::memory_order_relaxed);
    std::printf("[TestZeroAlloc] Hot-loop heap allocations across 60 ticks: %llu\n",
                static_cast<unsigned long long>(allocs));
    CH_EXPECT_EQ(allocs, 0ULL);

    server->shutdown();
    CH_TEST_SUMMARY("TestZeroAlloc");
}

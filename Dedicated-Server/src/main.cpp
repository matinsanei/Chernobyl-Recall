#include "ServerCore.hpp"

#include <atomic>
#include <chrono>
#include <csignal>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <thread>

namespace {

std::atomic<bool> gRunning{true};

void handleSignal(int /*sig*/) {
    gRunning.store(false, std::memory_order_relaxed);
}

void parseArgs(int argc, char** argv, chernobyl::server::ServerConfig& cfg) {
    for (int i = 1; i < argc; ++i) {
        if (std::strcmp(argv[i], "--port") == 0 && i + 1 < argc) {
            cfg.port = static_cast<uint16_t>(std::atoi(argv[++i]));
        } else if (std::strcmp(argv[i], "--tickrate") == 0 && i + 1 < argc) {
            const int hz = std::atoi(argv[++i]);
            if (hz == 30 || hz == 60) {
                cfg.tickRateHz = static_cast<uint32_t>(hz);
            }
        } else if (std::strcmp(argv[i], "--master-host") == 0 && i + 1 < argc) {
            const char* hostStr = argv[++i];
            std::snprintf(cfg.masterHost.data(), cfg.masterHost.size(), "%s", hostStr);
            cfg.enableMasterRegistration = true;
        } else if (std::strcmp(argv[i], "--no-dev-loopback") == 0) {
            cfg.allowDevLoopback = false;
        } else if (std::strcmp(argv[i], "--dev-loopback") == 0) {
            cfg.allowDevLoopback = true;
        }
    }
}

} // namespace

int main(int argc, char** argv) {
    std::signal(SIGINT, handleSignal);
    std::signal(SIGTERM, handleSignal);

    chernobyl::server::ServerConfig config{};
    parseArgs(argc, argv, config);

    auto serverPtr = std::make_unique<chernobyl::server::ServerCore>(config);
    chernobyl::server::ServerCore& server = *serverPtr;
    if (!server.initialize()) {
        return 1;
    }

    using Clock = std::chrono::steady_clock;
    const auto tickDuration = std::chrono::nanoseconds(1'000'000'000ULL / config.tickRateHz);
    const float fixedDtSec  = 1.0f / static_cast<float>(config.tickRateHz);

    auto nextTickTime   = Clock::now();
    auto lastLogTime    = Clock::now();
    uint64_t totalTickUs = 0;
    uint64_t maxTickUs   = 0;
    uint32_t sampleCount = 0;

    while (gRunning.load(std::memory_order_relaxed)) {
        const auto tickStart = Clock::now();

        server.tick(fixedDtSec);

        const auto tickEnd = Clock::now();
        const auto elapsedUs = static_cast<uint64_t>(
            std::chrono::duration_cast<std::chrono::microseconds>(tickEnd - tickStart).count()
        );
        totalTickUs += elapsedUs;
        if (elapsedUs > maxTickUs) {
            maxTickUs = elapsedUs;
        }
        ++sampleCount;

        if (tickEnd - lastLogTime >= std::chrono::seconds(5)) {
            const uint64_t avgUs = (sampleCount > 0) ? (totalTickUs / sampleCount) : 0;
            std::printf("[Metrics] Tick=%u | Players=%u (Alive=%u) | Match=%u | ZoneR=%.0fm | TickTime avg=%lluus max=%lluus\n",
                        server.tickCounter(),
                        server.activePlayerCount(),
                        server.alivePlayerCount(),
                        static_cast<unsigned>(server.matchState()),
                        static_cast<double>(server.emissionZone().currentRadius / 100.0f),
                        static_cast<unsigned long long>(avgUs),
                        static_cast<unsigned long long>(maxTickUs));
            totalTickUs = 0;
            maxTickUs   = 0;
            sampleCount = 0;
            lastLogTime = tickEnd;
        }

        nextTickTime += tickDuration;
        const auto now = Clock::now();
        if (nextTickTime > now) {
            // Sleep without busy-waiting 100% CPU.
            std::this_thread::sleep_until(nextTickTime);
        } else if (now - nextTickTime > tickDuration * 4) {
            // Resync accumulator if severely behind.
            nextTickTime = now;
        }
    }

    std::printf("[ChernobylServer] Shutting down cleanly.\n");
    return 0;
}

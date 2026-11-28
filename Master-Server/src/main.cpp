#include "MasterServerCore.hpp"

#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace {

chornobyl::master::MasterServerCore* g_serverInstance = nullptr;

void handleSignal(int sig) {
    std::printf("\n[MasterServer] Caught signal %d, shutting down cleanly...\n", sig);
    if (g_serverInstance != nullptr) {
        g_serverInstance->stop();
    }
}

} // namespace

int main(int argc, char** argv) {
    uint16_t port = chornobyl::master::kDefaultMasterPort;

    for (int i = 1; i < argc; ++i) {
        if (std::strcmp(argv[i], "--port") == 0 && i + 1 < argc) {
            port = static_cast<uint16_t>(std::atoi(argv[++i]));
        } else if (std::strcmp(argv[i], "--help") == 0) {
            std::printf("Usage: ChornobylMasterServer [--port <port>]\n");
            return 0;
        }
    }

    chornobyl::master::MasterServerCore masterServer;
    g_serverInstance = &masterServer;

    std::signal(SIGINT, handleSignal);
    std::signal(SIGTERM, handleSignal);

    if (!masterServer.initialize(port)) {
        std::fprintf(stderr, "[MasterServer] Failed to initialize.\n");
        return 1;
    }

    masterServer.run();
    return 0;
}

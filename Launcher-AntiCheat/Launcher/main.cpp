#include "LauncherUIHost.hpp"

#include <cstdio>
#include <cstring>
#include <filesystem>

namespace {

void runCliSession(const chornobyl::launcher::LauncherHostConfig& cfg) {
    chornobyl::launcher::HeadlessMockUIHost host;
    host.setEventCallback([](const std::string& ev) {
        std::printf("[LauncherEvent] %s\n", ev.c_str());
    });
    if (!host.initialize(cfg)) {
        return;
    }

    std::printf("[Launcher] Status: %s\n", host.handleJsonCommand("{\"command\":\"get_status\"}").c_str());
    std::printf("[Launcher] Servers: %s\n", host.handleJsonCommand("{\"command\":\"refresh_servers\"}").c_str());
}

} // namespace

#ifdef _WIN32
#include <Windows.h>

int wmain(int argc, wchar_t** argv) {
    chornobyl::launcher::LauncherHostConfig cfg{};
    bool headlessCli = false;

    for (int i = 1; i < argc; ++i) {
        if (std::wcscmp(argv[i], L"--mock-game-dir") == 0 && i + 1 < argc) {
            cfg.mockGameDir = std::filesystem::path(argv[++i]);
        } else if (std::wcscmp(argv[i], L"--dry-run") == 0) {
            cfg.dryRun = true;
        } else if (std::wcscmp(argv[i], L"--headless") == 0) {
            headlessCli = true;
        }
    }

    if (headlessCli) {
        runCliSession(cfg);
        return 0;
    }

    chornobyl::launcher::WebView2LauncherHost uiHost;
    if (!uiHost.initialize(cfg)) {
        return 1;
    }
    std::printf("[Launcher] WebView2 host initialized.\n");
    return uiHost.runMessageLoop();
}
#else
int main(int argc, char** argv) {
    chornobyl::launcher::LauncherHostConfig cfg{};
    for (int i = 1; i < argc; ++i) {
        if (std::strcmp(argv[i], "--mock-game-dir") == 0 && i + 1 < argc) {
            cfg.mockGameDir = std::filesystem::path(argv[++i]);
        } else if (std::strcmp(argv[i], "--dry-run") == 0) {
            cfg.dryRun = true;
        }
    }
    runCliSession(cfg);
    return 0;
}
#endif

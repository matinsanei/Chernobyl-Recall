#pragma once

// /Launcher-AntiCheat/Launcher/include/LauncherUIHost.hpp
// Cross-platform C++20 <-> WebView2 JSON IPC bridge (ILauncherUIHost).
// Windows uses native Edge WebView2 (< 35 MB RAM); Linux/CI uses HeadlessMockUIHost.

#include "GameLauncherBridge.hpp"
#include "GameLocator.hpp"
#include "ModInstaller.hpp"
#include "ServerBrowserClient.hpp"

#include <filesystem>
#include <functional>
#include <string>
#include <string_view>
#include <vector>

namespace chornobyl::launcher {

struct LauncherHostConfig {
    std::filesystem::path mockGameDir{};
    std::filesystem::path stagingSourceDir{};
    std::string           masterIp   = "127.0.0.1";
    uint16_t              masterPort = 17770;
    bool                  dryRun     = false;
};

class ILauncherUIHost {
public:
    using EventCallback = std::function<void(const std::string& jsonEvent)>;

    virtual ~ILauncherUIHost() = default;

    [[nodiscard]] virtual bool initialize(const LauncherHostConfig& cfg) = 0;
    [[nodiscard]] virtual std::string handleJsonCommand(std::string_view jsonRequest) = 0;
    virtual void setEventCallback(EventCallback cb) = 0;
    virtual int runMessageLoop() = 0;
};

/// Cross-platform deterministic controller backing both WebView2 (Windows) and Headless (Linux/CI).
class LauncherController {
public:
    explicit LauncherController(const LauncherHostConfig& cfg = {}) : config_(cfg) {}

    void setConfig(const LauncherHostConfig& cfg) { config_ = cfg; }
    void setEventCallback(ILauncherUIHost::EventCallback cb) { onEvent_ = std::move(cb); }

    [[nodiscard]] std::string handleJsonCommand(std::string_view jsonRequest);

    [[nodiscard]] const GameInstallInfo& installInfo() const noexcept { return installInfo_; }
    [[nodiscard]] const std::vector<ServerBrowserEntry>& cachedServers() const noexcept { return servers_; }

private:
    void emitProgressEvent(const std::string& stage, int percent);

    LauncherHostConfig              config_{};
    GameInstallInfo                 installInfo_{};
    std::vector<ServerBrowserEntry> servers_{};
    ILauncherUIHost::EventCallback  onEvent_{};
};

/// Headless deterministic host for Linux CI, unit tests, and CLI automation.
class HeadlessMockUIHost final : public ILauncherUIHost {
public:
    [[nodiscard]] bool initialize(const LauncherHostConfig& cfg) override;
    [[nodiscard]] std::string handleJsonCommand(std::string_view jsonRequest) override;
    void setEventCallback(EventCallback cb) override { controller_.setEventCallback(std::move(cb)); }
    int runMessageLoop() override { return 0; }

private:
    LauncherController controller_{};
};

#ifdef _WIN32
/// Native Windows Edge WebView2 host (< 35 MB RAM, zero Electron bloat).
class WebView2LauncherHost final : public ILauncherUIHost {
public:
    [[nodiscard]] bool initialize(const LauncherHostConfig& cfg) override;
    [[nodiscard]] std::string handleJsonCommand(std::string_view jsonRequest) override;
    void setEventCallback(EventCallback cb) override { controller_.setEventCallback(std::move(cb)); }
    int runMessageLoop() override;

private:
    LauncherController controller_{};
    std::filesystem::path uiIndexPath_{};
};
#endif

} // namespace chornobyl::launcher

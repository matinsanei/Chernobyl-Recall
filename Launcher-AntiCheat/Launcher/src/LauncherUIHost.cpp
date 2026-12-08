#include "LauncherUIHost.hpp"

#include <cstdio>
#include <sstream>

#ifdef _WIN32
#include <Windows.h>
#endif

namespace chernobyl::launcher {

namespace {

[[nodiscard]] std::string escapeJson(std::string_view s) {
    std::string out;
    out.reserve(s.size() + 8);
    for (char c : s) {
        if (c == '\\' || c == '"') {
            out.push_back('\\');
        }
        out.push_back(c);
    }
    return out;
}

[[nodiscard]] std::string extractJsonString(std::string_view json, std::string_view key) {
    const std::string needle = "\"" + std::string(key) + "\"";
    const std::size_t kpos = json.find(needle);
    if (kpos == std::string_view::npos) return {};
    const std::size_t colon = json.find(':', kpos + needle.size());
    if (colon == std::string_view::npos) return {};
    const std::size_t q1 = json.find('"', colon + 1);
    if (q1 == std::string_view::npos) return {};
    const std::size_t q2 = json.find('"', q1 + 1);
    if (q2 == std::string_view::npos) return {};
    return std::string(json.substr(q1 + 1, q2 - q1 - 1));
}

} // namespace

void LauncherController::emitProgressEvent(const std::string& stage, int percent) {
    if (!onEvent_) return;
    std::ostringstream ss;
    ss << "{\"type\":\"progress_event\",\"stage\":\"" << escapeJson(stage)
       << "\",\"percent\":" << percent << "}";
    onEvent_(ss.str());
}

std::string LauncherController::handleJsonCommand(std::string_view jsonRequest) {
    const std::string cmd = extractJsonString(jsonRequest, "command");

    if (cmd == "get_status") {
        installInfo_ = GameLocator::locate(config_.mockGameDir);
        std::ostringstream ss;
        ss << "{\"type\":\"status\",\"found\":" << (installInfo_.found ? "true" : "false")
           << ",\"store\":" << static_cast<int>(installInfo_.store)
           << ",\"rootDir\":\"" << escapeJson(installInfo_.rootDir.string()) << "\""
           << ",\"exePath\":\"" << escapeJson(installInfo_.exePath.string()) << "\"}";
        return ss.str();
    }

    if (cmd == "install_or_repair") {
        installInfo_ = GameLocator::locate(config_.mockGameDir);
        if (!installInfo_.found) {
            return "{\"type\":\"install_result\",\"success\":false,\"message\":\"Game installation not found.\"}";
        }
        const auto manifest = ModInstaller::buildDefaultManifest(config_.stagingSourceDir, true);
        const InstallReport rep = ModInstaller::verifyAndRepair(
            installInfo_.rootDir,
            manifest,
            [this](const std::string& stage, int pct) { emitProgressEvent(stage, pct); }
        );
        std::ostringstream ss;
        ss << "{\"type\":\"install_result\",\"success\":" << (rep.success ? "true" : "false")
           << ",\"verified\":" << rep.filesVerified
           << ",\"repaired\":" << rep.filesRepaired
           << ",\"bytesWritten\":" << rep.bytesWritten
           << ",\"message\":\"" << escapeJson(rep.statusMessage) << "\"}";
        return ss.str();
    }

    if (cmd == "refresh_servers") {
        servers_ = ServerBrowserClient::queryServers(config_.masterIp, config_.masterPort, master::MapCropZone::Any, 300);
        std::ostringstream ss;
        ss << "{\"type\":\"server_list\",\"servers\":[";
        for (std::size_t i = 0; i < servers_.size(); ++i) {
            const auto& s = servers_[i];
            if (i > 0) ss << ',';
            ss << "{\"name\":\"" << escapeJson(s.name) << "\""
               << ",\"ip\":\"" << escapeJson(s.ip) << "\""
               << ",\"port\":" << s.port
               << ",\"zone\":\"" << ServerBrowserClient::zoneName(s.zone) << "\""
               << ",\"players\":" << s.currentPlayers
               << ",\"maxPlayers\":" << s.maxPlayers
               << ",\"tickRate\":" << s.tickRateHz
               << ",\"pingMs\":" << s.pingMs
               << ",\"mock\":" << (s.isOfflineMock ? "true" : "false") << "}";
        }
        ss << "]}";
        return ss.str();
    }

    if (cmd == "launch_game") {
        installInfo_ = GameLocator::locate(config_.mockGameDir);
        if (!installInfo_.found) {
            return "{\"type\":\"launch_result\",\"success\":false,\"error\":\"Game executable not found.\"}";
        }
        std::string targetIp = extractJsonString(jsonRequest, "ip");
        if (targetIp.empty()) targetIp = "127.0.0.1";

        LaunchRequest req{};
        req.gameExePath     = installInfo_.exePath;
        req.serverIp        = targetIp;
        req.serverPort      = 7777;
        req.allowMockDriver = true;
        req.dryRunNoSpawn   = config_.dryRun;

        const LaunchResult res = GameLauncherBridge::launchGame(req);
        std::ostringstream ss;
        ss << "{\"type\":\"launch_result\",\"success\":" << (res.success ? "true" : "false")
           << ",\"kernelAcActive\":" << (res.kernelAcActive ? "true" : "false")
           << ",\"pid\":" << res.spawnedPid
           << ",\"args\":\"" << escapeJson(res.commandLineArgs) << "\""
           << ",\"error\":\"" << escapeJson(res.errorMessage) << "\"}";
        return ss.str();
    }

    return "{\"type\":\"error\",\"message\":\"Unknown command\"}";
}

bool HeadlessMockUIHost::initialize(const LauncherHostConfig& cfg) {
    controller_.setConfig(cfg);
    return true;
}

std::string HeadlessMockUIHost::handleJsonCommand(std::string_view jsonRequest) {
    return controller_.handleJsonCommand(jsonRequest);
}

#ifdef _WIN32
bool WebView2LauncherHost::initialize(const LauncherHostConfig& cfg) {
    controller_.setConfig(cfg);
    uiIndexPath_ = cfg.stagingSourceDir / "ui" / "index.html";
    return true;
}

std::string WebView2LauncherHost::handleJsonCommand(std::string_view jsonRequest) {
    return controller_.handleJsonCommand(jsonRequest);
}

int WebView2LauncherHost::runMessageLoop() {
    // Lightweight Win32 message pump; hosts Edge WebView2 when WebView2Loader.dll is present.
    MSG msg{};
    while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
        if (msg.message == WM_QUIT) {
            return static_cast<int>(msg.wParam);
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    return 0;
}
#endif

} // namespace chernobyl::launcher

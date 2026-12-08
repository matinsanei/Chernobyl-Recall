#include "TestHarness.hpp"
#include "GameLauncherBridge.hpp"
#include "GameLocator.hpp"
#include "LauncherUIHost.hpp"
#include "ModInstaller.hpp"
#include "ServerBrowserClient.hpp"

#include <filesystem>
#include <fstream>
#include <string>

using namespace chernobyl::launcher;

int main() {
    namespace fs = std::filesystem;

    // 1. Steam libraryfolders.vdf parser check
    {
        const std::string sampleVdf = R"(
            "libraryfolders"
            {
                "0" { "path" "C:\\Program Files (x86)\\Steam" }
                "1" { "path" "D:\\SteamLibrary" }
            }
        )";
        const auto libs = GameLocator::parseSteamLibraryFoldersVdf(sampleVdf);
        CH_EXPECT_EQ(libs.size(), 2U);
    }

    // 2. Temporary mock S.T.A.L.K.E.R. 2 directory tree
    const fs::path mockRoot = fs::temp_directory_path() / "chernobyl_mock_stalker2";
    const fs::path mockExe  = mockRoot / "Stalker2" / "Binaries" / "Win64" / "Stalker2-Win64-Shipping.exe";
    std::error_code ec;
    fs::remove_all(mockRoot, ec);
    fs::create_directories(mockExe.parent_path(), ec);
    {
        std::ofstream ofs(mockExe, std::ios::binary);
        ofs << "MZ_MOCK_EXE";
    }

    const GameInstallInfo info = GameLocator::locate(mockRoot);
    CH_EXPECT_TRUE(info.found);
    CH_EXPECT_EQ(static_cast<int>(info.store), static_cast<int>(GameStore::MockOverride));

    // 3. Atomic mod deployment & SHA-256 tamper detection / auto-repair
    const auto manifest = ModInstaller::buildDefaultManifest({}, true);
    CH_EXPECT_EQ(manifest.size(), 6U);

    const InstallReport firstInstall = ModInstaller::verifyAndRepair(mockRoot, manifest);
    CH_EXPECT_TRUE(firstInstall.success);
    CH_EXPECT_EQ(firstInstall.filesRepaired, 6U);

    const InstallReport cleanCheck = ModInstaller::verifyAndRepair(mockRoot, manifest);
    CH_EXPECT_TRUE(cleanCheck.success);
    CH_EXPECT_EQ(cleanCheck.filesVerified, 6U);
    CH_EXPECT_EQ(cleanCheck.filesRepaired, 0U);

    // Tamper Pripyat.chcol -> verify auto-repair
    const fs::path pripyatMap = mockRoot / "Stalker2" / "Content" / "ChernobylRecall" / "Maps" / "Pripyat.chcol";
    {
        std::ofstream tamper(pripyatMap, std::ios::binary | std::ios::app);
        tamper << "TAMPERED";
    }
    const InstallReport repairReport = ModInstaller::verifyAndRepair(mockRoot, manifest);
    CH_EXPECT_TRUE(repairReport.success);
    CH_EXPECT_EQ(repairReport.filesVerified, 5U);
    CH_EXPECT_EQ(repairReport.filesRepaired, 1U);

    // 4. HeadlessMockUIHost JSON IPC & -chernobyl_token launch arguments
    LauncherHostConfig hostCfg{};
    hostCfg.mockGameDir = mockRoot;
    hostCfg.dryRun      = true;

    HeadlessMockUIHost uiHost;
    int progressEvents = 0;
    uiHost.setEventCallback([&](const std::string& ev) {
        if (ev.find("progress_event") != std::string::npos) {
            ++progressEvents;
        }
    });
    CH_EXPECT_TRUE(uiHost.initialize(hostCfg));

    const std::string statusJson = uiHost.handleJsonCommand("{\"command\":\"get_status\"}");
    CH_EXPECT_TRUE(statusJson.find("\"found\":true") != std::string::npos);

    const std::string installJson = uiHost.handleJsonCommand("{\"command\":\"install_or_repair\"}");
    CH_EXPECT_TRUE(installJson.find("\"success\":true") != std::string::npos);
    CH_EXPECT_EQ(progressEvents, 6);

    const std::string serversJson = uiHost.handleJsonCommand("{\"command\":\"refresh_servers\"}");
    CH_EXPECT_TRUE(serversJson.find("Pripyat") != std::string::npos);

    const std::string launchJson = uiHost.handleJsonCommand("{\"command\":\"launch_game\",\"ip\":\"127.0.0.1\"}");
    CH_EXPECT_TRUE(launchJson.find("\"success\":true") != std::string::npos);
    CH_EXPECT_TRUE(launchJson.find("-chernobyl_token=") != std::string::npos);
    CH_EXPECT_TRUE(launchJson.find("-chernobyl_server=127.0.0.1:7777") != std::string::npos);

    fs::remove_all(mockRoot, ec);
    CH_TEST_SUMMARY("TestLauncherAndInstaller");
}

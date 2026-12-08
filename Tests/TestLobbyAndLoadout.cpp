#include "TestHarness.hpp"
#include "LobbyLoadoutManager.hpp"

using namespace chernobyl::client;
using namespace chernobyl::net;

int main() {
    LobbyLoadoutManager lobby;
    lobby.initializeLobbyStaging();

    // 1. Ambient snow Niagara active on lobby init
    CH_EXPECT_TRUE(lobby.snowNiagara().isActive());
    CH_EXPECT_EQ(static_cast<uint8_t>(lobby.currentCameraView()),
                 static_cast<uint8_t>(LobbyCameraView::MainCharacterView));

    // 2. 4-player squad roster & 5th-player rejection
    CH_EXPECT_TRUE(lobby.upsertSquadMember(1, "Strelok", true));
    CH_EXPECT_TRUE(lobby.upsertSquadMember(2, "Degtyarev", false));
    CH_EXPECT_TRUE(lobby.upsertSquadMember(3, "Scar", true));
    CH_EXPECT_TRUE(lobby.upsertSquadMember(4, "Skif", false));
    CH_EXPECT_FALSE(lobby.upsertSquadMember(5, "Extra", false));
    CH_EXPECT_EQ(lobby.activeSquadCount(), 4U);

    // 3. Primary weapon & attachment assembly + Niagara barrel smoke
    CH_EXPECT_FALSE(lobby.selectPrimaryWeapon(999)); // Unknown category rejected
    CH_EXPECT_TRUE(lobby.selectPrimaryWeapon(105));  // PrimaryWeapon accepted
    CH_EXPECT_EQ(lobby.weaponMesh().attachedItemId(), 105);
    CH_EXPECT_TRUE(lobby.smokeNiagara().isActive());

    CH_EXPECT_TRUE(lobby.equipAttachment(11, 22, 33));
    CH_EXPECT_EQ(lobby.weaponMesh().attachedItemId(), 22); // Muzzle socket attached

    // 4. Anomaly sparks & Camera view transitions
    lobby.triggerAnomalySparks();
    CH_EXPECT_TRUE(lobby.anomalyNiagara().isActive());
    lobby.switchCameraView(LobbyCameraView::WeaponBenchZoom);
    CH_EXPECT_NEAR(lobby.lobbyCamera().location().x, 75.0, 0.1);

    // 5. Server-authoritative loadout reconciliation overrides local state
    PlayerLoadout serverOverride{};
    serverOverride.primaryWeaponId = 112;
    serverOverride.armorId         = 301;
    lobby.reconcileFromServer(serverOverride);
    CH_EXPECT_EQ(lobby.localLoadout().primaryWeaponId, 112);
    CH_EXPECT_EQ(lobby.localLoadout().armorId, 301);
    CH_EXPECT_EQ(lobby.weaponMesh().attachedItemId(), 112);

    // 6. Match-start snow deactivation
    lobby.setAmbientSnowActive(false);
    CH_EXPECT_FALSE(lobby.snowNiagara().isActive());

    CH_TEST_SUMMARY("TestLobbyAndLoadout");
}

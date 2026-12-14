cmake_minimum_required(VERSION 3.24)

# Helper to register a zero-dependency C++20 unit test executable with CTest
function(chernobyl_add_test test_name)
    add_executable(${test_name} ${ARGN})
    target_link_libraries(${test_name} PRIVATE Chernobyl::Shared)
    target_include_directories(${test_name} PRIVATE
        "${CMAKE_CURRENT_SOURCE_DIR}"
        "${CMAKE_SOURCE_DIR}/Dedicated-Server/include"
        "${CMAKE_SOURCE_DIR}/Master-Server/include"
        "${CMAKE_SOURCE_DIR}/Client-Mod/include"
        "${CMAKE_SOURCE_DIR}/Launcher-AntiCheat/Security"
    )
    chernobyl_apply_warnings(${test_name})
    set_target_properties(${test_name} PROPERTIES
        RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/tests"
    )
    add_test(NAME ${test_name} COMMAND ${test_name})
endfunction()

# ENet is a static library on Windows; its Winsock/winmm dependencies must be
# linked explicitly by every consumer (CMake does not propagate them).
function(chernobyl_link_enet_platform test_name)
    if(WIN32)
        target_link_libraries(${test_name} PRIVATE ws2_32 winmm)
    endif()
endfunction()

# Phase 1: /Shared Binary Protocol, .chcol Collision & Quantization
chernobyl_add_test(TestSharedPackets TestSharedPackets.cpp)
chernobyl_add_test(TestNetworkQos TestNetworkQos.cpp)
chernobyl_add_test(TestWorldCollision TestWorldCollision.cpp)
chernobyl_add_test(TestGameTypes TestGameTypes.cpp)
chernobyl_add_test(TestUnitParity TestUnitParity.cpp)

# Phase 2: /Dedicated-Server Zero-Alloc, Spatial BVH, LagCompensator & Server Systems
chernobyl_add_test(TestZeroAlloc
    TestZeroAlloc.cpp
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/ServerCore.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LootManager.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LootManagerSnap.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/SpatialWorld.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LagCompensator.cpp"
)
target_include_directories(TestZeroAlloc PRIVATE $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>)
target_link_libraries(TestZeroAlloc PRIVATE enet)
chernobyl_link_enet_platform(TestZeroAlloc)

# End-to-end loopback: 3-way auth, batched snapshots, acks, ping/pong, rate limiting
chernobyl_add_test(TestNetcodeLoopback
    TestNetcodeLoopback.cpp
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/ServerCore.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LootManager.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LootManagerSnap.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/SpatialWorld.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LagCompensator.cpp"
)
target_include_directories(TestNetcodeLoopback PRIVATE $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>)
target_link_libraries(TestNetcodeLoopback PRIVATE enet)
chernobyl_link_enet_platform(TestNetcodeLoopback)

chernobyl_add_test(TestSpatialAndLag
    TestSpatialAndLag.cpp
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/SpatialWorld.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LagCompensator.cpp"
)

chernobyl_add_test(TestServerSystems
    TestServerSystems.cpp
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/ServerCore.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LootManager.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LootManagerSnap.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/SpatialWorld.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/LagCompensator.cpp"
)
target_include_directories(TestServerSystems PRIVATE $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>)
target_link_libraries(TestServerSystems PRIVATE enet)
chernobyl_link_enet_platform(TestServerSystems)

# Phase 3: /Client-Mod Lock-Free SPSC, SnapshotInterpolator & MockUE5SDK Systems
chernobyl_add_test(TestClientConcurrency
    TestClientConcurrency.cpp
    "${CMAKE_SOURCE_DIR}/Client-Mod/src/SnapshotInterpolator.cpp"
)
find_package(Threads REQUIRED)
target_link_libraries(TestClientConcurrency PRIVATE Threads::Threads)

chernobyl_add_test(TestClientSystems
    TestClientSystems.cpp
    "${CMAKE_SOURCE_DIR}/Client-Mod/src/MovementController.cpp"
    "${CMAKE_SOURCE_DIR}/Client-Mod/src/RemotePlayerManager.cpp"
    "${CMAKE_SOURCE_DIR}/Client-Mod/src/SnapshotInterpolator.cpp"
    "${CMAKE_SOURCE_DIR}/Client-Mod/src/LootAndLoadoutBridge.cpp"
    "${CMAKE_SOURCE_DIR}/Dedicated-Server/src/SpatialWorld.cpp"
)

# Phase 4: /Master-Server & /Launcher-AntiCheat Security Tests
chernobyl_add_test(TestMasterAndSecurity
    TestMasterAndSecurity.cpp
    "${CMAKE_SOURCE_DIR}/Master-Server/src/MasterServerCore.cpp"
)
target_include_directories(TestMasterAndSecurity PRIVATE $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>)
target_link_libraries(TestMasterAndSecurity PRIVATE enet)
chernobyl_link_enet_platform(TestMasterAndSecurity)

# Phase D (Tasks 11 & 12): Launcher Auto-Installer & 3D Lobby/Loadout Tests
chernobyl_add_test(TestLauncherAndInstaller
    TestLauncherAndInstaller.cpp
    "${CMAKE_SOURCE_DIR}/Launcher-AntiCheat/Launcher/src/GameLocator.cpp"
    "${CMAKE_SOURCE_DIR}/Launcher-AntiCheat/Launcher/src/ModInstaller.cpp"
    "${CMAKE_SOURCE_DIR}/Launcher-AntiCheat/Launcher/src/ServerBrowserClient.cpp"
    "${CMAKE_SOURCE_DIR}/Launcher-AntiCheat/Launcher/src/GameLauncherBridge.cpp"
    "${CMAKE_SOURCE_DIR}/Launcher-AntiCheat/Launcher/src/LauncherUIHost.cpp"
)
target_include_directories(TestLauncherAndInstaller PRIVATE
    "${CMAKE_SOURCE_DIR}/Launcher-AntiCheat/Launcher/include"
    "${CMAKE_SOURCE_DIR}/Launcher-AntiCheat/KernelDriver"
    $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>
)
target_link_libraries(TestLauncherAndInstaller PRIVATE enet)
if(WIN32)
    target_link_libraries(TestLauncherAndInstaller PRIVATE ws2_32 winmm)
endif()

chernobyl_add_test(TestLobbyAndLoadout
    TestLobbyAndLoadout.cpp
    "${CMAKE_SOURCE_DIR}/Client-Mod/src/LobbyLoadoutManager.cpp"
)

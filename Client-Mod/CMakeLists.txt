cmake_minimum_required(VERSION 3.24)

if(CMAKE_SOURCE_DIR STREQUAL CMAKE_CURRENT_SOURCE_DIR)
    project(ChernobylClientMod
        VERSION 0.1.0
        DESCRIPTION "Chernobyl: Recall UE4SS C++20 Client Mod DLL"
        LANGUAGES CXX
    )
    set(CMAKE_CXX_STANDARD 20)
    set(CMAKE_CXX_STANDARD_REQUIRED ON)
    set(CMAKE_CXX_EXTENSIONS OFF)

    add_library(ChernobylShared INTERFACE)
    add_library(Chernobyl::Shared ALIAS ChernobylShared)
    target_include_directories(ChernobylShared INTERFACE
        "${CMAKE_CURRENT_SOURCE_DIR}/../Shared"
    )
    target_compile_features(ChernobylShared INTERFACE cxx_std_20)
endif()

if(NOT TARGET enet)
    include(FetchContent)
    FetchContent_Declare(
        enet
        GIT_REPOSITORY https://github.com/lsalzman/enet.git
        GIT_TAG        v1.3.18
        GIT_SHALLOW    TRUE
    )
    FetchContent_MakeAvailable(enet)
endif()

option(USE_LIVE_DUMPER7_SDK "Use live Dumper-7 CppSDK and UE4SS headers instead of MockUE5SDK.hpp" OFF)
set(UE4SS_SDK_DIR "${CMAKE_CURRENT_SOURCE_DIR}/external/UE4SS" CACHE PATH "Path to UE4SS C++ Modding SDK")
set(DUMPER7_SDK_DIR "${CMAKE_CURRENT_SOURCE_DIR}/external/CppSDK" CACHE PATH "Path to Dumper-7 generated UE 5.5.4 C++ SDK")

add_library(ChernobylClientMod SHARED
    "${CMAKE_CURRENT_SOURCE_DIR}/src/ModMain.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/MovementController.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/RemotePlayerManager.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/SnapshotInterpolator.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/LootAndLoadoutBridge.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/LobbyLoadoutManager.cpp"
)

target_include_directories(ChernobylClientMod PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/include"
    "${CMAKE_CURRENT_SOURCE_DIR}/../Launcher-AntiCheat/Security"
    "${UE4SS_SDK_DIR}/include"
    "${DUMPER7_SDK_DIR}"
    $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>
)

target_link_libraries(ChernobylClientMod PRIVATE
    Chernobyl::Shared
    enet
)

if(MSVC)
    target_compile_options(ChernobylClientMod PRIVATE /W4 /WX /permissive- /Zc:__cplusplus)
else()
    target_compile_options(ChernobylClientMod PRIVATE -Wall -Wextra -Wpedantic -Werror)
endif()

if(WIN32)
    target_link_libraries(ChernobylClientMod PRIVATE ws2_32 winmm)
endif()

target_compile_definitions(ChernobylClientMod PRIVATE
    WIN32_LEAN_AND_MEAN
    NOMINMAX
    CHERNOBYL_CLIENT_MOD=1
    $<$<BOOL:${USE_LIVE_DUMPER7_SDK}>:USE_LIVE_DUMPER7_SDK=1>
)

set_target_properties(ChernobylClientMod PROPERTIES
    OUTPUT_NAME "ChernobylRecall"
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/client"
    LIBRARY_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/client"
)

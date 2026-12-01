cmake_minimum_required(VERSION 3.24)

if(CMAKE_SOURCE_DIR STREQUAL CMAKE_CURRENT_SOURCE_DIR)
    project(ChornobylDedicatedServer
        VERSION 0.1.0
        DESCRIPTION "Chornobyl: Recall Authoritative Dedicated Server & Loopback TestBot"
        LANGUAGES CXX
    )
    set(CMAKE_CXX_STANDARD 20)
    set(CMAKE_CXX_STANDARD_REQUIRED ON)
    set(CMAKE_CXX_EXTENSIONS OFF)

    add_library(ChornobylShared INTERFACE)
    add_library(Chornobyl::Shared ALIAS ChornobylShared)
    target_include_directories(ChornobylShared INTERFACE
        "${CMAKE_CURRENT_SOURCE_DIR}/../Shared"
    )
    target_compile_features(ChornobylShared INTERFACE cxx_std_20)
endif()

# ------------------------------------------------------------------------------
# Fetch ENet automatically (zero manual dependency hunting)
# ------------------------------------------------------------------------------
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

# ------------------------------------------------------------------------------
# ChornobylServer — Authoritative 30/60Hz Dedicated Server
# ------------------------------------------------------------------------------
add_executable(ChornobylServer
    "${CMAKE_CURRENT_SOURCE_DIR}/src/main.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/ServerCore.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/LootManager.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/LootManagerSnap.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/SpatialWorld.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/LagCompensator.cpp"
)
target_include_directories(ChornobylServer PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/include"
    $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>
)
target_link_libraries(ChornobylServer PRIVATE Chornobyl::Shared enet)

if(MSVC)
    target_compile_options(ChornobylServer PRIVATE /W4 /WX /permissive- /Zc:__cplusplus)
else()
    target_compile_options(ChornobylServer PRIVATE -Wall -Wextra -Wpedantic -Werror)
endif()

if(WIN32)
    target_link_libraries(ChornobylServer PRIVATE ws2_32 winmm)
endif()

set_target_properties(ChornobylServer PROPERTIES
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/server"
)

# ------------------------------------------------------------------------------
# ChornobylTestBot — Multi-Bot Loopback Stress Tester
# ------------------------------------------------------------------------------
add_executable(ChornobylTestBot
    "${CMAKE_CURRENT_SOURCE_DIR}/TestBot/main.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/ServerCore.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/LootManager.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/LootManagerSnap.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/SpatialWorld.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/LagCompensator.cpp"
)
target_include_directories(ChornobylTestBot PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/include"
    $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>
)
target_link_libraries(ChornobylTestBot PRIVATE Chornobyl::Shared enet)

if(MSVC)
    target_compile_options(ChornobylTestBot PRIVATE /W4 /WX /permissive- /Zc:__cplusplus)
else()
    target_compile_options(ChornobylTestBot PRIVATE -Wall -Wextra -Wpedantic -Werror)
endif()

if(WIN32)
    target_link_libraries(ChornobylTestBot PRIVATE ws2_32 winmm)
endif()

set_target_properties(ChornobylTestBot PROPERTIES
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/server"
)

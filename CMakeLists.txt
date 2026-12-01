cmake_minimum_required(VERSION 3.24)

project(ChornobylRecall
    VERSION 0.1.0
    DESCRIPTION "Chornobyl: Recall - Open-Source Hardcore Snowy Battle Royale Mod for S.T.A.L.K.E.R. 2 (UE 5.5.4)"
    LANGUAGES CXX
)

# ------------------------------------------------------------------------------
# Global C++20 Configuration
# ------------------------------------------------------------------------------
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

# ------------------------------------------------------------------------------
# Windows / MSVC portability
# ------------------------------------------------------------------------------
if(WIN32)
    # windows.h defines min()/max() macros which break every std::min/std::max
    # use. WIN32_LEAN_AND_MEAN keeps the SDK surface small.
    add_compile_definitions(NOMINMAX WIN32_LEAN_AND_MEAN)
endif()
if(MSVC)
    # std::getenv & friends are flagged C4996 (deprecated) under /W4 /WX.
    add_compile_definitions(_CRT_SECURE_NO_WARNINGS)
endif()

# Build options
option(CHORNOBYL_BUILD_SERVER "Build the headless Dedicated Server" ON)
option(CHORNOBYL_BUILD_MASTER_SERVER "Build the Multi-Lobby Master Server & Matchmaker" ON)
option(CHORNOBYL_BUILD_TESTS "Build automated CTest QA suite" ON)
option(ENABLE_ASAN_UBSAN "Enable AddressSanitizer and UndefinedBehaviorSanitizer" OFF)
option(ENABLE_TSAN "Enable ThreadSanitizer for lock-free concurrency tests" OFF)
if(WIN32)
    option(CHORNOBYL_BUILD_CLIENT_MOD "Build the UE4SS Client-Mod DLL (Windows x64)" ON)
    option(CHORNOBYL_BUILD_LAUNCHER "Build the Launcher & Anti-Cheat" ON)
else()
    option(CHORNOBYL_BUILD_CLIENT_MOD "Build the UE4SS Client-Mod DLL (Windows x64)" OFF)
    option(CHORNOBYL_BUILD_LAUNCHER "Build the Launcher & Anti-Cheat" OFF)
endif()
option(CHORNOBYL_FETCH_ENET "Automatically fetch ENet via FetchContent if not found" OFF)

# Strict compiler warnings
function(chornobyl_apply_warnings target_name)
    if(MSVC)
        target_compile_options(${target_name} PRIVATE /W4 /WX /permissive- /Zc:__cplusplus)
    else()
        target_compile_options(${target_name} PRIVATE -Wall -Wextra -Wpedantic -Werror)
    endif()
endfunction()

# Optional Sanitizer Instrumentation
if(NOT MSVC)
    if(ENABLE_ASAN_UBSAN AND ENABLE_TSAN)
        message(FATAL_ERROR "ENABLE_ASAN_UBSAN and ENABLE_TSAN cannot be enabled simultaneously.")
    endif()
    if(ENABLE_ASAN_UBSAN)
        add_compile_options(-fsanitize=address,undefined -fno-omit-frame-pointer -g)
        add_link_options(-fsanitize=address,undefined)
    elseif(ENABLE_TSAN)
        add_compile_options(-fsanitize=thread -fno-omit-frame-pointer -g)
        add_link_options(-fsanitize=thread)
    endif()
endif()

# ------------------------------------------------------------------------------
# /Shared — Zero-overhead common networking packets, opcodes, and math
# ------------------------------------------------------------------------------
add_library(ChornobylShared INTERFACE)
add_library(Chornobyl::Shared ALIAS ChornobylShared)

target_include_directories(ChornobylShared INTERFACE
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/Shared>
    $<INSTALL_INTERFACE:include>
)
target_compile_features(ChornobylShared INTERFACE cxx_std_20)

# ------------------------------------------------------------------------------
# Optional Networking Dependency (ENet)
# ------------------------------------------------------------------------------
if(CHORNOBYL_FETCH_ENET)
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
# /Dedicated-Server — Headless C++20 Authoritative Game Server (30-60Hz)
# ------------------------------------------------------------------------------
if(CHORNOBYL_BUILD_SERVER)
    add_subdirectory(Dedicated-Server)
endif()

# ------------------------------------------------------------------------------
# /Master-Server — Multi-Lobby Master Server & Matchmaker
# ------------------------------------------------------------------------------
if(CHORNOBYL_BUILD_MASTER_SERVER)
    add_subdirectory(Master-Server)
endif()

# ------------------------------------------------------------------------------
# /Launcher-AntiCheat — User-Mode Launcher & WDK Kernel Driver
# ------------------------------------------------------------------------------
if(CHORNOBYL_BUILD_LAUNCHER)
    add_subdirectory(Launcher-AntiCheat)
endif()

# ------------------------------------------------------------------------------
# /Client-Mod — UE4SS C++20 Mod DLL for Stalker2-Win64-Shipping.exe
# ------------------------------------------------------------------------------
if(CHORNOBYL_BUILD_CLIENT_MOD)
    add_subdirectory(Client-Mod)
endif()

# ------------------------------------------------------------------------------
# /Tests — Automated QA, Fuzzing, Zero-Alloc & Concurrency CTest Suite
# ------------------------------------------------------------------------------
if(CHORNOBYL_BUILD_TESTS)
    enable_testing()
    add_subdirectory(Tests)
endif()

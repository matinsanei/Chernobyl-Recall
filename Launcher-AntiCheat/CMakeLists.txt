cmake_minimum_required(VERSION 3.24)

if(CMAKE_SOURCE_DIR STREQUAL CMAKE_CURRENT_SOURCE_DIR)
    project(ChernobylLauncherAntiCheat
        VERSION 0.1.0
        DESCRIPTION "Chernobyl: Recall Launcher & Lightweight Kernel Anti-Cheat"
        LANGUAGES C CXX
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

# Generate a dynamic polymorphic build salt on every CMake configure
string(RANDOM LENGTH 16 ALPHABET "0123456789ABCDEF" CHERNOBYL_RANDOM_HEX)
set(CHERNOBYL_BUILD_SALT_HEX "0x${CHERNOBYL_RANDOM_HEX}ULL")

# ------------------------------------------------------------------------------
# 1. User-Mode Launcher (C++20 + WebView2/Headless Host + ENet Browser)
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

add_executable(ChernobylLauncher
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/main.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/GameLocator.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/ModInstaller.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/ServerBrowserClient.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/GameLauncherBridge.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/LauncherUIHost.cpp"
)
target_include_directories(ChernobylLauncher PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/include"
    "${CMAKE_CURRENT_SOURCE_DIR}/Security"
    "${CMAKE_CURRENT_SOURCE_DIR}/KernelDriver"
    $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>
)
target_link_libraries(ChernobylLauncher PRIVATE Chernobyl::Shared enet)
if(WIN32)
    target_link_libraries(ChernobylLauncher PRIVATE ws2_32 winmm)
endif()

if(MSVC)
    target_compile_options(ChernobylLauncher PRIVATE /W4 /WX /permissive- /Zc:__cplusplus)
    target_link_options(ChernobylLauncher PRIVATE /ENTRY:wmainCRTStartup)
else()
    target_compile_options(ChernobylLauncher PRIVATE -Wall -Wextra -Wpedantic -Werror)
endif()

set_target_properties(ChernobylLauncher PROPERTIES
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/launcher"
)

# ------------------------------------------------------------------------------
# 2. Windows Kernel-Mode Driver (WDK) — Isolated Behind BUILD_KERNEL_DRIVER
# ------------------------------------------------------------------------------
option(BUILD_KERNEL_DRIVER "Build Windows WDK Kernel Driver (ChernobylAC.sys)" OFF)
if(WIN32 AND BUILD_KERNEL_DRIVER)
    set(CHERNOBYL_WDK_ROOT "$ENV{WDKContentRoot}" CACHE PATH "Path to Windows Driver Kit (WDK)")
    find_path(WDK_KM_INCLUDE_DIR
        NAMES ntddk.h
        HINTS
            "${CHERNOBYL_WDK_ROOT}/Include"
            "C:/Program Files (x86)/Windows Kits/10/Include"
        PATH_SUFFIXES km
    )
else()
    set(WDK_KM_INCLUDE_DIR "")
endif()

if(WIN32 AND BUILD_KERNEL_DRIVER AND WDK_KM_INCLUDE_DIR)
    message(STATUS "[Launcher-AntiCheat] WDK found (${WDK_KM_INCLUDE_DIR}). Configuring ChernobylAC.sys with salt ${CHERNOBYL_BUILD_SALT_HEX}")
    add_library(ChernobylAC SHARED
        "${CMAKE_CURRENT_SOURCE_DIR}/KernelDriver/Driver.c"
    )
    target_compile_definitions(ChernobylAC PRIVATE
        _KERNEL_MODE=1
        CHERNOBYL_BUILD_SALT=${CHERNOBYL_BUILD_SALT_HEX}
    )
    target_include_directories(ChernobylAC PRIVATE
        "${WDK_KM_INCLUDE_DIR}"
        "${CMAKE_CURRENT_SOURCE_DIR}/KernelDriver"
    )
    set_target_properties(ChernobylAC PROPERTIES
        SUFFIX ".sys"
        RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/driver"
    )
    if(MSVC)
        target_compile_options(ChernobylAC PRIVATE /W4 /WX /kernel /GS-)
        target_link_options(ChernobylAC PRIVATE /DRIVER /ENTRY:DriverEntry /SUBSYSTEM:NATIVE /INTEGRITYCHECK /NODEFAULTLIB)
        target_link_libraries(ChernobylAC PRIVATE ntoskrnl.lib hal.lib)
    endif()
else()
    message(STATUS "[Launcher-AntiCheat] WDK not detected; skipping ChernobylAC.sys and enabling mock driver fallback in ChernobylLauncher.")
    target_compile_definitions(ChernobylLauncher PRIVATE CHERNOBYL_AC_MOCK_DRIVER=1)
endif()

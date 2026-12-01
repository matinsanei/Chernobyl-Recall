cmake_minimum_required(VERSION 3.24)

if(CMAKE_SOURCE_DIR STREQUAL CMAKE_CURRENT_SOURCE_DIR)
    project(ChornobylLauncherAntiCheat
        VERSION 0.1.0
        DESCRIPTION "Chornobyl: Recall Launcher & Lightweight Kernel Anti-Cheat"
        LANGUAGES C CXX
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

# Generate a dynamic polymorphic build salt on every CMake configure
string(RANDOM LENGTH 16 ALPHABET "0123456789ABCDEF" CHORNOBYL_RANDOM_HEX)
set(CHORNOBYL_BUILD_SALT_HEX "0x${CHORNOBYL_RANDOM_HEX}ULL")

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

add_executable(ChornobylLauncher
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/main.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/GameLocator.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/ModInstaller.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/ServerBrowserClient.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/GameLauncherBridge.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/src/LauncherUIHost.cpp"
)
target_include_directories(ChornobylLauncher PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/include"
    "${CMAKE_CURRENT_SOURCE_DIR}/Security"
    "${CMAKE_CURRENT_SOURCE_DIR}/KernelDriver"
    $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>
)
target_link_libraries(ChornobylLauncher PRIVATE Chornobyl::Shared enet)
if(WIN32)
    target_link_libraries(ChornobylLauncher PRIVATE ws2_32 winmm)
endif()

if(MSVC)
    target_compile_options(ChornobylLauncher PRIVATE /W4 /WX /permissive- /Zc:__cplusplus)
    target_link_options(ChornobylLauncher PRIVATE /ENTRY:wmainCRTStartup)
else()
    target_compile_options(ChornobylLauncher PRIVATE -Wall -Wextra -Wpedantic -Werror)
endif()

set_target_properties(ChornobylLauncher PROPERTIES
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/launcher"
)

# ------------------------------------------------------------------------------
# 2. Windows Kernel-Mode Driver (WDK) — Isolated Behind BUILD_KERNEL_DRIVER
# ------------------------------------------------------------------------------
option(BUILD_KERNEL_DRIVER "Build Windows WDK Kernel Driver (ChornobylAC.sys)" OFF)
if(WIN32 AND BUILD_KERNEL_DRIVER)
    set(CHORNOBYL_WDK_ROOT "$ENV{WDKContentRoot}" CACHE PATH "Path to Windows Driver Kit (WDK)")
    find_path(WDK_KM_INCLUDE_DIR
        NAMES ntddk.h
        HINTS
            "${CHORNOBYL_WDK_ROOT}/Include"
            "C:/Program Files (x86)/Windows Kits/10/Include"
        PATH_SUFFIXES km
    )
else()
    set(WDK_KM_INCLUDE_DIR "")
endif()

if(WIN32 AND BUILD_KERNEL_DRIVER AND WDK_KM_INCLUDE_DIR)
    message(STATUS "[Launcher-AntiCheat] WDK found (${WDK_KM_INCLUDE_DIR}). Configuring ChornobylAC.sys with salt ${CHORNOBYL_BUILD_SALT_HEX}")
    add_library(ChornobylAC SHARED
        "${CMAKE_CURRENT_SOURCE_DIR}/KernelDriver/Driver.c"
    )
    target_compile_definitions(ChornobylAC PRIVATE
        _KERNEL_MODE=1
        CHORNOBYL_BUILD_SALT=${CHORNOBYL_BUILD_SALT_HEX}
    )
    target_include_directories(ChornobylAC PRIVATE
        "${WDK_KM_INCLUDE_DIR}"
        "${CMAKE_CURRENT_SOURCE_DIR}/KernelDriver"
    )
    set_target_properties(ChornobylAC PROPERTIES
        SUFFIX ".sys"
        RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/driver"
    )
    if(MSVC)
        target_compile_options(ChornobylAC PRIVATE /W4 /WX /kernel /GS-)
        target_link_options(ChornobylAC PRIVATE /DRIVER /ENTRY:DriverEntry /SUBSYSTEM:NATIVE /INTEGRITYCHECK /NODEFAULTLIB)
        target_link_libraries(ChornobylAC PRIVATE ntoskrnl.lib hal.lib)
    endif()
else()
    message(STATUS "[Launcher-AntiCheat] WDK not detected; skipping ChornobylAC.sys and enabling mock driver fallback in ChornobylLauncher.")
    target_compile_definitions(ChornobylLauncher PRIVATE CHORNOBYL_AC_MOCK_DRIVER=1)
endif()

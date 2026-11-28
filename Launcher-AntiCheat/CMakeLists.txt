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
# 1. User-Mode Launcher (C++20)
# ------------------------------------------------------------------------------
add_executable(ChornobylLauncher
    "${CMAKE_CURRENT_SOURCE_DIR}/Launcher/main.cpp"
)
target_include_directories(ChornobylLauncher PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/Security"
    "${CMAKE_CURRENT_SOURCE_DIR}/KernelDriver"
)
target_link_libraries(ChornobylLauncher PRIVATE Chornobyl::Shared)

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
# 2. Windows Kernel-Mode Driver (WDK) — Graceful Fallback if WDK Not Installed
# ------------------------------------------------------------------------------
set(CHORNOBYL_WDK_ROOT "$ENV{WDKContentRoot}" CACHE PATH "Path to Windows Driver Kit (WDK)")
find_path(WDK_KM_INCLUDE_DIR
    NAMES ntddk.h
    HINTS
        "${CHORNOBYL_WDK_ROOT}/Include"
        "C:/Program Files (x86)/Windows Kits/10/Include"
    PATH_SUFFIXES km
)

if(WIN32 AND WDK_KM_INCLUDE_DIR)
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

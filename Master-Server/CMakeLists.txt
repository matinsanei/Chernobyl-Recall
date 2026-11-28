cmake_minimum_required(VERSION 3.24)

# ------------------------------------------------------------------------------
# ChornobylMasterServer — Multi-Lobby Master Server & Matchmaker
# ------------------------------------------------------------------------------
add_executable(ChornobylMasterServer
    "${CMAKE_CURRENT_SOURCE_DIR}/src/main.cpp"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/MasterServerCore.cpp"
)

target_include_directories(ChornobylMasterServer PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/include"
    $<$<BOOL:${enet_SOURCE_DIR}>:${enet_SOURCE_DIR}/include>
)

target_link_libraries(ChornobylMasterServer PRIVATE Chornobyl::Shared enet)

if(MSVC)
    target_compile_options(ChornobylMasterServer PRIVATE /W4 /WX /permissive- /Zc:__cplusplus)
else()
    target_compile_options(ChornobylMasterServer PRIVATE -Wall -Wextra -Wpedantic -Werror)
endif()

if(WIN32)
    target_link_libraries(ChornobylMasterServer PRIVATE ws2_32 winmm)
endif()

set_target_properties(ChornobylMasterServer PROPERTIES
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/master"
)

#include "NetworkPackets.hpp"

#ifdef _WIN32
#include <Windows.h>

BOOL APIENTRY DllMain(HMODULE hModule, DWORD ul_reason_for_call, LPVOID /*lpReserved*/) {
    if (ul_reason_for_call == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(hModule);
        // UE4SS C++ Mod initialization entry point will register hooks here.
    }
    return TRUE;
}
#endif

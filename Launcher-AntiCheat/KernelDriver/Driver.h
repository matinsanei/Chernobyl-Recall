#pragma once

#ifdef _KERNEL_MODE
#include <ntddk.h>
#else
#include <Windows.h>
#include <winioctl.h>
#endif

#define CHERNOBYL_AC_DEVICE_NAME   L"\\Device\\ChernobylAC"
#define CHERNOBYL_AC_SYMLINK_NAME  L"\\DosDevices\\ChernobylAC"
#define CHERNOBYL_AC_USER_PATH     L"\\\\.\\ChernobylAC"
#define CHERNOBYL_AC_ALTITUDE      L"321450"
#define CHERNOBYL_POOL_TAG         'CARC'

#ifndef CHERNOBYL_BUILD_SALT
#define CHERNOBYL_BUILD_SALT 0x43525F4445565F31ULL
#endif

// IOCTL definitions (METHOD_BUFFERED)
#define IOCTL_AC_REGISTER_PID \
    CTL_CODE(FILE_DEVICE_UNKNOWN, 0x800, METHOD_BUFFERED, FILE_ANY_ACCESS)

#define IOCTL_AC_CHALLENGE \
    CTL_CODE(FILE_DEVICE_UNKNOWN, 0x801, METHOD_BUFFERED, FILE_ANY_ACCESS)

#define IOCTL_AC_UNREGISTER \
    CTL_CODE(FILE_DEVICE_UNKNOWN, 0x802, METHOD_BUFFERED, FILE_ANY_ACCESS)

#pragma pack(push, 1)

typedef struct _AC_REGISTER_PID_REQUEST {
    ULONG     TargetPid;
    ULONGLONG SessionNonce;
} AC_REGISTER_PID_REQUEST, *PAC_REGISTER_PID_REQUEST;

typedef struct _AC_CHALLENGE_REQUEST {
    ULONGLONG TimestampMs;
    ULONGLONG ChallengeNonce;
} AC_CHALLENGE_REQUEST, *PAC_CHALLENGE_REQUEST;

typedef struct _AC_CHALLENGE_RESPONSE {
    UCHAR     ModuleDigest[32];
    ULONG     ProtectedPid;
    ULONGLONG BuildSalt;
    BOOLEAN   CallbackActive;
} AC_CHALLENGE_RESPONSE, *PAC_CHALLENGE_RESPONSE;

#pragma pack(pop)

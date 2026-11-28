#include "Driver.h"

// Process & Thread access rights to strip from unauthorized external handles
#define AC_PROCESS_VM_OPERATION 0x0008
#define AC_PROCESS_VM_READ      0x0010
#define AC_PROCESS_VM_WRITE     0x0020
#define AC_THREAD_SUSPEND_RESUME 0x0002
#define AC_THREAD_GET_CONTEXT    0x0008
#define AC_THREAD_SET_CONTEXT    0x0010

typedef struct _AC_DRIVER_STATE {
    PDEVICE_OBJECT DeviceObject;
    PVOID          ObCallbackHandle;
    volatile LONG  ProtectedPid;
    volatile LONG  LauncherPid;
    BOOLEAN        CallbackRegistered;
} AC_DRIVER_STATE;

static AC_DRIVER_STATE g_State = { 0 };

DRIVER_INITIALIZE DriverEntry;
DRIVER_UNLOAD     DriverUnload;

_Dispatch_type_(IRP_MJ_CREATE)
_Dispatch_type_(IRP_MJ_CLOSE)
static NTSTATUS DispatchCreateClose(PDEVICE_OBJECT DeviceObject, PIRP Irp);

_Dispatch_type_(IRP_MJ_DEVICE_CONTROL)
static NTSTATUS DispatchDeviceControl(PDEVICE_OBJECT DeviceObject, PIRP Irp);

static OB_PREOP_CALLBACK_STATUS PreOperationCallback(
    PVOID RegistrationContext,
    POB_PRE_OPERATION_INFORMATION OperationInformation
);

static VOID ComputeKernelChallengeDigest(
    ULONGLONG TimestampMs,
    ULONGLONG ChallengeNonce,
    UCHAR OutDigest[32]
) {
    ULONGLONG lanes[4];
    lanes[0] = TimestampMs ^ CHORNOBYL_BUILD_SALT;
    lanes[1] = ChallengeNonce ^ 0x9E3779B97F4A7C15ULL;
    lanes[2] = (ULONGLONG)(ULONG_PTR)g_State.DeviceObject ^ CHORNOBYL_BUILD_SALT;
    lanes[3] = (ULONGLONG)InterlockedCompareExchange(&g_State.ProtectedPid, 0, 0);

    for (ULONG r = 0; r < 4; ++r) {
        lanes[r] ^= lanes[r] >> 30;
        lanes[r] *= 0xBF58476D1CE4E5B9ULL;
        lanes[r] ^= lanes[r] >> 27;
        lanes[r] *= 0x94D049BB133111EBULL;
        lanes[r] ^= lanes[r] >> 31;
    }

    RtlCopyMemory(OutDigest, lanes, 32);
}

static OB_PREOP_CALLBACK_STATUS PreOperationCallback(
    PVOID RegistrationContext,
    POB_PRE_OPERATION_INFORMATION OperationInformation
) {
    UNREFERENCED_PARAMETER(RegistrationContext);

    // Never strip kernel-mode handles.
    if (OperationInformation->KernelHandle) {
        return OB_PREOP_SUCCESS;
    }

    const LONG protectedPid = InterlockedCompareExchange(&g_State.ProtectedPid, 0, 0);
    if (protectedPid == 0) {
        return OB_PREOP_SUCCESS;
    }

    const ULONG callerPid = HandleToULong(PsGetCurrentProcessId());
    const LONG launcherPid = InterlockedCompareExchange(&g_State.LauncherPid, 0, 0);

    // Allow the protected game process and verified launcher.
    if (callerPid == (ULONG)protectedPid || callerPid == (ULONG)launcherPid) {
        return OB_PREOP_SUCCESS;
    }

    if (OperationInformation->ObjectType == *PsProcessType) {
        PEPROCESS targetProcess = (PEPROCESS)OperationInformation->Object;
        const ULONG targetPid = HandleToULong(PsGetProcessId(targetProcess));
        if (targetPid == (ULONG)protectedPid) {
            const ACCESS_MASK stripMask = (AC_PROCESS_VM_OPERATION | AC_PROCESS_VM_READ | AC_PROCESS_VM_WRITE);
            if (OperationInformation->Operation == OB_OPERATION_HANDLE_CREATE) {
                OperationInformation->Parameters->CreateHandleInformation.DesiredAccess &= ~stripMask;
            } else if (OperationInformation->Operation == OB_OPERATION_HANDLE_DUPLICATE) {
                OperationInformation->Parameters->DuplicateHandleInformation.DesiredAccess &= ~stripMask;
            }
        }
    } else if (OperationInformation->ObjectType == *PsThreadType) {
        PETHREAD targetThread = (PETHREAD)OperationInformation->Object;
        PEPROCESS ownerProcess = IoThreadToProcess(targetThread);
        const ULONG targetPid = HandleToULong(PsGetProcessId(ownerProcess));
        if (targetPid == (ULONG)protectedPid) {
            const ACCESS_MASK stripMask = (AC_THREAD_SUSPEND_RESUME | AC_THREAD_GET_CONTEXT | AC_THREAD_SET_CONTEXT);
            if (OperationInformation->Operation == OB_OPERATION_HANDLE_CREATE) {
                OperationInformation->Parameters->CreateHandleInformation.DesiredAccess &= ~stripMask;
            } else if (OperationInformation->Operation == OB_OPERATION_HANDLE_DUPLICATE) {
                OperationInformation->Parameters->DuplicateHandleInformation.DesiredAccess &= ~stripMask;
            }
        }
    }

    return OB_PREOP_SUCCESS;
}

static NTSTATUS DispatchCreateClose(PDEVICE_OBJECT DeviceObject, PIRP Irp) {
    UNREFERENCED_PARAMETER(DeviceObject);
    Irp->IoStatus.Status = STATUS_SUCCESS;
    Irp->IoStatus.Information = 0;
    IoCompleteRequest(Irp, IO_NO_INCREMENT);
    return STATUS_SUCCESS;
}

static NTSTATUS DispatchDeviceControl(PDEVICE_OBJECT DeviceObject, PIRP Irp) {
    UNREFERENCED_PARAMETER(DeviceObject);

    PIO_STACK_LOCATION stack = IoGetCurrentIrpStackLocation(Irp);
    NTSTATUS status = STATUS_INVALID_DEVICE_REQUEST;
    ULONG_PTR info = 0;

    const ULONG code = stack->Parameters.DeviceIoControl.IoControlCode;
    const ULONG inLen = stack->Parameters.DeviceIoControl.InputBufferLength;
    const ULONG outLen = stack->Parameters.DeviceIoControl.OutputBufferLength;
    PVOID buffer = Irp->AssociatedIrp.SystemBuffer;

    if (code == IOCTL_AC_REGISTER_PID) {
        if (inLen < sizeof(AC_REGISTER_PID_REQUEST) || buffer == NULL) {
            status = STATUS_BUFFER_TOO_SMALL;
        } else {
            PAC_REGISTER_PID_REQUEST req = (PAC_REGISTER_PID_REQUEST)buffer;
            InterlockedExchange(&g_State.ProtectedPid, (LONG)req->TargetPid);
            InterlockedExchange(&g_State.LauncherPid, (LONG)HandleToULong(PsGetCurrentProcessId()));
            status = STATUS_SUCCESS;
        }
    } else if (code == IOCTL_AC_CHALLENGE) {
        if (inLen < sizeof(AC_CHALLENGE_REQUEST) || outLen < sizeof(AC_CHALLENGE_RESPONSE) || buffer == NULL) {
            status = STATUS_BUFFER_TOO_SMALL;
        } else {
            AC_CHALLENGE_REQUEST reqCopy;
            RtlCopyMemory(&reqCopy, buffer, sizeof(AC_CHALLENGE_REQUEST));

            PAC_CHALLENGE_RESPONSE resp = (PAC_CHALLENGE_RESPONSE)ExAllocatePool2(
                POOL_FLAG_NON_PAGED,
                sizeof(AC_CHALLENGE_RESPONSE),
                CHORNOBYL_POOL_TAG
            );
            if (resp == NULL) {
                status = STATUS_INSUFFICIENT_RESOURCES;
            } else {
                ComputeKernelChallengeDigest(reqCopy.TimestampMs, reqCopy.ChallengeNonce, resp->ModuleDigest);
                resp->ProtectedPid   = (ULONG)InterlockedCompareExchange(&g_State.ProtectedPid, 0, 0);
                resp->BuildSalt      = CHORNOBYL_BUILD_SALT;
                resp->CallbackActive = g_State.CallbackRegistered;

                RtlCopyMemory(buffer, resp, sizeof(AC_CHALLENGE_RESPONSE));
                ExFreePoolWithTag(resp, CHORNOBYL_POOL_TAG);
                status = STATUS_SUCCESS;
                info = sizeof(AC_CHALLENGE_RESPONSE);
            }
        }
    } else if (code == IOCTL_AC_UNREGISTER) {
        InterlockedExchange(&g_State.ProtectedPid, 0);
        status = STATUS_SUCCESS;
    }

    Irp->IoStatus.Status = status;
    Irp->IoStatus.Information = info;
    IoCompleteRequest(Irp, IO_NO_INCREMENT);
    return status;
}

VOID DriverUnload(PDRIVER_OBJECT DriverObject) {
    UNREFERENCED_PARAMETER(DriverObject);

    if (g_State.CallbackRegistered && g_State.ObCallbackHandle != NULL) {
        ObUnRegisterCallbacks(g_State.ObCallbackHandle);
        g_State.ObCallbackHandle = NULL;
        g_State.CallbackRegistered = FALSE;
    }

    UNICODE_STRING symLink;
    RtlInitUnicodeString(&symLink, CHORNOBYL_AC_SYMLINK_NAME);
    IoDeleteSymbolicLink(&symLink);

    if (g_State.DeviceObject != NULL) {
        IoDeleteDevice(g_State.DeviceObject);
        g_State.DeviceObject = NULL;
    }
}

NTSTATUS DriverEntry(PDRIVER_OBJECT DriverObject, PUNICODE_STRING RegistryPath) {
    UNREFERENCED_PARAMETER(RegistryPath);

    UNICODE_STRING devName;
    UNICODE_STRING symLink;
    RtlInitUnicodeString(&devName, CHORNOBYL_AC_DEVICE_NAME);
    RtlInitUnicodeString(&symLink, CHORNOBYL_AC_SYMLINK_NAME);

    NTSTATUS status = IoCreateDevice(
        DriverObject,
        0,
        &devName,
        FILE_DEVICE_UNKNOWN,
        FILE_DEVICE_SECURE_OPEN,
        FALSE,
        &g_State.DeviceObject
    );
    if (!NT_SUCCESS(status)) {
        return status;
    }

    status = IoCreateSymbolicLink(&symLink, &devName);
    if (!NT_SUCCESS(status)) {
        IoDeleteDevice(g_State.DeviceObject);
        g_State.DeviceObject = NULL;
        return status;
    }

    DriverObject->MajorFunction[IRP_MJ_CREATE]         = DispatchCreateClose;
    DriverObject->MajorFunction[IRP_MJ_CLOSE]          = DispatchCreateClose;
    DriverObject->MajorFunction[IRP_MJ_DEVICE_CONTROL] = DispatchDeviceControl;
    DriverObject->DriverUnload                         = DriverUnload;

    OB_OPERATION_REGISTRATION opRegs[2];
    RtlZeroMemory(opRegs, sizeof(opRegs));

    opRegs[0].ObjectType   = PsProcessType;
    opRegs[0].Operations   = OB_OPERATION_HANDLE_CREATE | OB_OPERATION_HANDLE_DUPLICATE;
    opRegs[0].PreOperation = PreOperationCallback;

    opRegs[1].ObjectType   = PsThreadType;
    opRegs[1].Operations   = OB_OPERATION_HANDLE_CREATE | OB_OPERATION_HANDLE_DUPLICATE;
    opRegs[1].PreOperation = PreOperationCallback;

    OB_CALLBACK_REGISTRATION cbReg;
    RtlZeroMemory(&cbReg, sizeof(cbReg));
    cbReg.Version                    = OB_FLT_REGISTRATION_VERSION;
    cbReg.OperationRegistrationCount = 2;
    cbReg.OperationRegistration      = opRegs;
    RtlInitUnicodeString(&cbReg.Altitude, CHORNOBYL_AC_ALTITUDE);

    status = ObRegisterCallbacks(&cbReg, &g_State.ObCallbackHandle);
    if (!NT_SUCCESS(status)) {
        IoDeleteSymbolicLink(&symLink);
        IoDeleteDevice(g_State.DeviceObject);
        g_State.DeviceObject = NULL;
        return status;
    }

    g_State.CallbackRegistered = TRUE;
    return STATUS_SUCCESS;
}

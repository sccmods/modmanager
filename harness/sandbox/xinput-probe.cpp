// TEST-ONLY x86 xinput1_3.dll proxy for disposable Windows Sandbox runs.
// Not packaged with the manager or mods. Never deploy it on a host install.
//
// Build: harness\sandbox\xinput-probe.bat
//   -> out\sandbox-prod-validation\xinput-probe\xinput1_3.dll
//
// Activation (checked on every user-0 call, nothing is read at load time):
//   C:\SCC-Test\sandbox.marker    must exist, and
//   C:\SCC-Test\xinput-state.bin  must exist.
// If either is missing, every export forwards unchanged to the real
// <GetSystemDirectory>\xinput1_3.dll (SysWOW64 for this x86 DLL). That DLL is
// loaded lazily on first call, never in DllMain. If it is missing, forwarded
// calls report ERROR_DEVICE_NOT_CONNECTED and XInputEnable does nothing.
//
// While active, only XInput user index 0 is simulated. Indices 1-3 and
// XUSER_INDEX_ANY still go to the real DLL, and a real pad at index 0 is hidden.
//
// xinput-state.bin is 16 bytes, little-endian:
//   +0  uint32 connected     0 = unplugged (ERROR_DEVICE_NOT_CONNECTED), else plugged in
//   +4  uint16 buttons       XINPUT_GAMEPAD_* bits (DPAD_UP 0x0001 .. Y 0x8000,
//                            START 0x0010, BACK 0x0020, GUIDE 0x0400 for GetStateEx only)
//   +6  uint8  leftTrigger   0..255
//   +7  uint8  rightTrigger  0..255
//   +8  int16  thumbLX, +10 thumbLY, +12 thumbRX, +14 thumbRY   (-32768..32767)
// Update it by overwriting the 16 bytes in place. Don't delete and recreate it:
// a missing file means inactive, so the game would briefly see the real DLL.
// A file that is locked or shorter than 16 bytes keeps the last good state, so a
// write in progress never looks like an unplug.
// dwPacketNumber goes up whenever the 16 bytes change.
//
// While active, XInputSetState on user 0 overwrites C:\SCC-Test\xinput-rumble.bin
// (8 bytes: uint32 count of changes, uint16 left motor, uint16 right motor), but
// only when the speeds change. Nothing else is written.
// XInputEnable(FALSE) is forwarded, and the simulated pad then reports zero input
// (still connected) until it is enabled again, like the real DLL.
// The simulated pad reports gamepad capabilities, a wired full battery, no audio
// device GUIDs, and no keystrokes (XInputGetKeystroke returns ERROR_EMPTY).

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

namespace {

struct Gamepad {
    WORD wButtons;
    BYTE bLeftTrigger, bRightTrigger;
    SHORT sThumbLX, sThumbLY, sThumbRX, sThumbRY;
};
struct State { DWORD dwPacketNumber; Gamepad Gamepad; };
struct Vibration { WORD wLeftMotorSpeed, wRightMotorSpeed; };
struct Capabilities { BYTE Type, SubType; WORD Flags; Gamepad Gamepad; Vibration Vibration; };
struct Battery { BYTE BatteryType, BatteryLevel; };
struct Keystroke { WORD VirtualKey; WCHAR Unicode; WORD Flags; BYTE UserIndex, HidCode; };

#pragma pack(push, 1)
struct Command {
    DWORD connected;
    WORD buttons;
    BYTE leftTrigger, rightTrigger;
    SHORT lx, ly, rx, ry;
};
#pragma pack(pop)
static_assert(sizeof(Command) == 16, "state file layout");
static_assert(sizeof(State) == 16, "XINPUT_STATE layout");
static_assert(sizeof(Capabilities) == 20, "XINPUT_CAPABILITIES layout");

const WCHAR kMarker[] = L"C:\\SCC-Test\\sandbox.marker";
const WCHAR kStateFile[] = L"C:\\SCC-Test\\xinput-state.bin";
const WCHAR kRumbleFile[] = L"C:\\SCC-Test\\xinput-rumble.bin";
const WORD kGuide = 0x0400;

// ---- real DLL, loaded lazily -------------------------------------------------

HMODULE volatile g_real = nullptr;
LONG volatile g_realTried = 0;
HMODULE g_self = nullptr;

HMODULE Real() {
    if (g_realTried) return g_real;
    WCHAR path[MAX_PATH];
    UINT n = GetSystemDirectoryW(path, MAX_PATH - 20);
    HMODULE h = nullptr;
    if (n && n < MAX_PATH - 20) {
        lstrcatW(path, L"\\xinput1_3.dll");
        h = LoadLibraryW(path);
        if (h == g_self) { FreeLibrary(h); h = nullptr; }  // never forward to ourselves
    }
    if (InterlockedCompareExchangePointer((PVOID volatile*)&g_real, h, nullptr) != nullptr && h)
        FreeLibrary(h);  // another thread won; drop our extra reference
    InterlockedExchange(&g_realTried, 1);
    return g_real;
}

FARPROC RealProc(LPCSTR nameOrOrdinal) {
    HMODULE h = Real();
    return h ? GetProcAddress(h, nameOrOrdinal) : nullptr;
}

#define FORWARD(type, ordinal, ...)                                       \
    do {                                                                  \
        auto fn = reinterpret_cast<type>(RealProc(MAKEINTRESOURCEA(ordinal))); \
        return fn ? fn(__VA_ARGS__) : ERROR_DEVICE_NOT_CONNECTED;         \
    } while (0)

// ---- simulated user 0 --------------------------------------------------------

CRITICAL_SECTION g_lock;
bool g_haveGood = false;
Command g_last = {};
DWORD g_packet = 0;
bool g_enabled = true;
Vibration g_rumble = {};
DWORD g_rumbleCount = 0;

bool Missing(DWORD err) { return err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND; }

// Returns false when the probe is inactive (forward to the real DLL).
// Otherwise fills *out with the current command.
bool Poll(Command* out) {
    if (GetFileAttributesW(kMarker) == INVALID_FILE_ATTRIBUTES) return false;  // strict
    HANDLE f = CreateFileW(kStateFile, GENERIC_READ,
                           FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                           OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE && Missing(GetLastError())) return false;
    Command cmd = {};
    DWORD got = 0;
    bool ok = f != INVALID_HANDLE_VALUE && ReadFile(f, &cmd, sizeof cmd, &got, nullptr) &&
              got == sizeof cmd;
    if (f != INVALID_HANDLE_VALUE) CloseHandle(f);

    EnterCriticalSection(&g_lock);
    if (ok) {
        if (!g_haveGood || memcmp(&cmd, &g_last, sizeof cmd) != 0) ++g_packet;
        g_last = cmd;
        g_haveGood = true;
    }
    // Locked or short file: keep the last good state (unplugged if there is none).
    *out = g_haveGood ? g_last : Command{};
    LeaveCriticalSection(&g_lock);
    return true;
}

DWORD SimState(State* s, bool ex, bool* active) {
    Command cmd;
    *active = Poll(&cmd);
    if (!*active) return 0;
    if (!cmd.connected) return ERROR_DEVICE_NOT_CONNECTED;
    if (!s) return ERROR_BAD_ARGUMENTS;
    EnterCriticalSection(&g_lock);
    bool enabled = g_enabled;
    DWORD packet = g_packet;
    LeaveCriticalSection(&g_lock);
    ZeroMemory(s, sizeof *s);
    s->dwPacketNumber = packet;
    if (enabled) {
        s->Gamepad.wButtons = ex ? cmd.buttons : WORD(cmd.buttons & ~kGuide);
        s->Gamepad.bLeftTrigger = cmd.leftTrigger;
        s->Gamepad.bRightTrigger = cmd.rightTrigger;
        s->Gamepad.sThumbLX = cmd.lx;
        s->Gamepad.sThumbLY = cmd.ly;
        s->Gamepad.sThumbRX = cmd.rx;
        s->Gamepad.sThumbRY = cmd.ry;
    }
    return ERROR_SUCCESS;
}

// Active and connected: returns ERROR_SUCCESS. Active and unplugged: not connected.
// Inactive: *active = false.
DWORD SimPresent(bool* active) {
    Command cmd;
    *active = Poll(&cmd);
    return *active && !cmd.connected ? ERROR_DEVICE_NOT_CONNECTED : ERROR_SUCCESS;
}

void RecordRumble(const Vibration& v) {
    EnterCriticalSection(&g_lock);
    bool changed = v.wLeftMotorSpeed != g_rumble.wLeftMotorSpeed ||
                   v.wRightMotorSpeed != g_rumble.wRightMotorSpeed;
    BYTE rec[8];
    if (changed) {
        g_rumble = v;
        ++g_rumbleCount;
        memcpy(rec, &g_rumbleCount, 4);
        memcpy(rec + 4, &v, 4);
    }
    LeaveCriticalSection(&g_lock);
    if (!changed) return;
    HANDLE f = CreateFileW(kRumbleFile, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_DELETE,
                           nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE) return;
    DWORD wrote;
    WriteFile(f, rec, sizeof rec, &wrote, nullptr);
    CloseHandle(f);
}

}  // namespace

// ---- exports (names and ordinals are assigned in xinput-probe.def) -----------

extern "C" {

DWORD WINAPI Probe_GetState(DWORD user, State* s) {
    if (user == 0) {
        bool active;
        DWORD r = SimState(s, false, &active);
        if (active) return r;
    }
    FORWARD(DWORD(WINAPI*)(DWORD, State*), 2, user, s);
}

DWORD WINAPI Probe_GetStateEx(DWORD user, State* s) {
    if (user == 0) {
        bool active;
        DWORD r = SimState(s, true, &active);
        if (active) return r;
    }
    FORWARD(DWORD(WINAPI*)(DWORD, State*), 100, user, s);
}

DWORD WINAPI Probe_SetState(DWORD user, Vibration* v) {
    if (user == 0) {
        bool active;
        DWORD r = SimPresent(&active);
        if (active) {
            if (r != ERROR_SUCCESS) return r;
            if (!v) return ERROR_BAD_ARGUMENTS;
            EnterCriticalSection(&g_lock);
            bool enabled = g_enabled;
            LeaveCriticalSection(&g_lock);
            if (enabled) RecordRumble(*v);
            return ERROR_SUCCESS;
        }
    }
    FORWARD(DWORD(WINAPI*)(DWORD, Vibration*), 3, user, v);
}

DWORD WINAPI Probe_GetCapabilities(DWORD user, DWORD flags, Capabilities* c) {
    if (user == 0) {
        bool active;
        DWORD r = SimPresent(&active);
        if (active) {
            if (r != ERROR_SUCCESS) return r;
            if (!c || (flags & ~1u)) return ERROR_BAD_ARGUMENTS;
            ZeroMemory(c, sizeof *c);
            c->Type = 1;     // XINPUT_DEVTYPE_GAMEPAD
            c->SubType = 1;  // XINPUT_DEVSUBTYPE_GAMEPAD
            c->Gamepad.wButtons = 0xF3FF;
            c->Gamepad.bLeftTrigger = c->Gamepad.bRightTrigger = 0xFF;
            c->Gamepad.sThumbLX = c->Gamepad.sThumbLY = -64;
            c->Gamepad.sThumbRX = c->Gamepad.sThumbRY = -64;
            c->Vibration.wLeftMotorSpeed = c->Vibration.wRightMotorSpeed = 0xFF;
            return ERROR_SUCCESS;
        }
    }
    FORWARD(DWORD(WINAPI*)(DWORD, DWORD, Capabilities*), 4, user, flags, c);
}

void WINAPI Probe_Enable(BOOL enable) {
    EnterCriticalSection(&g_lock);
    g_enabled = enable != FALSE;
    if (!g_enabled) g_rumble = {};  // the real DLL stops vibration when disabled
    LeaveCriticalSection(&g_lock);
    auto fn = reinterpret_cast<void(WINAPI*)(BOOL)>(RealProc(MAKEINTRESOURCEA(5)));
    if (fn) fn(enable);
}

DWORD WINAPI Probe_GetDSoundAudioDeviceGuids(DWORD user, GUID* render, GUID* capture) {
    if (user == 0) {
        bool active;
        DWORD r = SimPresent(&active);
        if (active) {
            if (r != ERROR_SUCCESS) return r;
            if (!render || !capture) return ERROR_BAD_ARGUMENTS;
            ZeroMemory(render, sizeof *render);  // GUID_NULL: no headset
            ZeroMemory(capture, sizeof *capture);
            return ERROR_SUCCESS;
        }
    }
    FORWARD(DWORD(WINAPI*)(DWORD, GUID*, GUID*), 6, user, render, capture);
}

DWORD WINAPI Probe_GetBatteryInformation(DWORD user, BYTE devType, Battery* b) {
    if (user == 0) {
        bool active;
        DWORD r = SimPresent(&active);
        if (active) {
            if (r != ERROR_SUCCESS) return r;
            if (!b) return ERROR_BAD_ARGUMENTS;
            bool pad = devType == 0;          // BATTERY_DEVTYPE_GAMEPAD
            b->BatteryType = pad ? 1 : 0;     // WIRED : DISCONNECTED (no headset)
            b->BatteryLevel = pad ? 3 : 0;    // FULL : EMPTY
            return ERROR_SUCCESS;
        }
    }
    FORWARD(DWORD(WINAPI*)(DWORD, BYTE, Battery*), 7, user, devType, b);
}

DWORD WINAPI Probe_GetKeystroke(DWORD user, DWORD reserved, Keystroke* k) {
    if (user == 0) {
        bool active;
        DWORD r = SimPresent(&active);
        if (active) {
            if (r != ERROR_SUCCESS) return r;
            return k ? ERROR_EMPTY : ERROR_BAD_ARGUMENTS;
        }
    }
    FORWARD(DWORD(WINAPI*)(DWORD, DWORD, Keystroke*), 8, user, reserved, k);
}

// Undocumented guide-button and power exports: forwarded as-is, never simulated.
DWORD WINAPI Probe_WaitForGuideButton(DWORD user, DWORD flags, void* overlapped) {
    FORWARD(DWORD(WINAPI*)(DWORD, DWORD, void*), 101, user, flags, overlapped);
}
DWORD WINAPI Probe_CancelGuideButtonWait(DWORD user) {
    FORWARD(DWORD(WINAPI*)(DWORD), 102, user);
}
DWORD WINAPI Probe_PowerOffController(DWORD user) {
    FORWARD(DWORD(WINAPI*)(DWORD), 103, user);
}

}  // extern "C"

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, LPVOID) {
    if (reason == DLL_PROCESS_ATTACH) {
        g_self = inst;
        DisableThreadLibraryCalls(inst);
        InitializeCriticalSection(&g_lock);
    }
    return TRUE;
}

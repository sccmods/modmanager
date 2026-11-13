// ConvictionSurround - Ultimate ASI Loader plugin for Splinter Cell: Conviction (PC, Conviction_game.exe 1.04).
//
// Fixes the main menu's Audio Settings forgetting "5.1 Surround" (you pick 5.1, leave, come back: 2.0).
//
// Cause (menu.umd flash\ingame\3d_mainmenu_1024.gfx, AudioPage input handler, AVM1 @0x35265):
//   when the highlighted row changes (arrow keys / mouse hover) the script sends
//       SetAudioSetting "INDEX=<new row> VALUE=" + convertToEngineValue(Slider(row).getValue())
//   without checking that the row is a slider. On the 5.1 (row 0) and 2.0 (row 2) radio rows the cast
//   gives null, so the value is (undefined/100 - 1) * 96 = NaN and the string is "VALUE=NaN".
//   The in-game pause menu (3d_sp_pause.gfx) checks InstanceOf Slider first and has no such bug.
//
// Engine side (Flash command handler 0xD8B1D9, SetAudioSetting branch 0xD8BB36):
//   INDEX 0 / 2  -> Parse(args, "VALUE=", int&) at 0xD8BC42 -> setting 5 (5.1 on/off) via 0x4D7C29
//                   -> UDareAudioSubsystem vtable +0x174 -> Dare SetSpeakerMode(on ? 2 : 1) 0xB587B0
//   INDEX 4..6   -> Parse(args, "VALUE=", float&) at 0xD8BC04 -> volumes (settings 7..9)
//   INDEX 7      -> Parse(args, "VALUE=", float&) at 0xD8BBBD -> preset (setting 6)
//   Parse (0x443E52 int / 0x443E1C float) = appStrfind (0x4439C0) + atoi / atof and returns 1 whenever
//   the key exists, so "NaN" is accepted as 0: 5.1 is switched off just by moving the highlight.
//
// Fix: the three Parse calls above are redirected to strict versions that refuse a VALUE that does not
// start with a number. The handler then skips the command, exactly as for a missing VALUE=. Real
// clicks send "VALUE=1" / "VALUE=0" and slider moves send numbers, so they pass unchanged.
//
// Every patched call is checked against its expected bytes first; on any mismatch it is left alone.
// The calls are redirected even with Enabled=0; the strict versions then just call the original Parse,
// so ConvictionReload can switch the fix on and off while the game runs.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdarg.h>
#include <string.h>
#include <share.h>

namespace {

constexpr DWORD FN_ParseInt = 0x00443E52;     // int __cdecl(const char* stream, const char* key, int* out)
constexpr DWORD FN_ParseFloat = 0x00443E1C;   // int __cdecl(const char* stream, const char* key, float* out)
constexpr DWORD FN_Strfind = 0x004439C0;      // const char* __cdecl(const char* s, const char* find), case-insensitive
constexpr DWORD FN_FlashCommand = 0x00D8B1D9; // only checked

struct Site {
    DWORD call;       // address of the E8 call
    DWORD target;     // expected callee
    bool isFloat;
    const char* what;
};
constexpr Site kSites[] = {
    {0x00D8BC42, FN_ParseInt, false, "5.1 / 2.0 radio (INDEX 0/2)"},
    {0x00D8BC04, FN_ParseFloat, true, "volume sliders (INDEX 4-6)"},
    {0x00D8BBBD, FN_ParseFloat, true, "preset (INDEX 7)"},
};

char g_dir[MAX_PATH];
char g_ini[MAX_PATH];
volatile bool g_log = true;
volatile bool g_enabled = true;
CRITICAL_SECTION g_logLock;

void Log(const char* fmt, ...) {
    if (!g_log) return;
    EnterCriticalSection(&g_logLock);
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%s\\.log", g_dir);
    CreateDirectoryA(path, nullptr);
    snprintf(path, sizeof path, "%s\\.log\\ConvictionSurround.log", g_dir);
    if (FILE* f = _fsopen(path, "a", _SH_DENYWR)) {
        SYSTEMTIME t;
        GetLocalTime(&t);
        fprintf(f, "[%02d:%02d:%02d.%03d] ", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
        va_list a;
        va_start(a, fmt);
        vfprintf(f, fmt, a);
        va_end(a);
        fputc('\n', f);
        fclose(f);
    }
    LeaveCriticalSection(&g_logLock);
}

using ParseIntFn = int(__cdecl*)(const char*, const char*, int*);
using ParseFloatFn = int(__cdecl*)(const char*, const char*, float*);
using StrfindFn = const char*(__cdecl*)(const char*, const char*);

bool IsDigit(char c) { return c >= '0' && c <= '9'; }

// Text after key, or nullptr if the key is missing.
const char* ValueText(const char* stream, const char* key) {
    if (!stream || !key) return nullptr;
    const char* f = reinterpret_cast<StrfindFn>(FN_Strfind)(stream, key);
    return f ? f + strlen(key) : nullptr;
}

bool LooksNumeric(const char* v, bool allowDot) {
    if (*v == '+' || *v == '-') ++v;
    if (IsDigit(*v)) return true;
    return allowDot && *v == '.' && IsDigit(v[1]);
}

void LogRefused(const char* stream) {
    static int n = 0;
    if (n < 200) Log("refused SetAudioSetting \"%.120s\" (VALUE is not a number)", stream);
    if (++n == 200) Log("(further refusals not logged)");
}

int __cdecl StrictParseInt(const char* stream, const char* key, int* out) {
    if (!g_enabled) return reinterpret_cast<ParseIntFn>(FN_ParseInt)(stream, key, out);
    const char* v = ValueText(stream, key);
    if (!v) return 0;
    if (!LooksNumeric(v, false)) {
        LogRefused(stream);
        return 0;
    }
    int ok = reinterpret_cast<ParseIntFn>(FN_ParseInt)(stream, key, out);
    if (ok) Log("SetAudioSetting \"%.120s\" -> 5.1 surround %s", stream, *out ? "ON" : "OFF");
    return ok;
}

int __cdecl StrictParseFloat(const char* stream, const char* key, float* out) {
    if (!g_enabled) return reinterpret_cast<ParseFloatFn>(FN_ParseFloat)(stream, key, out);
    const char* v = ValueText(stream, key);
    if (!v) return 0;
    if (!LooksNumeric(v, true)) {
        LogRefused(stream);
        return 0;
    }
    return reinterpret_cast<ParseFloatFn>(FN_ParseFloat)(stream, key, out);
}

bool ReadCall(DWORD at, DWORD* target) {
    const BYTE* p = reinterpret_cast<const BYTE*>(at);
    if (IsBadReadPtr(p, 5) || p[0] != 0xE8) return false;
    *target = at + 5 + *reinterpret_cast<const LONG*>(p + 1);
    return true;
}

bool WriteCall(DWORD at, const void* fn) {
    DWORD old;
    BYTE* p = reinterpret_cast<BYTE*>(at);
    if (!VirtualProtect(p, 5, PAGE_EXECUTE_READWRITE, &old)) return false;
    *reinterpret_cast<LONG*>(p + 1) = static_cast<LONG>(reinterpret_cast<DWORD>(fn) - (at + 5));
    VirtualProtect(p, 5, old, &old);
    FlushInstructionCache(GetCurrentProcess(), p, 5);
    return true;
}

void Install() {
    // The real guard is the call-target check below.
    const BYTE* h = reinterpret_cast<const BYTE*>(FN_FlashCommand);
    if (IsBadReadPtr(h, 1)) {
        Log("menu handler 0x%08X not readable: wrong exe, nothing patched", FN_FlashCommand);
        return;
    }
    int ok = 0;
    for (const Site& s : kSites) {
        DWORD t = 0;
        if (!ReadCall(s.call, &t)) {
            Log("0x%08X (%s): not a call, skipped", s.call, s.what);
            continue;
        }
        if (t != s.target) {
            Log("0x%08X (%s): calls 0x%08X, expected 0x%08X (another mod or a different exe), skipped", s.call,
                s.what, t, s.target);
            continue;
        }
        if (WriteCall(s.call, s.isFloat ? reinterpret_cast<const void*>(&StrictParseFloat)
                                        : reinterpret_cast<const void*>(&StrictParseInt))) {
            ++ok;
            Log("0x%08X (%s): strict VALUE parse installed", s.call, s.what);
        } else {
            Log("0x%08X (%s): VirtualProtect failed", s.call, s.what);
        }
    }
    Log("%d of %d sites patched", ok, (int)(sizeof kSites / sizeof kSites[0]));
}

void LoadConfig() {
    g_enabled = GetPrivateProfileIntA("Fix", "Enabled", 1, g_ini) != 0;
    g_log = GetPrivateProfileIntA("Fix", "Log", 1, g_ini) != 0;
}

}  // namespace

// Re-reads this mod's INI and applies every setting that can change while the game runs.
// Called by Conviction.Sync on the game thread whenever the INI changes. Returns 1.
// Both keys are read on every use (Enabled by the strict Parse calls, Log by Log()).
extern "C" __declspec(dllexport) int __cdecl ConvictionReload() {
    LoadConfig();
    Log("Settings reloaded (Conviction.Sync): Enabled=%d", g_enabled);
    return 1;
}

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, LPVOID) {
    if (reason != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(inst);
    InitializeCriticalSection(&g_logLock);
    GetModuleFileNameA(inst, g_dir, MAX_PATH);
    if (char* s = strrchr(g_dir, '\\')) *s = 0;
    snprintf(g_ini, sizeof g_ini, "%s\\ConvictionSurround.ini", g_dir);
    LoadConfig();
    Log("ConvictionSurround loaded (Enabled=%d)", g_enabled);
    Install();  // also with Enabled=0: the strict versions then pass every call straight through
    return TRUE;
}

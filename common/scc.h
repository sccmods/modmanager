// scc.h - helpers shared by the Splinter Cell: Conviction ASI mods (header-only).
//
// Mods are independent: everything about other mods (overlap checks, shared hook sites, the shared
// patch lock) lives here, never in a mod. A mod includes it after its system headers and pulls in
// what it uses by name:
//
//   #define SCC_LOG_LOCK        // optional: Log() serialises on g_logLock (the mod initialises it)
//   #include "scc.h"
//   using scc::g_log;
//   using scc::Log;
//
// Everything lives in namespace scc, so a mod that keeps its own variant of a helper is unaffected.
// ParseKey must stay exactly as it is: the mod manager's key list (manager/src/keys.rs) mirrors it.
#pragma once

#include <windows.h>
#include <ctype.h>
#include <share.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

namespace scc {

// ---------------------------------------------------------------------------------------------
// Shared state (one copy per mod: every mod is its own DLL)
// ---------------------------------------------------------------------------------------------
inline FILE* g_log = nullptr;      // the mod's log file (OpenLog), or null when logging is off
inline CRITICAL_SECTION g_logLock;  // with SCC_LOG_LOCK; InitializeCriticalSection before logging
inline char g_ini[MAX_PATH];       // full path of the mod's INI (ReadFloat, IniTime)
inline DWORD g_pid = 0;            // GetCurrentProcessId(), set by the mod (GameIsForeground)

// ---------------------------------------------------------------------------------------------
// Process / log
// ---------------------------------------------------------------------------------------------

// True when loaded into Conviction_game.exe (Ultimate ASI Loader also loads plugins elsewhere).
inline bool IsGameProcess() {
    char exe[MAX_PATH];
    GetModuleFileNameA(nullptr, exe, MAX_PATH);
    const char* name = strrchr(exe, '\\');
    name = name ? name + 1 : exe;
    return _stricmp(name, "Conviction_game.exe") == 0;
}

// Opens <dir>\.log\<name>.log for writing (truncated; others may read it), creating .log first.
// dir is the scripts folder the ASI sits in, without a trailing backslash.
inline FILE* OpenLog(const char* dir, const char* name) {
    char path[MAX_PATH];
    snprintf(path, sizeof(path), "%s\\.log", dir);  // logs go in scripts\.log
    CreateDirectoryA(path, nullptr);
    snprintf(path, sizeof(path), "%s\\.log\\%s.log", dir, name);
    return _fsopen(path, "w", _SH_DENYWR);
}

// One "[hh:mm:ss.mmm] text" line, flushed at once.
inline void Log(const char* fmt, ...) {
    if (!g_log) return;
#ifdef SCC_LOG_LOCK
    EnterCriticalSection(&g_logLock);
#endif
    SYSTEMTIME t;
    GetLocalTime(&t);
    fprintf(g_log, "[%02d:%02d:%02d.%03d] ", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
    va_list ap;
    va_start(ap, fmt);
    vfprintf(g_log, fmt, ap);
    va_end(ap);
    fputc('\n', g_log);
    fflush(g_log);
#ifdef SCC_LOG_LOCK
    LeaveCriticalSection(&g_logLock);
#endif
}

// ---------------------------------------------------------------------------------------------
// INI
// ---------------------------------------------------------------------------------------------

// A float from g_ini; def when the key is missing, empty or not a number.
inline float ReadFloat(const char* sec, const char* key, float def) {
    char buf[64];
    GetPrivateProfileStringA(sec, key, "", buf, sizeof(buf), g_ini);
    if (!buf[0]) return def;
    char* end = nullptr;
    float v = strtof(buf, &end);
    return end == buf ? def : v;
}

// Last-write time of g_ini (to notice edits while the game runs).
inline bool IniTime(FILETIME* out) {
    WIN32_FILE_ATTRIBUTE_DATA a;
    if (!GetFileAttributesExA(g_ini, GetFileExInfoStandard, &a)) return false;
    *out = a.ftLastWriteTime;
    return true;
}

// Strips leading blanks and trailing blanks / line ends in place.
inline void Trim(char* s) {
    char* p = s;
    while (*p == ' ' || *p == '\t') ++p;
    if (p != s) memmove(s, p, strlen(p) + 1);
    size_t n = strlen(s);
    while (n && (s[n - 1] == ' ' || s[n - 1] == '\t' || s[n - 1] == '\r' || s[n - 1] == '\n')) s[--n] = 0;
}

// ---------------------------------------------------------------------------------------------
// Keys
// ---------------------------------------------------------------------------------------------

// Virtual-key code from an INI value: a key name (F1..F24, A..Z, 0..9, NUMPAD0..9, PAGEUP, HOME,
// MOUSE4, LCTRL, "[" ...), or a number (0x.. hex or decimal). 0 = none / unbound.
inline int ParseKey(const char* s) {
    while (*s == ' ' || *s == '\t') ++s;
    if (!*s || *s == ';') return 0;
    if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) return (int)strtoul(s, nullptr, 16);
    size_t n = 0;
    while (s[n] && s[n] != ' ' && s[n] != '\t' && s[n] != ';') ++n;
    char w[32] = {};
    if (n >= sizeof(w)) return 0;
    for (size_t i = 0; i < n; ++i) w[i] = (char)toupper((unsigned char)s[i]);
    if (n == 1 && ((w[0] >= 'A' && w[0] <= 'Z') || (w[0] >= '0' && w[0] <= '9'))) return w[0];
    if (w[0] == 'F' && n >= 2 && n <= 3 && isdigit((unsigned char)w[1])) {
        int f = atoi(w + 1);
        if (f >= 1 && f <= 24) return VK_F1 + f - 1;
    }
    if (strncmp(w, "NUMPAD", 6) == 0 && n == 7 && isdigit((unsigned char)w[6])) return VK_NUMPAD0 + (w[6] - '0');
    struct Named { const char* name; int vk; };
    static const Named kNames[] = {
        {"NONE", 0}, {"PAGEUP", VK_PRIOR}, {"PGUP", VK_PRIOR}, {"PAGEDOWN", VK_NEXT}, {"PGDN", VK_NEXT},
        {"INSERT", VK_INSERT}, {"INS", VK_INSERT}, {"DELETE", VK_DELETE}, {"DEL", VK_DELETE},
        {"HOME", VK_HOME}, {"END", VK_END}, {"BACKSPACE", VK_BACK}, {"TAB", VK_TAB},
        {"PAUSE", VK_PAUSE}, {"SCROLLLOCK", VK_SCROLL}, {"CAPSLOCK", VK_CAPITAL}, {"UP", VK_UP},
        {"DOWN", VK_DOWN}, {"LEFT", VK_LEFT}, {"RIGHT", VK_RIGHT}, {"ADD", VK_ADD},
        {"SUBTRACT", VK_SUBTRACT}, {"MULTIPLY", VK_MULTIPLY}, {"DIVIDE", VK_DIVIDE}, {"DECIMAL", VK_DECIMAL},
        {"LALT", VK_LMENU}, {"RALT", VK_RMENU}, {"ALT", VK_MENU}, {"LCTRL", VK_LCONTROL},
        {"RCTRL", VK_RCONTROL}, {"CTRL", VK_CONTROL}, {"LSHIFT", VK_LSHIFT}, {"RSHIFT", VK_RSHIFT},
        {"SHIFT", VK_SHIFT}, {"MOUSE4", VK_XBUTTON1}, {"MOUSE5", VK_XBUTTON2}, {"MOUSE3", VK_MBUTTON},
        {"MMB", VK_MBUTTON}, {"[", VK_OEM_4}, {"]", VK_OEM_6}, {"-", VK_OEM_MINUS}, {"=", VK_OEM_PLUS},
        {",", VK_OEM_COMMA}, {".", VK_OEM_PERIOD}, {"/", VK_OEM_2}, {"`", VK_OEM_3},
    };
    for (const Named& k : kNames)
        if (strcmp(w, k.name) == 0) return k.vk;
    return (int)strtoul(s, nullptr, 0);
}

// True when the foreground window belongs to this process (g_pid): keys only act in the game.
inline bool GameIsForeground() {
    HWND w = GetForegroundWindow();
    DWORD pid = 0;
    if (w) GetWindowThreadProcessId(w, &pid);
    return pid == g_pid;
}

// ---------------------------------------------------------------------------------------------
// Third-party fixes that hook the same things (found by their files and imports, never their code)
// ---------------------------------------------------------------------------------------------

// Folder of the running exe, no trailing backslash.
inline void ExeDir(char* out, DWORD n) {
    GetModuleFileNameA(nullptr, out, n);
    if (char* s = strrchr(out, '\\')) *s = 0;
}

inline bool IsFile(const char* path) {
    DWORD a = GetFileAttributesA(path);
    return a != INVALID_FILE_ATTRIBUTES && !(a & FILE_ATTRIBUTE_DIRECTORY);
}

// ---------------------------------------------------------------------------------------------
// Language of text a mod shows outside the game's own UI (logs stay English)
// ---------------------------------------------------------------------------------------------
// Same codes, order and rule as the mod manager (manager/src/i18n.rs): the language picked there
// (<system>\.sccmodmanager\language), else Windows' UI language, else English. Text drawn by the
// game itself uses the game's own localization instead, whose fonts cover its language.
enum { kLangCount = 12 };
inline const char* const kLangCodes[kLangCount] = {"en", "fr", "it", "de", "es", "nb", "nl", "sv", "da", "ru", "uk", "zh"};

inline int LangFromId(LANGID id) {
    const WORD sub = id >> 10;
    switch (id & 0x3FF) {
    case 0x0C: return 1;   // fr
    case 0x10: return 2;   // it
    case 0x07: return 3;   // de
    case 0x0A: return 4;   // es
    case 0x14: return 5;   // nb (and Nynorsk)
    case 0x13: return 6;   // nl
    case 0x1D: return 7;   // sv
    case 0x06: return 8;   // da
    case 0x19: return 9;   // ru
    case 0x22: return 10;  // uk
    case 0x04: return sub == 0x02 || sub == 0x04 ? 11 : 0;  // simplified Chinese only
    default: return 0;
    }
}

// Index into kLangCodes; read once (the manager's choice applies from the next game start).
inline int Language() {
    static int lang = -1;
    if (lang >= 0) return lang;
    lang = LangFromId(GetUserDefaultUILanguage());
    char path[MAX_PATH];
    ExeDir(path, MAX_PATH);
    strcat_s(path, "\\.sccmodmanager\\language");
    if (FILE* f = _fsopen(path, "r", _SH_DENYNO)) {
        char code[8] = {};
        fgets(code, sizeof(code), f);
        fclose(f);
        for (int i = 0; i < kLangCount; ++i)
            if (_strnicmp(code, kLangCodes[i], 2) == 0) lang = i;
    }
    return lang;
}

// row[Language()] (UTF-8), or row[0] when that one is missing.
inline const char* Pick(const char* const (&row)[kLangCount]) {
    const char* s = row[Language()];
    return s && *s ? s : row[0];
}

// Fusion Fix installed (scripts\ or next to the exe) or loaded.
inline bool FusionFixPresent() {
    if (GetModuleHandleA("SplinterCellConviction.FusionFix.asi")) return true;
    char d[MAX_PATH], p[MAX_PATH];
    ExeDir(d, MAX_PATH);
    snprintf(p, sizeof(p), "%s\\scripts\\SplinterCellConviction.FusionFix.asi", d);
    if (IsFile(p)) return true;
    snprintf(p, sizeof(p), "%s\\SplinterCellConviction.FusionFix.asi", d);
    return IsFile(p);
}

// RVA -> offset in a PE file of `size` bytes, through its section table (0 = not in the file).
inline DWORD PeFileOffset(const IMAGE_NT_HEADERS32* nt, DWORD rva, DWORD size) {
    const IMAGE_SECTION_HEADER* sec = IMAGE_FIRST_SECTION(nt);
    for (WORD i = 0; i < nt->FileHeader.NumberOfSections; ++i) {
        DWORD va = sec[i].VirtualAddress;
        if (rva >= va && rva < va + sec[i].SizeOfRawData) {
            DWORD o = rva - va + sec[i].PointerToRawData;
            return o < size ? o : 0;
        }
    }
    return 0;
}

// systemdetection.dll next to the exe: 0 = the game's own (timestamp 0x4BABAC36) or missing,
// 1 = replaced by something else, 2 = replaced by a network fix (it imports winsock, or holds the
// "FusionFix" marker the mod manager detects scc-lan-fix by). why gets a short reason.
inline int SystemDetectionReplaced(char* why, size_t n) {
    char p[MAX_PATH];
    ExeDir(p, MAX_PATH);
    strncat_s(p, "\\systemdetection.dll", _TRUNCATE);
    snprintf(why, n, "original");
    HANDLE f = CreateFileA(p, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE) {
        snprintf(why, n, "missing");
        return 0;
    }
    DWORD size = GetFileSize(f, nullptr);
    HANDLE m = size && size < 64u * 1024 * 1024 ? CreateFileMappingA(f, nullptr, PAGE_READONLY, 0, 0, nullptr) : nullptr;
    const BYTE* b = m ? static_cast<const BYTE*>(MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0)) : nullptr;
    int r = 0;
    if (b) {
        __try {
            auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(b);
            auto nt = reinterpret_cast<const IMAGE_NT_HEADERS32*>(b + dos->e_lfanew);
            if (size < sizeof(*dos) || dos->e_magic != IMAGE_DOS_SIGNATURE || (DWORD)dos->e_lfanew > size - sizeof(*nt) ||
                nt->Signature != IMAGE_NT_SIGNATURE) {
                snprintf(why, n, "not a PE file");
                r = 1;
            } else if (nt->FileHeader.TimeDateStamp == 0x4BABAC36) {
                r = 0;
            } else {
                r = 1;
                snprintf(why, n, "timestamp %08lX, %lu bytes", nt->FileHeader.TimeDateStamp, size);
                const IMAGE_DATA_DIRECTORY& id = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
                DWORD o = id.VirtualAddress ? PeFileOffset(nt, id.VirtualAddress, size) : 0;
                for (int k = 0; o && k < 64 && o + sizeof(IMAGE_IMPORT_DESCRIPTOR) <= size; ++k, o += sizeof(IMAGE_IMPORT_DESCRIPTOR)) {
                    auto d = reinterpret_cast<const IMAGE_IMPORT_DESCRIPTOR*>(b + o);
                    if (!d->Name) break;
                    DWORD no = PeFileOffset(nt, d->Name, size);
                    if (!no) continue;
                    char dll[32] = {};
                    for (int i = 0; i < 31 && no + i < size && b[no + i]; ++i) dll[i] = (char)b[no + i];
                    if (!_stricmp(dll, "ws2_32.dll") || !_stricmp(dll, "wsock32.dll")) {
                        snprintf(why, n, "timestamp %08lX, imports %s", nt->FileHeader.TimeDateStamp, dll);
                        r = 2;
                        break;
                    }
                }
                static const char kMarker[] = "FusionFix";
                for (DWORD i = 0; r == 1 && i + sizeof(kMarker) - 1 <= size; ++i)
                    if (b[i] == 'F' && !memcmp(b + i, kMarker, sizeof(kMarker) - 1)) {
                        snprintf(why, n, "timestamp %08lX, FusionFix marker", nt->FileHeader.TimeDateStamp);
                        r = 2;
                    }
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            snprintf(why, n, "unreadable");
            r = 1;
        }
        UnmapViewOfFile(b);
    }
    if (m) CloseHandle(m);
    CloseHandle(f);
    return r;
}

// ---------------------------------------------------------------------------------------------
// Other mods
// ---------------------------------------------------------------------------------------------
// A mod never names or detects another mod itself. It asks DoneByOther whether its job is
// already done by something installed, and hooks shared code through ChainCall6. Mods that
// overlap are only known here.

enum class Job {
    PostFx,         // B&W filter / DoF / glow cue pixel-shader sites
    Input,          // mouse and controller fixes
    LooseFiles,     // loose-file loading
    LinearReread,   // reads behind the linear stream served from the archive
    Widescreen,     // HUD box, PiP, cutscene bars and FOV
    WindowedHooks,  // windowed-mode game patches (display, focus)
    Splitscreen,    // offline split screen
    LanNetwork,     // LAN socket handling
    SystemFixes,    // the start-up fixes, all of them
    LanSystemFixes, // the start-up fixes a LAN fix also does
    CpuAffinity,    // process CPU affinity
    PreciseSleep,   // Sleep resolution
};

// Fusion Fix's ASI (scripts\ or next to the exe) into out; false when it is not installed.
inline bool FusionFixAsi(char* out, size_t n) {
    char d[MAX_PATH];
    ExeDir(d, MAX_PATH);
    snprintf(out, n, "%s\\scripts\\SplinterCellConviction.FusionFix.asi", d);
    if (IsFile(out)) return true;
    snprintf(out, n, "%s\\SplinterCellConviction.FusionFix.asi", d);
    return IsFile(out) || GetModuleHandleA("SplinterCellConviction.FusionFix.asi");
}

// Fusion Fix with its own split screen on ([SPLITSCREEN] Enable in the INI next to its ASI).
inline bool FusionSplitscreenOn() {
    char p[MAX_PATH];
    if (!FusionFixAsi(p, sizeof(p))) return false;
    if (char* dot = strrchr(p, '.')) strcpy_s(dot, p + sizeof(p) - dot, ".ini");
    return GetPrivateProfileIntA("SPLITSCREEN", "Enable", 0, p) != 0;
}

// Name of an installed mod that already does job (for the log), or null. Checked once per call;
// cache the answer if it is asked often.
inline const char* DoneByOther(Job job) {
    char why[96];
    bool fusion = FusionFixPresent();
    switch (job) {
        case Job::Splitscreen:
            return FusionSplitscreenOn() ? "Fusion Fix" : nullptr;
        case Job::LanNetwork:
        case Job::LanSystemFixes:
        case Job::CpuAffinity:
            if (SystemDetectionReplaced(why, sizeof(why)) == 2) return "scc-lan-fix";
            return fusion ? "Fusion Fix" : nullptr;
        case Job::PreciseSleep:
            return SystemDetectionReplaced(why, sizeof(why)) == 2 ? "scc-lan-fix" : nullptr;
        case Job::LinearReread:
            return nullptr;  // with Fusion Fix a read behind the stream still faulted (T04 Hunter, 2026-11-13)
        default:
            return fusion ? "Fusion Fix" : nullptr;
    }
}

// Set by the mod that serves reads behind the linear stream while its fix is on. A mod that loads
// packages the level's stream doesn't (or no longer does) hold asks LinearRereadOn first.
inline HANDLE LinearRereadEvent() {
    static HANDLE h = [] {
        char n[64];
        snprintf(n, sizeof(n), "Local\\ConvictionLinearReread.%lu", GetCurrentProcessId());
        return CreateEventA(nullptr, TRUE, FALSE, n);
    }();
    return h;
}
inline void SetLinearReread(bool on) {
    HANDLE h = LinearRereadEvent();
    if (h) on ? SetEvent(h) : ResetEvent(h);
}
inline bool LinearRereadOn() {
    HANDLE h = LinearRereadEvent();
    return h && WaitForSingleObject(h, 0) == WAIT_OBJECT_0;
}

// For a LAN fix that may hook the game's sockets after start-up: the name of a mod that now owns
// one of the given IAT slots (or was loaded late), or null. Cheap enough to poll every few seconds.
inline const char* LanNetworkTakenNow(const DWORD* iatSlots, int n) {
    if (GetModuleHandleA("SplinterCellConviction.FusionFix.asi")) return "Fusion Fix";
    HMODULE sd = GetModuleHandleA("systemdetection.dll");
    if (!sd) return nullptr;
    for (int i = 0; i < n; ++i) {
        HMODULE m = nullptr;
        GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                           static_cast<LPCSTR>(*reinterpret_cast<void**>(iatSlots[i])), &m);
        if (m == sd) return "scc-lan-fix";
    }
    return nullptr;
}

// ---------------------------------------------------------------------------------------------
// Game builds
// ---------------------------------------------------------------------------------------------
// Two PC builds of Conviction_game.exe are known. Mods keep the retail 1.04 address and add the
// Ubisoft Connect one; VA() picks the running build's value. 0 means "not on this build": the
// feature stays off. Every patch still checks its bytes on both builds.
//   retail 1.04 (disc / older stores)   TimeDateStamp 0x4BF6EA5E, SizeOfImage 0x1121000
//   Ubisoft Connect (2015 rebuild)      TimeDateStamp 0x55DC9376, SizeOfImage 0x1122000
// LeadD3DRender.dll is relocated at run time, so its addresses are RVAs (RVA()):
//   retail 0x4C097A39, Ubisoft Connect 0x55DB6413.
enum Build { BUILD_UNKNOWN = 0, BUILD_RETAIL = 1, BUILD_UBI2015 = 2 };

inline int BuildOf(const BYTE* base, DWORD retailStamp, DWORD retailSize, DWORD ubiStamp, DWORD ubiSize) {
    if (!base) return BUILD_UNKNOWN;
    __try {
        auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
        if (dos->e_magic != IMAGE_DOS_SIGNATURE) return BUILD_UNKNOWN;
        auto nt = reinterpret_cast<const IMAGE_NT_HEADERS32*>(base + dos->e_lfanew);
        DWORD t = nt->FileHeader.TimeDateStamp, s = nt->OptionalHeader.SizeOfImage;
        if (t == retailStamp && (!retailSize || s == retailSize)) return BUILD_RETAIL;
        if (t == ubiStamp && (!ubiSize || s == ubiSize)) return BUILD_UBI2015;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return BUILD_UNKNOWN;
}

// The exe build, read from the image at 0x400000 (the exe has no relocations, so it is always
// there; this also works in a test host that maps the game exe itself).
inline int GameBuild() {
    static int b = -1;
    if (b < 0) b = BuildOf(reinterpret_cast<const BYTE*>(0x400000), 0x4BF6EA5E, 0x1121000, 0x55DC9376, 0x1122000);
    return b;
}

inline const char* BuildName(int b) {
    return b == BUILD_RETAIL ? "retail 1.04" : b == BUILD_UBI2015 ? "Ubisoft Connect 2015" : "unknown";
}

// Exe address for the running build (retail value, Ubisoft Connect value); 0 if not mapped.
inline DWORD VA(DWORD retail, DWORD ubi) {
    int b = GameBuild();
    return b == BUILD_RETAIL ? retail : b == BUILD_UBI2015 ? ubi : 0;
}

// LeadD3DRender.dll build of a loaded module, and an RVA for it (retail, Ubisoft Connect); 0 if
// not mapped or the module is another build.
inline int RenderBuild(HMODULE m) {
    return BuildOf(reinterpret_cast<const BYTE*>(m), 0x4C097A39, 0, 0x55DB6413, 0);
}

inline DWORD RVA(HMODULE m, DWORD retail, DWORD ubi) {
    int b = RenderBuild(m);
    return b == BUILD_RETAIL ? retail : b == BUILD_UBI2015 ? ubi : 0;
}

// ---------------------------------------------------------------------------------------------
// Code patching
// ---------------------------------------------------------------------------------------------

// True when the bytes at va match hex ("8B 4D 08 E8 ?? ?? ?? ??"; spaces optional, "?" or "??"
// matches any byte). A fault while reading counts as a mismatch.
inline bool CheckBytes(DWORD va, const char* hex) {
    auto p = reinterpret_cast<const BYTE*>(va);
    __try {
        for (const char* h = hex; *h;) {
            while (*h == ' ') ++h;
            if (!*h) break;
            if (h[0] == '?') {
                ++p;
                h += (h[1] == '?') ? 2 : 1;
                continue;
            }
            char b[3] = {h[0], h[1], 0};
            if (*p++ != (BYTE)strtoul(b, nullptr, 16)) return false;
            h += 2;
        }
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

// Writes n bytes of code at an absolute address (made writable for the copy) and flushes the
// instruction cache.
inline bool WriteCode(DWORD at, const void* bytes, size_t n) {
    DWORD old;
    if (!VirtualProtect(reinterpret_cast<void*>(at), n, PAGE_EXECUTE_READWRITE, &old)) return false;
    memcpy(reinterpret_cast<void*>(at), bytes, n);
    VirtualProtect(reinterpret_cast<void*>(at), n, old, &old);
    FlushInstructionCache(GetCurrentProcess(), reinterpret_cast<void*>(at), n);
    return true;
}

// Replaces the vtable entry at vt + slot (byte offset) with repl.
inline bool PatchSlot(DWORD vt, DWORD slot, void* repl) {
    auto p = reinterpret_cast<DWORD*>(vt + slot);
    DWORD old;
    if (!VirtualProtect(p, 4, PAGE_READWRITE, &old)) return false;
    *p = reinterpret_cast<DWORD>(repl);
    VirtualProtect(p, 4, old, &old);
    return true;
}

// For a DLL the game loads at run time (LeadD3DRender.dll, loaded by Lead3DEngine after the ASIs):
// GetModuleHandle can see it while the loading thread is still relocating it (its preferred base
// is taken, so the loader rewrites its code pages and flips their protection), binding imports or
// running its DllMain. Patching it then races the loader. LoadLibrary on the same file returns
// only once that load has finished (it waits for the thread doing the load), so call it once and
// drop the extra reference again. Returns m.
inline HMODULE WaitModuleReady(HMODULE m) {
    wchar_t path[MAX_PATH];
    if (!m || !GetModuleFileNameW(m, path, MAX_PATH)) return m;
    if (HMODULE again = LoadLibraryW(path)) FreeLibrary(again);  // the game still holds its own reference
    return m;
}

// Held around every VirtualProtect / write / restore of shared code pages. The named mutex is
// process-wide and shared by every mod that patches LeadD3DRender (Bloom, DarkAmbient, Sonar,
// ShadowGlow, Taser): without it one mod restores a page's protection while another is mid-write.
// The wait is bounded (5 s) so a stuck holder can never hang the game; on a timeout the patch goes
// ahead unlocked and the mutex is not released (only the owner may release it). WAIT_ABANDONED
// (a holder thread died) still hands us ownership.
struct PatchLock {
    HANDLE m = CreateMutexA(nullptr, FALSE, "Local\\ConvictionCodePatch");
    bool owned = false;
    PatchLock() {
        if (!m) return;
        DWORD w = WaitForSingleObject(m, 5000);
        owned = w == WAIT_OBJECT_0 || w == WAIT_ABANDONED;
    }
    ~PatchLock() {
        if (!m) return;
        if (owned) ReleaseMutex(m);
        CloseHandle(m);
    }
    PatchLock(const PatchLock&) = delete;
    PatchLock& operator=(const PatchLock&) = delete;
};

// The 8-byte window (for one lock cmpxchg8b) that holds [at, at + len) and lies inside one 64-byte
// cache line, or 0 if the bytes cross a line. The aligned qword when it fits; otherwise an
// unaligned window, which x86 also performs atomically as long as it stays inside one line.
inline DWORD CodeWindow8(DWORD at, size_t len) {
    DWORD w = at & ~7u;
    if (at + len <= w + 8) return w;
    DWORD line = at & ~63u;
    if (at + len > line + 64) return 0;
    return at + 8 <= line + 64 ? at : line + 56;
}

// Replaces bytes [at, at + len) inside the 8-byte window w with src, in one locked operation.
inline void SwapCode8(DWORD w, DWORD at, const BYTE* src, size_t len) {
    auto p = reinterpret_cast<volatile LONG64*>(w);
    LONG64 cur = *p;
    for (;;) {
        LONG64 want = cur;
        memcpy(reinterpret_cast<BYTE*>(&want) + (at - w), src, len);
        LONG64 seen = InterlockedCompareExchange64(p, want, cur);
        if (seen == cur) return;
        cur = seen;
    }
}

// Writes up to 8 bytes of code at an absolute address while other threads may be running it.
// If the bytes fit in one cache line they all change in one locked 8-byte swap, so a running
// thread sees either the old or the new instruction, never half of each. Otherwise the first two
// bytes become "jmp $" (EB FE) first, then the rest is written, then the real first two bytes go
// in: a thread reaching the site meanwhile just spins for a moment. Takes PatchLock itself (the
// mutex is recursive, so callers may already hold it).
inline bool WriteCodeAtomic(DWORD at, const void* bytes, size_t n) {
    if (n == 0 || n > 8) return false;
    PatchLock lock;
    auto src = static_cast<const BYTE*>(bytes);
    HANDLE proc = GetCurrentProcess();
    DWORD old;
    // A window never leaves the cache line (so the page) of the bytes it covers.
    if (!VirtualProtect(reinterpret_cast<void*>(at), n, PAGE_EXECUTE_READWRITE, &old)) return false;
    if (DWORD w = CodeWindow8(at, n)) {
        SwapCode8(w, at, src, n);
    } else if (DWORD h = CodeWindow8(at, 2)) {
        static const BYTE spin[2] = {0xEB, 0xFE};
        SwapCode8(h, at, spin, 2);
        FlushInstructionCache(proc, reinterpret_cast<void*>(at), n);
        memcpy(reinterpret_cast<void*>(at + 2), src + 2, n - 2);  // not reached while the head spins
        FlushInstructionCache(proc, reinterpret_cast<void*>(at), n);
        SwapCode8(h, at, src, 2);
    } else {
        // The site starts on the last byte of a cache line: no atomic 2-byte head is possible, so
        // write the tail first and the head byte last (a single byte store is always atomic).
        memcpy(reinterpret_cast<void*>(at + 1), src + 1, n - 1);
        FlushInstructionCache(proc, reinterpret_cast<void*>(at), n);
        *reinterpret_cast<volatile BYTE*>(at) = src[0];
    }
    VirtualProtect(reinterpret_cast<void*>(at), n, old, &old);
    FlushInstructionCache(proc, reinterpret_cast<void*>(at), n);
    return true;
}

// Hooks a 6-byte call site with "E8 <rel32 to stub> 90". The site holds the original 6 bytes
// (orig), this stub already, or another mod's "E8 <rel32> 90" stub with the same signature. *next
// gets that stub (call it instead of the original) or null for the original call; it is set before
// the write. Check and write happen under PatchLock, so any number of mods hooking one site, in any
// load order or at once, all stay in the chain.
// Returns 1 hooked, 2 already ours, 0 unexpected bytes (nothing written), -1 write failed.
inline int ChainCall6(BYTE* site, const BYTE* orig, void* stub, void** next) {
    PatchLock lock;
    DWORD at = reinterpret_cast<DWORD>(site), me = reinterpret_cast<DWORD>(stub);
    if (site[0] == 0xE8 && site[5] == 0x90) {
        DWORD to = at + 5 + *reinterpret_cast<const DWORD*>(site + 1);
        if (to == me) return 2;
        *next = reinterpret_cast<void*>(to);
    } else if (memcmp(site, orig, 6) == 0) {
        *next = nullptr;
    } else {
        return 0;
    }
    BYTE code[6] = {0xE8, 0, 0, 0, 0, 0x90};
    *reinterpret_cast<DWORD*>(code + 1) = me - (at + 5);
    return WriteCodeAtomic(at, code, sizeof(code)) ? 1 : -1;
}

// Target of the "E8 rel32" at site, or 0 if the site is not a call or can't be read.
inline DWORD CallTargetAt(DWORD site) {
    __try {
        auto p = reinterpret_cast<const BYTE*>(site);
        return p[0] == 0xE8 ? site + 5 + *reinterpret_cast<const DWORD*>(p + 1) : 0;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

// Hooks a 5-byte call site "E8 rel32" shared by several mods. The site calls orig (the game's
// function), this stub already, or another mod's stub (any address outside the exe image) with the
// same signature. *next gets what the site called (never null; call it from the stub), set before
// the write. Never unhook a chained site (that would cut out the mods after you): gate inside the
// stub instead. Returns 1 hooked, 2 already ours, 0 unexpected bytes (nothing written), -1 write failed.
inline int ChainCall5(DWORD site, DWORD orig, void* stub, void** next) {
    PatchLock lock;
    DWORD me = reinterpret_cast<DWORD>(stub);
    DWORD to = CallTargetAt(site);
    if (!to) return 0;
    if (to == me) return 2;
    if (to != orig) {
        HMODULE owner = nullptr;
        if (!GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                                reinterpret_cast<LPCSTR>(to), &owner) ||
            owner == GetModuleHandleA(nullptr))
            return 0;
    }
    *next = reinterpret_cast<void*>(to);
    BYTE code[5] = {0xE8};
    *reinterpret_cast<DWORD*>(code + 1) = me - (site + 5);
    return WriteCodeAtomic(site, code, sizeof(code)) ? 1 : -1;
}

// ---------------------------------------------------------------------------------------------
// Map loads
// ---------------------------------------------------------------------------------------------
// A process-wide counter bumped on every map load (LoadMap's call 0x7A186A retail, before the viewport
// layout and the player spawn). Shared by all mods through a named mapping; the first mod to ask
// installs the hook. Use it instead of comparing LevelInfo pointers: a new map's LevelInfo can land
// at the old address. It goes up after LoadMap's spawner inits (0x7A138A), so code running in those
// inits still sees the previous map's value; checkpoint reloads don't change it.

struct LevelShared {
    volatile LONG gen;
    volatile LONG hooked;
};

inline LevelShared* LevelBlock() {
    static LevelShared* s = nullptr;
    if (s) return s;
    char name[64];
    snprintf(name, sizeof(name), "Local\\SccLevel.%lu", GetCurrentProcessId());
    HANDLE h = CreateFileMappingA(INVALID_HANDLE_VALUE, nullptr, PAGE_READWRITE, 0, sizeof(LevelShared), name);
    if (!h) return nullptr;
    s = static_cast<LevelShared*>(MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(LevelShared)));
    return s;  // the handle stays open for the life of the process
}

inline void* g_levelNext = nullptr;

inline void __fastcall LevelLoadStub(void* engine, void* edx, float f) {
    if (LevelShared* s = LevelBlock()) InterlockedIncrement(&s->gen);
    reinterpret_cast<void(__fastcall*)(void*, void*, float)>(g_levelNext)(engine, edx, f);
}

// Call from DllMain. Safe to call from every mod; one hook is installed. Ubisoft Connect 2015: the
// same call is 0x7A1D92 -> 0x7955A6. Any other build: not installed (LevelGen stays 0).
inline bool InstallLevelGen() {
    LevelShared* s = LevelBlock();
    if (!s) return false;
    if (s->hooked) return true;
    DWORD site = VA(0x007A186A, 0x007A1D92), orig = VA(0x00795364, 0x007955A6);
    if (!site) return false;
    PatchLock lock;
    if (s->hooked) return true;
    int r = ChainCall5(site, orig, reinterpret_cast<void*>(&LevelLoadStub), &g_levelNext);
    if (r > 0) s->hooked = 1;
    return r > 0;
}

// Number of map loads so far (0 before the first, or if the hook could not be installed).
inline DWORD LevelGen() {
    LevelShared* s = LevelBlock();
    if (!s) return 0;
    if (!s->hooked) InstallLevelGen();
    return static_cast<DWORD>(s->gen);
}

// Per-cache "start over" test: true on the first call, after every map load, when the LevelInfo
// changes, and when the level time goes back (checkpoint or save load). Call it before using a cache
// keyed by actor pointers, with the current LevelInfo and its TimeSeconds.
struct LevelWatch {
    DWORD gen = 0;
    const void* li = nullptr;
    float t = 0.f;
    bool primed = false;
    bool Changed(const void* curLi, float curT) {
        DWORD g = LevelGen();
        bool ch = !primed || g != gen || curLi != li || curT + 0.05f < t;
        primed = true;
        gen = g;
        li = curLi;
        t = curT;
        return ch;
    }
};

}  // namespace scc

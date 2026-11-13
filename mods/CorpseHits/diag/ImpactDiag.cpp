// Temporary diagnostic: logs the weapon impact calls (0x53CFAA from 0x54044A and
// 0x541211) and the effect spawns inside them (0x510FEA from 0x53D16E).
// Writes scripts\ImpactDiag.log. Not part of the mod.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <share.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

namespace {

FILE* g_log;
volatile LONG g_lines;
constexpr LONG kMaxLines = 3000;

void Log(const char* fmt, ...) {
    if (!g_log || InterlockedIncrement(&g_lines) > kMaxLines) return;
    fprintf(g_log, "[%10lu] ", GetTickCount());
    va_list ap;
    va_start(ap, fmt);
    vfprintf(g_log, fmt, ap);
    va_end(ap);
    fputc('\n', g_log);
    fflush(g_log);
}

DWORD Rd(const void* p, int off) {
    __try {
        return *reinterpret_cast<const DWORD*>(static_cast<const char*>(p) + off);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0xDEADBEEF;
    }
}

typedef void(__thiscall* ImpactFn)(void*, void*, int, int, int, int, int);
typedef void(__thiscall* SpawnFn)(void*, void*, void*, int, int, int, float);
ImpactFn g_impact;
SpawnFn g_spawn;
__declspec(thread) int t_spawns;

template <DWORD Site>
void __fastcall ImpactHook(void* weapon, void*, void* hit, int a2, int a3, int a4, int a5, int a6) {
    void* actor = hit ? reinterpret_cast<void*>(Rd(hit, 0)) : nullptr;
    int before = t_spawns;
    g_impact(weapon, hit, a2, a3, a4, a5, a6);
    Log("IMPACT from %06lX actor %p vt %06lX 64 %08lX 60 %08lX 68 %08lX rag %08lX | args %d %d %d %d %d | hit[1..6] %08lX %08lX %08lX %08lX %08lX %08lX | spawns %d",
        Site + 5, actor, actor ? Rd(actor, 0) : 0, actor ? Rd(actor, 0x64) : 0, actor ? Rd(actor, 0x60) : 0,
        actor ? Rd(actor, 0x68) : 0, actor ? Rd(actor, 0x29C) : 0, a2, a3, a4, a5, a6, Rd(hit, 4), Rd(hit, 8),
        Rd(hit, 0xC), Rd(hit, 0x10), Rd(hit, 0x14), Rd(hit, 0x18), t_spawns - before);
}

void __fastcall SpawnHook(void* mgr, void*, void* hit, void* weapon, int a3, int a4, int a5, float scale) {
    ++t_spawns;
    Log("  SPAWN mgr %p vt %06lX a3 %d a4 %d a5 %d scale %.3f", mgr, Rd(mgr, 0), a3, a4, a5, scale);
    g_spawn(mgr, hit, weapon, a3, a4, a5, scale);
}

bool Redirect(DWORD site, DWORD expectTarget, void* hook, void** original) {
    auto call = reinterpret_cast<unsigned char*>(site);
    if (call[0] != 0xE8) return false;
    LONG rel;
    memcpy(&rel, call + 1, 4);
    DWORD target = site + 5 + rel;
    if (target != expectTarget) return false;
    *original = reinterpret_cast<void*>(target);
    LONG nrel = static_cast<LONG>(reinterpret_cast<UINT_PTR>(hook) - (site + 5));
    DWORD old;
    VirtualProtect(call + 1, 4, PAGE_EXECUTE_READWRITE, &old);
    memcpy(call + 1, &nrel, 4);
    VirtualProtect(call + 1, 4, old, &old);
    FlushInstructionCache(GetCurrentProcess(), call, 5);
    return true;
}

}  // namespace

BOOL APIENTRY DllMain(HMODULE module, DWORD reason, LPVOID) {
    if (reason != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(module);
    char path[MAX_PATH];
    GetModuleFileNameA(module, path, MAX_PATH);
    if (char* s = strrchr(path, '\\')) strcpy(s + 1, "ImpactDiag.log");
    g_log = _fsopen(path, "w", _SH_DENYWR);
    void* o1 = nullptr;
    void* o2 = nullptr;
    void* o3 = nullptr;
    bool r1 = Redirect(0x54044A, 0x53CFAA, reinterpret_cast<void*>(&ImpactHook<0x54044A>), &o1);
    bool r2 = Redirect(0x541211, 0x53CFAA, reinterpret_cast<void*>(&ImpactHook<0x541211>), &o2);
    bool r3 = Redirect(0x53D16E, 0x510FEA, reinterpret_cast<void*>(&SpawnHook), &o3);
    g_impact = reinterpret_cast<ImpactFn>(o1 ? o1 : o2);
    g_spawn = reinterpret_cast<SpawnFn>(o3);
    Log("ImpactDiag loaded: loop %d main %d spawn %d", r1, r2, r3);
    return TRUE;
}

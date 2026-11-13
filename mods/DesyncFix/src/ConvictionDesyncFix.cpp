// ConvictionDesyncFix - Ultimate ASI Loader plugin for Splinter Cell: Conviction (PC, Conviction_game.exe 1.04).
//
// Co-op and multiplayer are deterministic lockstep (Quazal Net-Z SyncSim): the machines only exchange
// inputs, each one runs the whole simulation, and checksums end the session ("simulation out of
// sync") as soon as the worlds differ. Floating-point code whose result depends on the CPU therefore
// desyncs mixed machines (Intel/AMD, different generations, Windows/Proton). This plugin removes the
// CPU-dependent float paths the game uses:
//
//  1. D3DX math (d3dx10_41). D3DXCpuOptimizations picks vendor-specific SSE/3DNow! paths whose fast
//     rsqrt differs between Intel and AMD. The game even switches them on whenever every station
//     reports the same CPU class byte (0x7C5957, station +0x434), which Intel and Ryzen do.
//       D3DXMath=1: every D3DXCpuOptimizations call is forced to FALSE (D3DX reference C path).
//       D3DXMath=2: also replaces the 19 D3DX helpers imported by the exe and Lead3DEngine.dll with
//                   our own scalar-SSE versions, so the result no longer depends on the d3dx10_41.dll
//                   build either (Windows vs. Wine/Proton).
//  2. Inline x87 transcendentals. The game code has FSIN/FCOS/FSINCOS/FPTAN/FPATAN/FYL2X/F2XM1
//     inline (e.g. FVector::Rotation at 0x4511AB); their low bits are microcode-specific. Each one
//     (326 of 331; the other 5 are dead x87 fallbacks in the CRT) is redirected through a trampoline
//     to a handler computing the value with the SSE2 CRT (detmath.h). Table: x87_sites.h.
//  3. Static CRT math dispatchers (sin, cos, atan2, pow, exp, log, ... 23 entry points). They use the
//     SSE2 code only if MXCSR == 0x1F80 and the x87 exceptions are masked, otherwise the x87 code;
//     the final JNE is NOPed so the SSE2 code always runs. The SSE2 sin/cos/tan also jump to their x87
//     versions for large arguments (|x| > 12288 tan, > ~86016 sin/cos); those 3 jumps go to our own
//     argument reduction instead (detmath::Reduce). Table: crt_sites.h.
//  4. MathHash: a hash of the math outputs for fixed inputs, written to the log. Every player must see
//     the same value, otherwise their machines will desync.
//
// Every player in the session must run this plugin with the same settings (the results differ
// slightly from vanilla, but are identical everywhere). Every patched byte is checked first.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdarg.h>
#include <string.h>
#include <share.h>
#include "detmath.h"
#include "d3dxdet.h"
#include "patcher.h"
#include "crt_sites.h"

namespace {

HMODULE g_self;
FILE* g_log;
char g_dir[MAX_PATH];

struct Cfg {
    int d3dxMath = 2;
    int x87Trig = 1;
    int crtSse2 = 1;
    int log = 1;
} g_cfg;

void Log(const char* fmt, ...) {
    if (!g_log) return;
    SYSTEMTIME st; GetLocalTime(&st);
    fprintf(g_log, "[%02d:%02d:%02d.%03d] ", st.wHour, st.wMinute, st.wSecond, st.wMilliseconds);
    va_list ap; va_start(ap, fmt); vfprintf(g_log, fmt, ap); va_end(ap);
    fputc('\n', g_log); fflush(g_log);
}

void LoadConfig() {
    char path[MAX_PATH];
    GetModuleFileNameA(g_self, path, MAX_PATH);
    strcpy_s(g_dir, path);
    if (char* s = strrchr(g_dir, '\\')) s[1] = 0;
    char ini[MAX_PATH];
    strcpy_s(ini, path);
    if (char* dot = strrchr(ini, '.')) strcpy_s(dot, ini + MAX_PATH - dot, ".ini");
    g_cfg.d3dxMath = GetPrivateProfileIntA("MAIN", "D3DXMath", g_cfg.d3dxMath, ini);
    g_cfg.x87Trig = GetPrivateProfileIntA("MAIN", "X87Trig", g_cfg.x87Trig, ini);
    g_cfg.crtSse2 = GetPrivateProfileIntA("MAIN", "CrtSse2", g_cfg.crtSse2, ini);
    g_cfg.log = GetPrivateProfileIntA("MAIN", "Log", g_cfg.log, ini);
    if (g_cfg.log) {
        char lp[MAX_PATH];                       // logs go in scripts\.log
        snprintf(lp, sizeof(lp), "%s.log", g_dir);   // g_dir ends with a backslash
        CreateDirectoryA(lp, nullptr);
        snprintf(lp, sizeof(lp), "%s.log\\ConvictionDesyncFix.log", g_dir);
        g_log = _fsopen(lp, "w", _SH_DENYWR);
    }
}

// ---------------------------------------------------------------------------------------------
// IAT hooks
// ---------------------------------------------------------------------------------------------
// Replaces the import `dll!name` of module `mod`; returns the previous pointer or nullptr.
void* HookImport(HMODULE mod, const char* dll, const char* name, void* repl) {
    if (!mod) return nullptr;
    auto* base = (uint8_t*)mod;
    auto* dos = (IMAGE_DOS_HEADER*)base;
    auto* nt = (IMAGE_NT_HEADERS32*)(base + dos->e_lfanew);
    auto& dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (!dir.VirtualAddress) return nullptr;
    for (auto* imp = (IMAGE_IMPORT_DESCRIPTOR*)(base + dir.VirtualAddress); imp->Name; imp++) {
        if (_stricmp((const char*)(base + imp->Name), dll) != 0) continue;
        auto* iat = (IMAGE_THUNK_DATA32*)(base + imp->FirstThunk);
        auto* names = imp->OriginalFirstThunk ? (IMAGE_THUNK_DATA32*)(base + imp->OriginalFirstThunk) : nullptr;
        void* real = (void*)GetProcAddress(GetModuleHandleA(dll), name);
        for (int i = 0; iat[i].u1.Function; i++) {
            bool match = false;
            if (names && !(names[i].u1.Ordinal & IMAGE_ORDINAL_FLAG32)) {
                auto* ibn = (IMAGE_IMPORT_BY_NAME*)(base + names[i].u1.AddressOfData);
                match = strcmp((const char*)ibn->Name, name) == 0;
            } else if (real) {
                match = (void*)(uintptr_t)iat[i].u1.Function == real;
            }
            if (!match) continue;
            DWORD old;
            void** slot = (void**)&iat[i].u1.Function;
            void* prev = *slot;
            if (!VirtualProtect(slot, 4, PAGE_READWRITE, &old)) return nullptr;
            *slot = repl;
            VirtualProtect(slot, 4, old, &old);
            return prev;
        }
    }
    return nullptr;
}

typedef BOOL(WINAPI* CpuOptFn)(BOOL);
CpuOptFn g_realCpuOpt;
volatile LONG g_cpuOptCalls;

BOOL WINAPI My_D3DXCpuOptimizations(BOOL enable) {
    LONG n = InterlockedIncrement(&g_cpuOptCalls);
    if (n <= 8) Log("game called D3DXCpuOptimizations(%d) -> forced FALSE", enable);
    return g_realCpuOpt ? g_realCpuOpt(FALSE) : FALSE;
}

void ApplyD3DX() {
    if (g_cfg.d3dxMath <= 0) { Log("D3DX: vanilla (D3DXMath=0)"); return; }
    HMODULE d3dx = GetModuleHandleA("d3dx10_41.dll");
    if (!d3dx) d3dx = LoadLibraryA("d3dx10_41.dll");
    g_realCpuOpt = d3dx ? (CpuOptFn)GetProcAddress(d3dx, "D3DXCpuOptimizations") : nullptr;
    if (g_realCpuOpt) {
        g_realCpuOpt(FALSE);
        Log("D3DX: D3DXCpuOptimizations(FALSE) applied");
    } else {
        Log("D3DX: d3dx10_41.dll / D3DXCpuOptimizations not found");
    }
    HMODULE exe = GetModuleHandleA(nullptr);
    void* prev = HookImport(exe, "d3dx10_41.dll", "D3DXCpuOptimizations", (void*)My_D3DXCpuOptimizations);
    Log("D3DX: exe import D3DXCpuOptimizations %s", prev ? "hooked" : "NOT FOUND");
    if (g_cfg.d3dxMath < 2) return;
    const char* mods[] = { nullptr, "Lead3DEngine.dll" };
    for (const char* m : mods) {
        HMODULE h = m ? GetModuleHandleA(m) : exe;
        int n = 0;
        for (int i = 0; i < d3dxdet::kFnCount; i++)
            if (HookImport(h, "d3dx10_41.dll", d3dxdet::kFns[i].name, d3dxdet::kFns[i].fn)) n++;
        Log("D3DX: %s: %d math imports replaced with deterministic versions", m ? m : "Conviction_game.exe", n);
    }
}

// ---------------------------------------------------------------------------------------------
// x87 sites and CRT dispatchers
// ---------------------------------------------------------------------------------------------
bool IsGameExe() {
    // Conviction_game.exe 1.04: PE timestamp and image size (the sites themselves are byte-checked
    // before patching). The old check wanted SizeOfImage > 0x1400000, which the real exe
    // (0x1121000) never passed, so nothing was ever patched.
    auto* base = (uint8_t*)GetModuleHandleA(nullptr);
    auto* nt = (IMAGE_NT_HEADERS32*)(base + ((IMAGE_DOS_HEADER*)base)->e_lfanew);
    return (uintptr_t)base == 0x400000 && nt->FileHeader.TimeDateStamp == 0x4BF6EA5E &&
           nt->OptionalHeader.SizeOfImage == 0x1121000;
}

void ApplyX87() {
    if (!g_cfg.x87Trig) { Log("x87: disabled (X87Trig=0)"); return; }
    patcher::Arena arena;
    if (!arena.Init(0x10000)) { Log("x87: VirtualAlloc failed"); return; }
    int ok = 0, bad = 0;
    for (int pass = 0; pass < 2; pass++) {          // hosts first, then sites using their dead bytes
        for (int i = 0; i < kX87SiteCount; i++) {
            const X87Site& s = kX87Sites[i];
            if ((s.cave != 0) != (pass == 1)) continue;
            patcher::Result r = patcher::PatchSite(arena, s, s.va, s.cave, 0);
            if (r == patcher::OK) { ok++; continue; }
            bad++;
            static const char* why[] = { "ok", "bytes differ (patched by another mod?)", "cave differs",
                                         "out of memory", "VirtualProtect failed" };
            Log("x87: window 0x%08X skipped: %s", s.va, why[r]);
        }
    }
    Log("x87: %d of %d windows patched (%d skipped); trampolines at %p, %u bytes", ok, kX87SiteCount, bad,
        arena.base, (unsigned)(arena.cur - arena.base));
}

void ApplyCrt() {
    if (!g_cfg.crtSse2) { Log("CRT: disabled (CrtSse2=0)"); return; }
    volatile int* use = (volatile int*)(uintptr_t)kUseSse2MathFcns;
    Log("CRT: __use_sse2_mathfcns = %d", *use);
    if (*use == 0 && IsProcessorFeaturePresent(PF_XMMI64_INSTRUCTIONS_AVAILABLE)) {
        DWORD old;
        if (VirtualProtect((void*)use, 4, PAGE_READWRITE, &old)) {
            *use = 1;
            VirtualProtect((void*)use, 4, old, &old);
            Log("CRT: __use_sse2_mathfcns set to 1");
        }
    }
    int ok = 0;
    for (int i = 0; i < kCrtSiteCount; i++) {
        const CrtSite& c = kCrtSites[i];
        uint8_t* p = (uint8_t*)(uintptr_t)c.jne;
        if (memcmp(p, c.bytes, c.len) != 0) {
            Log("CRT: dispatcher 0x%08X skipped: bytes differ", c.dispatcher);
            continue;
        }
        DWORD old;
        if (!VirtualProtect(p, c.len, PAGE_EXECUTE_READWRITE, &old)) continue;
        if (c.len == 2) { p[0] = 0x66; p[1] = 0x90; }
        else { static const uint8_t nop6[6] = { 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00 }; memcpy(p, nop6, 6); }
        VirtualProtect(p, c.len, old, &old);
        FlushInstructionCache(GetCurrentProcess(), p, c.len);
        ok++;
    }
    Log("CRT: %d of %d math dispatchers forced to SSE2", ok, kCrtSiteCount);
    // SSE2 sin/cos/tan still send large arguments to the x87 code: retarget those jumps
    ok = 0;
    for (int i = 0; i < kCrtBackJumpCount; i++) {
        const CrtBackJump& b = kCrtBackJumps[i];
        uint8_t* p = (uint8_t*)(uintptr_t)b.va;
        void* h = detmath::GameCrtHandler(b.op);
        if (p[0] != 0xE9 || b.va + 5 + *(int32_t*)(p + 1) != b.target || !h) {
            Log("CRT: large-argument exit 0x%08X skipped: bytes differ", b.va);
            continue;
        }
        DWORD old;
        if (!VirtualProtect(p, 5, PAGE_EXECUTE_READWRITE, &old)) continue;
        *(int32_t*)(p + 1) = (int32_t)((uintptr_t)h - (b.va + 5));
        VirtualProtect(p, 5, old, &old);
        FlushInstructionCache(GetCurrentProcess(), p, 5);
        ok++;
    }
    Log("CRT: %d of %d sin/cos/tan large-argument exits redirected to deterministic reduction", ok,
        kCrtBackJumpCount);
}

// ---------------------------------------------------------------------------------------------
// MathHash: hash of what the game's float paths now return for fixed inputs
// ---------------------------------------------------------------------------------------------
struct Fnv {
    uint32_t h = 2166136261u;
    void Add(const void* p, size_t n) {
        for (size_t i = 0; i < n; i++) { h ^= ((const uint8_t*)p)[i]; h *= 16777619u; }
    }
    void F(float f) { Add(&f, 4); }
    void D(double d) { Add(&d, 8); }
};

typedef void* (WINAPI* Fn2)(void*, const void*);
typedef void* (WINAPI* Fn3)(void*, const void*, const void*);

void* ImportedFn(const char* name) {
    // What the exe's IAT now calls (our function in mode 2, real D3DX otherwise)
    HMODULE d3dx = GetModuleHandleA("d3dx10_41.dll");
    if (g_cfg.d3dxMath >= 2)
        for (int i = 0; i < d3dxdet::kFnCount; i++)
            if (strcmp(d3dxdet::kFns[i].name, name) == 0) return d3dxdet::kFns[i].fn;
    return d3dx ? (void*)GetProcAddress(d3dx, name) : nullptr;
}

// Runs a handler the way patched game code does: ST0 = x, ST1 = y. Returns the new ST0 (and ST1 for
// fsincos/fptan, which push one value).
double RunX87(int op, double x, double y, double* second) {
    void* h = detmath::kHandlers[op];
    int left = (op == detmath::OP_FPATAN || op == detmath::OP_FYL2X) ? 1
             : (op == detmath::OP_FSINCOS || op == detmath::OP_FPTAN) ? 3 : 2;
    double r0 = 0, r1 = 0, r2 = 0;
    __asm {
        mov ecx, left
        fld y
        fld x
        call h
        fstp r0
        cmp ecx, 1
        je done
        fstp r1
        cmp ecx, 2
        je done
        fstp r2
    done:
    }
    if (second) *second = r1;
    return r0;
}

uint32_t g_hash;
// runs under detmath::Det1 (MXCSR 0x1F80, CW 0x27F), so the hash does not depend on the state the
// loader thread happens to have
double __cdecl MathHashBody(double) {
    Fnv f;
    // x87 handlers (what the patched game code computes)
    for (int i = 0; i < 64; i++) {
        double x = (i - 32) * 0.19634954084936207 + 1e-3 * i;     // around +-2pi, incl. near pi
        double s;
        if (g_cfg.x87Trig) {
            f.D(RunX87(detmath::OP_FSIN, x, 0, nullptr));
            f.D(RunX87(detmath::OP_FCOS, x, 0, nullptr));
            f.D(RunX87(detmath::OP_FSINCOS, x, 0, &s)); f.D(s);
            f.D(RunX87(detmath::OP_FPTAN, x * 0.2, 0, &s)); f.D(s);
            f.D(RunX87(detmath::OP_FPATAN, x, 0.5 + i * 0.1, nullptr));
            f.D(RunX87(detmath::OP_FYL2X, 0.25 + i * 0.37, 1.5, nullptr));
            f.D(RunX87(detmath::OP_F2XM1, x / 8.0, 0, nullptr));
        } else {
            double r;
            __asm { fld x
                    fsin
                    fstp r }
            f.D(r);
        }
    }
    // the game's own CRT sin/cos/tan (cdecl entries), incl. arguments past the x87 hand-off
    if (g_cfg.crtSse2) {
        typedef double(__cdecl * CrtFn)(double);
        static const double args[] = { 0.3, -2.5, 1e4, -2e4, 1.2e5, 3.7e6, -1e15, 1e300 };
        for (int i = 0; i < kCrtBackJumpCount; i++) {
            // the cdecl dispatcher (its SSE2 body starts with movlpd xmm0,[esp+4]) whose body is the
            // closest one before the exit
            static const uint8_t kCdecl[6] = { 0x66, 0x0F, 0x12, 0x44, 0x24, 0x04 };
            uint32_t best = 0, bestBody = 0;
            for (int k = 0; k < kCrtSiteCount; k++) {
                const uint8_t* nxt = (const uint8_t*)(uintptr_t)(kCrtSites[k].jne + kCrtSites[k].len);
                if (nxt[0] != 0xE9) continue;
                uint32_t body = (uint32_t)(uintptr_t)nxt + 5 + *(const int32_t*)(nxt + 1);
                if (memcmp((const void*)(uintptr_t)body, kCdecl, 6) != 0) continue;
                if (body < kCrtBackJumps[i].va && body > bestBody) { bestBody = body; best = kCrtSites[k].dispatcher; }
            }
            if (!best) continue;
            CrtFn fn = (CrtFn)(uintptr_t)best;
            for (double a : args) f.D(fn(a));
        }
    }
    // D3DX as the game sees it
    struct V3 { float x, y, z; } v = { 0.3f, -1.7f, 2.9f }, o;
    float m[16], mo[16], q[4] = { 0.1f, 0.7f, -0.2f, 0.68f }, q2[4] = { -0.5f, 0.1f, 0.3f, 0.8f }, qo[4];
    for (int i = 0; i < 16; i++) m[i] = (float)((i * 7 % 11) - 5) * 0.37f + (i % 5 == 0 ? 2.0f : 0.0f);
    if (auto fn = (Fn2)ImportedFn("D3DXVec3Normalize")) { fn(&o, &v); f.Add(&o, sizeof o); }
    if (auto fn = (Fn3)ImportedFn("D3DXVec3TransformCoord")) { fn(&o, &v, m); f.Add(&o, sizeof o); }
    if (auto fn = (Fn3)ImportedFn("D3DXMatrixMultiply")) { fn(mo, m, m); f.Add(mo, sizeof mo); }
    if (auto fn = (Fn3)ImportedFn("D3DXQuaternionMultiply")) { fn(qo, q, q2); f.Add(qo, sizeof qo); }
    if (auto fn = (Fn2)ImportedFn("D3DXMatrixRotationQuaternion")) { fn(mo, q); f.Add(mo, sizeof mo); }
    typedef void* (WINAPI* Inv)(void*, float*, const void*);
    if (auto fn = (Inv)ImportedFn("D3DXMatrixInverse")) { float d; fn(mo, &d, m); f.Add(mo, sizeof mo); f.F(d); }
    typedef void* (WINAPI* Ypr)(void*, float, float, float);
    if (auto fn = (Ypr)ImportedFn("D3DXQuaternionRotationYawPitchRoll")) { fn(qo, 0.7f, -1.3f, 3.1f); f.Add(qo, sizeof qo); }
    typedef void* (WINAPI* Sl)(void*, const void*, const void*, float);
    if (auto fn = (Sl)ImportedFn("D3DXQuaternionSlerp")) { fn(qo, q, q2, 0.35f); f.Add(qo, sizeof qo); }
    g_hash = f.h;
    return 0;
}
uint32_t MathHash() { detmath::Det1(MathHashBody, 0); return g_hash; }

DWORD WINAPI Init(LPVOID) {
    LoadConfig();
    Log("ConvictionDesyncFix: D3DXMath=%d X87Trig=%d CrtSse2=%d", g_cfg.d3dxMath, g_cfg.x87Trig, g_cfg.crtSse2);
    if (!IsGameExe()) { Log("not Conviction_game.exe (base/size mismatch), nothing patched"); return 0; }
    ApplyD3DX();
    ApplyX87();
    ApplyCrt();
    uint32_t h = MathHash();
    Log("MathHash=%08X  (settings %d%d%d) - every player in the session must show the same value",
        h, g_cfg.d3dxMath, g_cfg.x87Trig, g_cfg.crtSse2);
    return 0;
}

} // namespace

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, LPVOID) {
    if (reason == DLL_PROCESS_ATTACH) {
        g_self = inst;
        DisableThreadLibraryCalls(inst);
        Init(nullptr);   // synchronously: the patches must be in place before the game runs
    }
    return TRUE;
}

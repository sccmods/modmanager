// Temporary diagnostic ASI for ConvictionCorpseHits. Logs, for every ray/line
// check candidate body that belongs to an actor with a ragdoll (pawn+0x29C),
// which stage of the trace pipeline accepts or rejects it.
//
//   0x87FDA2  per-body candidate (filter, phantom check, actor map, 0x87FD25)
//   0x87FFBA  ray hit the shape geometrically (actor-level checks follow)
//   0x87FC24  FCheckResult appended to the result list
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <share.h>
#include <stdio.h>
#include <string.h>
#include <intrin.h>

namespace {

FILE* g_log;
CRITICAL_SECTION g_cs;
DWORD g_mainThread;

void Log(const char* fmt, ...) {
    if (!g_log) return;
    EnterCriticalSection(&g_cs);
    SYSTEMTIME t;
    GetLocalTime(&t);
    fprintf(g_log, "[%02d:%02d:%02d.%03d] ", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
    va_list ap;
    va_start(ap, fmt);
    vfprintf(g_log, fmt, ap);
    va_end(ap);
    fputc('\n', g_log);
    fflush(g_log);
    LeaveCriticalSection(&g_cs);
}

// Drop repeats of the same line within 1 s.
struct Recent { DWORD hash, tick; };
Recent g_recent[256];
bool Fresh(const char* s) {
    DWORD h = 2166136261u;
    for (; *s; ++s) h = (h ^ (unsigned char)*s) * 16777619u;
    DWORD now = GetTickCount();
    Recent* slot = &g_recent[h & 255];
    if (slot->hash == h && now - slot->tick < 1000) return false;
    slot->hash = h;
    slot->tick = now;
    return true;
}

void LogOnce(const char* line) {
    EnterCriticalSection(&g_cs);
    bool fresh = Fresh(line);
    LeaveCriticalSection(&g_cs);
    if (fresh) Log("%s", line);
}

template <class T> T At(const void* p, int off) {
    T v{};
    __try { v = *reinterpret_cast<const T*>(static_cast<const char*>(p) + off); } __except (EXCEPTION_EXECUTE_HANDLER) {}
    return v;
}

bool HasRagdoll(void* actor) { return actor && At<DWORD>(actor, 0x29C) != 0; }

void Describe(char* out, size_t n, void* a) {
    void* rag = At<void*>(a, 0x29C);
    snprintf(out, n,
             "actor %p vt %08lX 5c %08lX 60 %08lX 64 %08lX 68 %08lX 6c %08lX 70 %08lX a58 %08lX phys %02X | rag %p mode %d f30 %08lX",
             a, At<DWORD>(a, 0), At<DWORD>(a, 0x5C), At<DWORD>(a, 0x60), At<DWORD>(a, 0x64), At<DWORD>(a, 0x68),
             At<DWORD>(a, 0x6C), At<DWORD>(a, 0x70), At<DWORD>(a, 0xA58), At<BYTE>(a, 0x44), rag,
             rag ? At<BYTE>(rag, 0x2C) : -1, rag ? At<DWORD>(rag, 0x30) : 0);
}

unsigned char* MakeHook(DWORD addr, const unsigned char* expect, size_t n, void* dst) {
    auto p = reinterpret_cast<unsigned char*>(addr);
    if (memcmp(p, expect, n) != 0) {
        Log("hook %08lX: bytes differ, skipped", addr);
        return nullptr;
    }
    auto tramp = static_cast<unsigned char*>(VirtualAlloc(nullptr, 32, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
    memcpy(tramp, p, n);
    tramp[n] = 0xE9;
    *reinterpret_cast<DWORD*>(tramp + n + 1) = (addr + n) - (DWORD)(tramp + n + 5);
    DWORD old;
    VirtualProtect(p, n, PAGE_EXECUTE_READWRITE, &old);
    p[0] = 0xE9;
    *reinterpret_cast<DWORD*>(p + 1) = (DWORD)dst - (addr + 5);
    for (size_t i = 5; i < n; ++i) p[i] = 0x90;
    VirtualProtect(p, n, old, &old);
    FlushInstructionCache(GetCurrentProcess(), p, n);
    Log("hook %08lX installed", addr);
    return tramp;
}

typedef void(__cdecl* CandFn)(void*, DWORD, void*, void*, unsigned char*, void*, void*, void*);
typedef void(__cdecl* RayHitFn)(void*, void*, void*, void*, void*, DWORD, void*, void*, void*, void*);
typedef void(__cdecl* AddFn)(void*, void*);
typedef void*(__cdecl* MapFn)(void*, void*, int, DWORD*, DWORD*, int);
typedef char(__cdecl* SkipFn)(void*, void*, DWORD, DWORD);
typedef char*(__thiscall* FilterFn)(void*, char*, void*, void*);
typedef int(__thiscall* AcceptFn)(void*, DWORD);

CandFn g_origCand;
RayHitFn g_origRayHit;
AddFn g_origAdd;
const MapFn kMap = reinterpret_cast<MapFn>(0x86247D);
const SkipFn kSkip = reinterpret_cast<SkipFn>(0x87FD25);

__declspec(thread) void* g_curActor;   // corpse actor of the candidate being processed
__declspec(thread) DWORD g_curFlags;
__declspec(thread) int g_inRare;        // inside a line check whose (caller, flags) is rare
__declspec(thread) void* g_singleCaller;

// --- Line check call-site statistics ------------------------------------------
// Per-frame traces (camera, aim, AI sight) run thousands of times; a gunshot is
// rare. Every call of a (caller, flags) key seen fewer than kRareLimit times is
// logged in full, together with the candidate/hit details inside it.
constexpr LONG kRareLimit = 400;
struct Key { void* caller; DWORD flags; LONG count; };
Key g_keys[4096];

LONG Count(void* caller, DWORD flags) {
    DWORD h = ((DWORD)(UINT_PTR)caller * 2654435761u) ^ (flags * 40503u);
    for (DWORD i = 0; i < 4096; ++i) {
        Key& k = g_keys[(h + i) & 4095];
        if (k.caller == caller && k.flags == flags) return InterlockedIncrement(&k.count);
        if (!k.caller) {
            EnterCriticalSection(&g_cs);
            if (!k.caller) { k.flags = flags; k.caller = caller; }
            LeaveCriticalSection(&g_cs);
            if (k.caller == caller && k.flags == flags) return InterlockedIncrement(&k.count);
        }
    }
    return kRareLimit + 1;
}

void DescribeHits(char* out, size_t n, void* list) {
    size_t used = 0;
    out[0] = 0;
    for (int i = 0; list && i < 6 && used + 120 < n; ++i, list = At<void*>(list, 0)) {
        void* a = At<void*>(list, 4);
        used += snprintf(out + used, n - used, " [%p vt %08lX 64 %08lX 60 %08lX rag %p t %.3f]", a, a ? At<DWORD>(a, 0) : 0,
                         a ? At<DWORD>(a, 0x64) : 0, a ? At<DWORD>(a, 0x60) : 0, a ? At<void*>(a, 0x29C) : nullptr,
                         At<float>(list, 0x34));
    }
}

typedef void*(__thiscall* MultiFn)(void*, void*, void*, void*, void*, void*, DWORD, void*, void*, void*, void*);
typedef int(__thiscall* SingleFn)(void*, void*, void*, void*, void*, DWORD, void*, void*);
MultiFn g_origMulti;
SingleFn g_origSingle;

void* __fastcall HookMulti(void* level, void*, void* mem, void* end, void* start, void* a4, void* a5, DWORD flags,
                           void* extent, void* src, void* a9, void* a10) {
    void* caller = _ReturnAddress();
    if (caller == reinterpret_cast<void*>(0x7D75A6) && g_singleCaller) caller = g_singleCaller;
    LONG n = Count(caller, flags);
    bool rare = n <= kRareLimit;
    int prev = g_inRare;
    g_inRare = rare;
    void* res = g_origMulti(level, mem, end, start, a4, a5, flags, extent, src, a9, a10);
    g_inRare = prev;
    if (rare) {
        char hits[900];
        DescribeHits(hits, sizeof hits, res);
        Log("TRACE #%ld caller %p flags %08lX src %p (vt %08lX) start %.0f %.0f %.0f end %.0f %.0f %.0f hits:%s", n, caller,
            flags, src, src ? At<DWORD>(src, 0) : 0, At<float>(start, 0), At<float>(start, 4), At<float>(start, 8),
            At<float>(end, 0), At<float>(end, 4), At<float>(end, 8), hits);
    }
    return res;
}

int __fastcall HookSingle(void* level, void*, void* hit, void* src, void* end, void* start, DWORD flags, void* extent,
                          void* a7) {
    void* prev = g_singleCaller;
    g_singleCaller = _ReturnAddress();
    int r = g_origSingle(level, hit, src, end, start, flags, extent, a7);
    g_singleCaller = prev;
    return r;
}

void Probe(void* src, DWORD flags, void* filt, void* rayColl, unsigned char* c) {
    if (c && At<void*>(c, 0) && rayColl != c && At<BYTE>(c, 0x18) != 2) {
        DWORD fi = At<DWORD>(c, 0x1C);
        void* ud = At<void*>(c + (signed char)At<BYTE>(c, 0x10), 0xC);
        DWORD o1 = 0, o2 = 0;
        void* actor = kMap(ud, c, -1, &o1, &o2, 0);
        if (HasRagdoll(actor)) {
            char fr = 0;
            FilterFn f = (*reinterpret_cast<FilterFn**>(filt))[1];
            char filterOk = *f(filt, &fr, rayColl, c);
            int skip = o2 ? -1 : kSkip(src, actor, flags, o1);
            int accept = (*reinterpret_cast<AcceptFn**>(actor))[0x98 / 4](actor, flags);
            char d[400], line[700];
            Describe(d, sizeof d, actor);
            snprintf(line, sizeof line,
                     "CAND flags %08lX src %p (vt %08lX) rayFI %08lX bodyFI %08lX layer %2lu filter %d o2 %lu skip(87FD25) %d accept(98) %d | %s",
                     flags, src, src ? At<DWORD>(src, 0) : 0, At<DWORD>(rayColl, 0x1C), fi, fi & 0x1F, filterOk, o2,
                     skip, accept, d);
            LogOnce(line);
            g_curActor = actor;
            g_curFlags = flags;
        }
    }
}

volatile LONG g_probeFaults;

void __cdecl HookCand(void* src, DWORD flags, void* filt, void* rayColl, unsigned char* c, void* a6, void* a7, void* a8) {
    void* prevActor = g_curActor;
    DWORD prevFlags = g_curFlags;
    g_curActor = nullptr;
    if (g_inRare && g_probeFaults < 5) {
        __try {
            Probe(src, flags, filt, rayColl, c);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            InterlockedIncrement(&g_probeFaults);
            g_curActor = nullptr;
            Log("probe fault (%ld)", g_probeFaults);
        }
    }
    g_origCand(src, flags, filt, rayColl, c, a6, a7, a8);
    g_curActor = prevActor;
    g_curFlags = prevFlags;
}

void __cdecl HookRayHit(void* ud, void* src, void* a3, void* a4, void* hit, DWORD flags, void* a7, void* a8, void* a9, void* a10) {
    if (g_curActor) {
        char line[200];
        snprintf(line, sizeof line, "RAYHIT flags %08lX src %p actor %p", flags, src, g_curActor);
        LogOnce(line);
    }
    g_origRayHit(ud, src, a3, a4, hit, flags, a7, a8, a9, a10);
}

void __cdecl HookAdd(void* result, void* list) {
    if (result && g_inRare) {
        void* actor = At<void*>(result, 4);
        if (HasRagdoll(actor)) {
            char line[200];
            snprintf(line, sizeof line, "ADDED actor %p (flags of current candidate %08lX, time %.3f)", actor,
                     g_curFlags, At<float>(result, 0x34));
            LogOnce(line);
        }
    }
    g_origAdd(result, list);
}

void Install() {
    static const unsigned char cand[] = {0x55, 0x8B, 0xEC, 0x51, 0x51};
    static const unsigned char rayhit[] = {0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x6C};
    static const unsigned char add[] = {0x55, 0x8B, 0xEC, 0x51, 0x51};
    g_origCand = reinterpret_cast<CandFn>(MakeHook(0x87FDA2, cand, sizeof cand, (void*)&HookCand));
    g_origRayHit = reinterpret_cast<RayHitFn>(MakeHook(0x87FFBA, rayhit, sizeof rayhit, (void*)&HookRayHit));
    g_origAdd = reinterpret_cast<AddFn>(MakeHook(0x87FC24, add, sizeof add, (void*)&HookAdd));
    static const unsigned char multi[] = {0x55, 0x8B, 0xEC, 0xB8, 0x00, 0x10, 0x00, 0x00};
    static const unsigned char single[] = {0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x0C};
    g_origMulti = reinterpret_cast<MultiFn>(MakeHook(0x7D6B9C, multi, sizeof multi, (void*)&HookMulti));
    g_origSingle = reinterpret_cast<SingleFn>(MakeHook(0x7D7553, single, sizeof single, (void*)&HookSingle));
}

}  // namespace

BOOL APIENTRY DllMain(HMODULE module, DWORD reason, LPVOID) {
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(module);
        InitializeCriticalSection(&g_cs);
        g_mainThread = GetCurrentThreadId();
        char path[MAX_PATH];
        GetModuleFileNameA(module, path, MAX_PATH);
        if (char* slash = strrchr(path, '\\')) strcpy_s(slash + 1, path + MAX_PATH - slash - 1, "CorpseHitsDiag.log");
        g_log = _fsopen(path, "w", _SH_DENYWR);
        Log("CorpseHitsDiag loaded, main thread %lu", g_mainThread);
        Install();
    }
    return TRUE;
}

// ConvictionCorpseHits - Ultimate ASI Loader plugin for Splinter Cell: Conviction (PC, 32-bit).
//
// Makes corpses shootable (hit reaction + blood) after they come to rest.
//
// Reverse-engineering notes (Conviction_game.exe, image base 0x400000):
//   Gunshots: the weapon (e.g. AGI_Gun_Pistol_MP446) traces with
//   ULevel::SingleLineCheck (0x7D7553, flags 0xC9400004, call at 0x571315) and
//   MultiLineCheck (0x7D6B9C, 0x89400004) -> Havok ray casts on layer 21 (the
//   default from 0x8C7A02). Hits are filtered (0x571407) and processed per hit in
//   0x5402A8, which spawns the impact (blood) through 0x514BA3 + 0x53CFAA.
//
//   Why a settled corpse ignores bullets (three separate gates):
//   1. While a guard falls, bullets hit his upright collision capsule (+0x2B8,
//      layer 10). When he lands the game clears pawn+0x60 & 0x200 and the capsule
//      drops to layer 6 (no collision). The ragdoll bodies (pawn+0x29C) are on
//      layer 11, which the world filter (hkEGroupFilter, table at +0x34) excludes
//      for ray layer 21: 0x8C75F9 push 0x200000 ; push 0x0190F70E ; call 0x9093E0.
//   2. Per-hit loop 0x5403FA: the impact is only spawned when the weapon's
//      IsValidHitTarget (0x53D4B5) accepts the actor; a dead NPC fails it.
//   3. 0x53CFAA returns without an impact for a dead pawn whose
//      pawn+0x60 & 0x200 is clear (i.e. one that has landed):
//          0x53CFE9 test word [esi+60h], 200h ; 0x53CFEF je 53D173h
//
//   BulletsHitCorpses patches all three: adds layer 11 (0x800) to the layer-21
//   mask; wraps the 0x53D4B5 call at 0x5403FD so a dead pawn with a ragdoll is
//   accepted (impact only; the damage call at 0x5403BD is untouched); and NOPs
//   the je at 0x53CFEF.
//
//   Co-op: a bullet that hits a settled ragdoll makes the result depend on both
//   PCs' Havok ragdolls being in exactly the same place, which nothing shows is
//   true. So the layer mask is decided per map: the layer-21 call to
//   enableCollisionsUsingBitfield (0x9093E0, thiscall (mask, layers)) in the
//   world's filter setup 0x8C7495 is redirected, and when a physics world is
//   created in a networked session ([0x142DFC4] != 0) the mask stays vanilla and
//   the impact gate / target check are put back too. Offline maps get all three.
//
//   RagdollRestSeconds: non-pooled corpses go on a corpse list (0x58FA78);
//   sub_586530(dt) deletes their ragdoll once it has been at rest for 5 s
//   (0x58659A comiss xmm0, [0x100B940]). The comiss operand is redirected to a
//   float owned by this plugin (default FLT_MAX = never).

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <float.h>
#include <share.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "scc.h"

using scc::g_log;
using scc::OpenLog;
using scc::Log;

namespace {

struct Pattern {
    const short* bytes;
    size_t len;
};

// --- Patch 1: projectile ray layer vs. corpse ragdoll layer ------------------
// 68 00 00 10 00        push 100000h        ; layer 20
// 68 9E FF 90 01        push 190FF9Eh
// 8B CE                 mov  ecx, esi
// E8 ?? ?? ?? ??        call enableCollisionsUsingBitfield
// 68 00 00 20 00        push 200000h        ; layer 21 (projectile rays)
// 68 0E F7 90 01        push 190F70Eh       ; mask (layer 11 added by the hook)
// 8B CE E8              mov ecx, esi ; call ...  ; <- redirected to Hook_Layer21
const short kLayerBytes[] = {
    0x68, 0x00, 0x00, 0x10, 0x00,
    0x68, 0x9E, 0xFF, 0x90, 0x01,
    0x8B, 0xCE,
    0xE8, -1, -1, -1, -1,
    0x68, 0x00, 0x00, 0x20, 0x00,
    0x68, 0x0E, 0xF7, 0x90, 0x01,
    0x8B, 0xCE, 0xE8,
};
const Pattern kLayerPattern = {kLayerBytes, sizeof(kLayerBytes) / sizeof(kLayerBytes[0])};
constexpr size_t kLayerImmOffset = 23;      // imm32 of "push 190F70Eh" (the mask the hook adds layer 11 to)
constexpr size_t kLayerFirstCall = 12;      // the layer-20 call (same function, checked only)
constexpr size_t kLayerCallOffset = 29;     // the layer-21 call, redirected
constexpr DWORD kLayerSite = 0x8C75E8;
constexpr DWORD kCorpseLayerBit = 1u << 11;
constexpr DWORD G_NetSession = 0x0142DFC4;  // != 0: networked lockstep session

// True in a networked session. Treated as networked if the flag can't be read.
bool Networked() {
    __try {
        return *reinterpret_cast<volatile DWORD*>(G_NetSession) != 0;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return true;
    }
}

// --- Patch 2: corpse ragdoll removal timer -----------------------------------
// f3 0f 10 46 04        movss  xmm0, [esi+4]        ; restTime
// f3 0f 58 45 08        addss  xmm0, [ebp+8]        ; += dt
// 0f 2f 05 ?? ?? ?? ??  comiss xmm0, [threshold]    ; 5.0f
// f3 0f 11 46 04        movss  [esi+4], xmm0
// 0f 86 ?? ?? ?? ??     jbe    keep_ragdoll
// 8b 03 8b cb ff 90 d0 03 00 00   mov eax,[ebx]; mov ecx,ebx; call [eax+3D0h]
const short kTimerBytes[] = {
    0xF3, 0x0F, 0x10, 0x46, 0x04,
    0xF3, 0x0F, 0x58, 0x45, 0x08,
    0x0F, 0x2F, 0x05, -1, -1, -1, -1,
    0xF3, 0x0F, 0x11, 0x46, 0x04,
    0x0F, 0x86, -1, -1, -1, -1,
    0x8B, 0x03, 0x8B, 0xCB, 0xFF, 0x90, 0xD0, 0x03, 0x00, 0x00,
};
const Pattern kTimerPattern = {kTimerBytes, sizeof(kTimerBytes) / sizeof(kTimerBytes[0])};
constexpr size_t kTimerOperandOffset = 13;  // disp32 of the comiss
constexpr DWORD kTimerSite = 0x586590;
constexpr float kGameDefault = 5.0f;

// --- Patch 3: impact skipped for a landed dead pawn (in 0x53CFAA) ------------
// 8b 06 8b ce ff 90 d0 02 00 00   mov eax,[esi]; mov ecx,esi; call [eax+2D0h]
// 85 c0 74 0c                     test eax,eax; je ...
// 66 f7 46 60 00 02               test word [esi+60h], 200h
// 0f 84 ?? ?? ?? ??               je no_impact          ; <- NOPed
const short kImpactBytes[] = {
    0x8B, 0x06, 0x8B, 0xCE, 0xFF, 0x90, 0xD0, 0x02, 0x00, 0x00,
    0x85, 0xC0, 0x74, 0x0C,
    0x66, 0xF7, 0x46, 0x60, 0x00, 0x02,
    0x0F, 0x84,
};
const Pattern kImpactPattern = {kImpactBytes, sizeof(kImpactBytes) / sizeof(kImpactBytes[0])};
constexpr size_t kImpactJeOffset = 20;
constexpr DWORD kImpactSite = 0x53CFDB;

// --- Patch 4: per-hit impact target check (in 0x5402A8) ----------------------
// 57                    push edi            ; hit actor
// 8b cb                 mov  ecx, ebx       ; weapon
// e8 ?? ?? ?? ??        call IsValidHitTarget (0x53D4B5)   ; <- redirected
// 85 c0 74 ??           test eax,eax; je ...
// ff 76 08 8b cf        push [esi+8]; mov ecx,edi
// e8 ?? ?? ?? ?? 85 c0 7e
const short kTargetBytes[] = {
    0x57, 0x8B, 0xCB, 0xE8, -1, -1, -1, -1,
    0x85, 0xC0, 0x74, -1,
    0xFF, 0x76, 0x08, 0x8B, 0xCF,
    0xE8, -1, -1, -1, -1, 0x85, 0xC0, 0x7E,
};
const Pattern kTargetPattern = {kTargetBytes, sizeof(kTargetBytes) / sizeof(kTargetBytes[0])};
constexpr size_t kTargetCallOffset = 3;
constexpr DWORD kTargetSite = 0x5403FA;
constexpr DWORD kTargetOriginal = 0x53D4B5;

typedef int(__thiscall* ValidTargetFn)(void* weapon, void* actor);
ValidTargetFn g_validTarget = nullptr;
volatile LONG g_overrides = 0;

float g_threshold = FLT_MAX;
char g_dir[MAX_PATH];

float ReadFloat(const char* ini, const char* key, float def) {
    char buf[64];
    GetPrivateProfileStringA("MAIN", key, "", buf, sizeof(buf), ini);
    if (!buf[0]) return def;
    char* end = nullptr;
    float v = strtof(buf, &end);
    return end == buf ? def : v;
}

// RagdollRestSeconds: 0 (or less) = never, else 0..3600 s.
float RestSeconds(const char* ini) {
    float v = ReadFloat(ini, "RagdollRestSeconds", 0.0f);
    if (!(v > 0.0f)) return 0.0f;
    return v > 3600.0f ? 3600.0f : v;
}

// Finds the pattern inside the executable sections of the module. Returns
// nullptr unless there is exactly one match.
unsigned char* FindPattern(HMODULE module, const Pattern& pat) {
    auto base = reinterpret_cast<unsigned char*>(module);
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS*>(base + reinterpret_cast<IMAGE_DOS_HEADER*>(base)->e_lfanew);
    IMAGE_SECTION_HEADER* sec = IMAGE_FIRST_SECTION(nt);
    unsigned char* found = nullptr;
    for (WORD i = 0; i < nt->FileHeader.NumberOfSections; ++i, ++sec) {
        if (!(sec->Characteristics & IMAGE_SCN_MEM_EXECUTE)) continue;
        unsigned char* p = base + sec->VirtualAddress;
        size_t size = sec->Misc.VirtualSize;
        if (size < pat.len) continue;
        for (size_t off = 0; off + pat.len <= size; ++off) {
            size_t k = 0;
            while (k < pat.len && (pat.bytes[k] < 0 || p[off + k] == (unsigned char)pat.bytes[k])) ++k;
            if (k != pat.len) continue;
            if (found) return nullptr;  // ambiguous
            found = p + off;
        }
    }
    return found;
}

bool WriteDword(unsigned char* where, DWORD value) {
    DWORD old;
    if (!VirtualProtect(where, 4, PAGE_EXECUTE_READWRITE, &old)) return false;
    memcpy(where, &value, 4);
    VirtualProtect(where, 4, old, &old);
    FlushInstructionCache(GetCurrentProcess(), where, 4);
    return true;
}

void* KnownVa(HMODULE exe, DWORD va) {
    return reinterpret_cast<void*>((UINT_PTR)exe - 0x400000 + va);
}

// Sites written by the patches and their original contents, so they can be switched back.
unsigned char* g_layerCall = nullptr;
unsigned char* g_impactJe = nullptr;
unsigned char g_impactOrig[6];
unsigned char* g_targetCall = nullptr;
DWORD g_targetOrigRel = 0;
unsigned char* g_timerOperand = nullptr;
bool g_hitsOn = false;     // BulletsHitCorpses is wanted (INI)
bool g_codeOn = false;     // the impact gate / target check patches are written
bool g_mapHits = false;    // the current map's physics world lets bullets hit corpses
bool g_hitsTried = false;  // their sites were searched for
bool g_timerTried = false;

typedef void(__thiscall* EnableBitsFn)(void* filter, DWORD mask, DWORD layers);
EnableBitsFn g_enableBits = nullptr;

void SetCode(bool on);

// The layer-21 enableCollisionsUsingBitfield call of the world filter setup: runs once per physics world (map).
void __fastcall Hook_Layer21(void* filter, void* /*edx*/, DWORD mask, DWORD layers) {
    bool net = Networked();
    g_mapHits = g_hitsOn && !net;
    SetCode(g_mapHits);
    Log("Physics world created (%s): bullets %s settled corpses on this map.", net ? "networked session" : "offline",
        g_mapHits ? "hit" : "pass through");
    g_enableBits(filter, g_mapHits ? (mask | kCorpseLayerBit) : mask, layers);
}

void PatchLayer(HMODULE exe) {
    unsigned char* site = FindPattern(exe, kLayerPattern);
    if (!site) {
        Log("Projectile layer setup not found (or found more than once). Unsupported build; bullets still pass through settled corpses.");
        return;
    }
    unsigned char* call = site + kLayerCallOffset;
    LONG rel, rel20;
    memcpy(&rel, call + 1, 4);
    memcpy(&rel20, site + kLayerFirstCall + 1, 4);
    unsigned char* target = call + 5 + rel;
    if (target != site + kLayerFirstCall + 5 + rel20) {
        Log("Layer 21 call goes to %p, not to the layer 20 call's function; layer mask unchanged.", target);
        return;
    }
    g_enableBits = reinterpret_cast<EnableBitsFn>(target);
    LONG newRel = static_cast<LONG>(reinterpret_cast<UINT_PTR>(&Hook_Layer21) - reinterpret_cast<UINT_PTR>(call + 5));
    if (!WriteDword(call + 1, static_cast<DWORD>(newRel))) {
        Log("VirtualProtect failed (%lu); layer mask unchanged.", GetLastError());
        return;
    }
    g_layerCall = call;
    DWORD mask;
    memcpy(&mask, site + kLayerImmOffset, 4);
    Log("Projectile ray layer 21 setup call at %p (expected %p) -> %p: from the next map, offline maps get mask "
        "%08lX -> %08lX (corpse layer 11 added; networked sessions keep it vanilla).",
        call, static_cast<unsigned char*>(KnownVa(exe, kLayerSite)) + kLayerCallOffset, &Hook_Layer21, mask,
        mask | kCorpseLayerBit);
}

void PatchTimer(HMODULE exe, float seconds) {
    unsigned char* site = FindPattern(exe, kTimerPattern);
    if (!site) {
        Log("Corpse ragdoll timer code not found (or found more than once). Unsupported build; timer unchanged.");
        return;
    }
    unsigned char* operand = site + kTimerOperandOffset;
    float* original = *reinterpret_cast<float**>(operand);
    float originalValue = 0.0f;
    __try {
        originalValue = *original;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        Log("Threshold operand %p is not readable; timer unchanged.", original);
        return;
    }
    Log("Timer check at %p (expected %p), threshold %p = %.3f s", site, KnownVa(exe, kTimerSite), original,
        originalValue);
    if (originalValue != kGameDefault) {
        Log("Note: game threshold is %.3f, not the expected %.1f", originalValue, kGameDefault);
    }

    g_threshold = seconds > 0.0f ? seconds : FLT_MAX;
    if (!WriteDword(operand, static_cast<DWORD>(reinterpret_cast<UINT_PTR>(&g_threshold)))) {
        Log("VirtualProtect failed (%lu); timer unchanged.", GetLastError());
        return;
    }
    g_timerOperand = operand;
    if (seconds > 0.0f) {
        Log("Corpse ragdolls now removed after %.2f s at rest (game: %.2f s).", seconds, originalValue);
    } else {
        Log("Corpse ragdolls are never removed.");
    }
}

// Replaces the call to the weapon's IsValidHitTarget in the impact branch of the
// per-hit loop. The damage call earlier in the loop still uses the original.
int __fastcall ImpactTargetOk(void* weapon, void* /*edx*/, void* actor) {
    int r = g_validTarget(weapon, actor);
    if (!r && actor && g_codeOn && !Networked()) {
        __try {
            DWORD flags64 = *reinterpret_cast<DWORD*>(static_cast<char*>(actor) + 0x64);
            void* ragdoll = *reinterpret_cast<void**>(static_cast<char*>(actor) + 0x29C);
            if ((flags64 & 0x200000) && ragdoll) {  // dead, ragdoll present
                r = 1;
                LONG n = InterlockedIncrement(&g_overrides);
                if (n <= 20) Log("Impact allowed on corpse %p (ragdoll %p) [%ld]", actor, ragdoll, n);
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
    }
    return r;
}

bool WriteBytes(unsigned char* where, const void* bytes, size_t n) {
    DWORD old;
    if (!VirtualProtect(where, n, PAGE_EXECUTE_READWRITE, &old)) return false;
    memcpy(where, bytes, n);
    VirtualProtect(where, n, old, &old);
    FlushInstructionCache(GetCurrentProcess(), where, n);
    return true;
}

void PatchImpactGate(HMODULE exe) {
    unsigned char* site = FindPattern(exe, kImpactPattern);
    if (!site) {
        Log("Impact gate (dead + landed) not found (or found more than once). Unsupported build; no blood on settled corpses.");
        return;
    }
    unsigned char* je = site + kImpactJeOffset;
    memcpy(g_impactOrig, je, sizeof(g_impactOrig));
    g_impactJe = je;  // written by SetCode
    Log("Impact gate je at %p (expected %p): NOPed while bullets hit corpses, so landed corpses get impacts.", je,
        static_cast<unsigned char*>(KnownVa(exe, kImpactSite)) + kImpactJeOffset);
}

void PatchTargetCheck(HMODULE exe) {
    unsigned char* site = FindPattern(exe, kTargetPattern);
    if (!site) {
        Log("Impact target check not found (or found more than once). Unsupported build; check unchanged.");
        return;
    }
    unsigned char* call = site + kTargetCallOffset;
    LONG rel;
    memcpy(&rel, call + 1, 4);
    unsigned char* target = call + 5 + rel;
    g_validTarget = reinterpret_cast<ValidTargetFn>(target);
    g_targetCall = call;  // written by SetCode
    g_targetOrigRel = static_cast<DWORD>(rel);
    Log("Impact target check call at %p (expected %p), original %p (expected %p) -> wrapper %p.", call,
        static_cast<unsigned char*>(KnownVa(exe, kTargetSite)) + kTargetCallOffset, target,
        KnownVa(exe, kTargetOriginal), &ImpactTargetOk);
}

// Writes (on) or restores (off) the impact gate and target check. Game thread only: world creation and
// ConvictionReload, never while a shot is being processed.
void SetCode(bool on) {
    if (on == g_codeOn) return;
    if (g_impactJe) {
        const unsigned char nops[6] = {0x90, 0x90, 0x90, 0x90, 0x90, 0x90};
        if (!WriteBytes(g_impactJe, on ? nops : g_impactOrig, sizeof(nops)))
            Log("VirtualProtect failed (%lu); impact gate unchanged.", GetLastError());
    }
    if (g_targetCall) {
        LONG wrap = static_cast<LONG>(reinterpret_cast<UINT_PTR>(&ImpactTargetOk) -
                                      reinterpret_cast<UINT_PTR>(g_targetCall + 5));
        if (!WriteDword(g_targetCall + 1, on ? static_cast<DWORD>(wrap) : g_targetOrigRel))
            Log("VirtualProtect failed (%lu); target check unchanged.", GetLastError());
    }
    g_codeOn = on;
}

// Switches the BulletsHitCorpses patches on or off (sites searched on first use) and sets the timer.
// The layer mask follows from the next physics world; the impact patches follow at once (never in a networked
// session).
void SetState(HMODULE exe, bool hits, float seconds) {
    if (hits && !g_hitsTried) {
        g_hitsTried = true;
        PatchLayer(exe);
        PatchImpactGate(exe);
        PatchTargetCheck(exe);
    }
    if (g_hitsTried && hits != g_hitsOn)
        Log(hits ? "BulletsHitCorpses on (the layer mask applies from the next map)."
                 : "BulletsHitCorpses off (the layer mask applies from the next map).");
    g_hitsOn = hits;
    if (!hits) g_mapHits = false;  // the current map's mask may still let rays through; impacts stay vanilla
    SetCode(hits && !Networked() && (g_mapHits || !g_layerCall));
    if (g_timerOperand) {
        g_threshold = seconds > 0.0f ? seconds : FLT_MAX;
        if (seconds > 0.0f) Log("Corpse ragdolls now removed after %.2f s at rest.", seconds);
        else Log("Corpse ragdolls are never removed.");
    } else if (seconds != kGameDefault && !g_timerTried) {
        g_timerTried = true;
        PatchTimer(exe, seconds);
    }
}

bool g_enabled = false;  // Enabled at startup (needs a restart)

void Apply() {
    char ini[MAX_PATH];
    snprintf(ini, sizeof(ini), "%s\\ConvictionCorpseHits.ini", g_dir);
    bool enabled = GetPrivateProfileIntA("MAIN", "Enabled", 1, ini) != 0;
    bool layer = GetPrivateProfileIntA("MAIN", "BulletsHitCorpses", 1, ini) != 0;
    float seconds = RestSeconds(ini);
    if (GetPrivateProfileIntA("MAIN", "Log", 1, ini)) {
        g_log = OpenLog(g_dir, "ConvictionCorpseHits");
    }
    Log("ConvictionCorpseHits loaded");

    if (!enabled) {
        Log("Enabled = 0; nothing changed.");
        return;
    }

    g_enabled = true;
    if (!layer) Log("BulletsHitCorpses = 0; layer mask, impact gate and target check unchanged.");
    if (seconds == kGameDefault) Log("RagdollRestSeconds = 5; timer unchanged.");
    SetState(GetModuleHandleA(nullptr), layer, seconds);
}

}  // namespace

BOOL APIENTRY DllMain(HMODULE module, DWORD reason, LPVOID) {
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(module);
        if (!scc::IsGameProcess()) return TRUE;
        GetModuleFileNameA(module, g_dir, MAX_PATH);
        if (char* slash = strrchr(g_dir, '\\')) *slash = '\0';
        Apply();
    }
    return TRUE;
}

// Re-reads this mod's INI and applies every setting that can change while the game runs.
// Called by Conviction.Sync on the game thread, outside a running co-op match. Returns 1.
// BulletsHitCorpses and RagdollRestSeconds switch the patches; Enabled needs a restart (0 at startup =
// the game is never touched). The layer mask is read when a map's physics world is created.
extern "C" __declspec(dllexport) int __cdecl ConvictionReload() {
    if (!g_dir[0]) return 1;
    char ini[MAX_PATH];
    snprintf(ini, sizeof(ini), "%s\\ConvictionCorpseHits.ini", g_dir);
    bool layer = GetPrivateProfileIntA("MAIN", "BulletsHitCorpses", 1, ini) != 0;
    float seconds = RestSeconds(ini);
    Log("Settings reloaded (Conviction.Sync): Enabled=%d (startup value) BulletsHitCorpses=%d RagdollRestSeconds=%.2f",
        g_enabled, layer, seconds);
    if (g_enabled) SetState(GetModuleHandleA(nullptr), layer, seconds);
    return 1;
}

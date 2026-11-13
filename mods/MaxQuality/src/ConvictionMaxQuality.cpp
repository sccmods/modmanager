// ConvictionMaxQuality - Ultimate ASI Loader plugin for Splinter Cell: Conviction (PC, 32-bit).
// Formerly ConvictionMaxLOD. Spends memory and GPU time on detail the game normally saves.
//
// Two parts, both configured in ConvictionMaxQuality.ini:
//
// [Renderer] - fields of the engine's l3d::Options block, kept pinned at run time.
//   l3d::Options is returned by Lead3DEngine.dll!?GetOptions@l3d@@YAPAUOptions@1@XZ
//   (LeadD3DRender.dll timestamp 0x4C097A39):
//   +0x117 bool  LOD enabled        (console: l3d-toggle-lod)      default 1
//   +0x118 float LOD screen size 1  (console: l3d-lod-size1=)      default 0.18
//   +0x11C float LOD screen size 2  (console: l3d-lod-size2=)      default 0.045
//   +0x214 int   mips dropped at texture load (TextureQuality: Low 2, Medium 1, High 0)
//   +0x218 int   minimum texture size for that drop (Low/Medium 512, High 4096)
//   +0x21C int   far cull distance  (video option CullDistance, cm; 0 = unlimited)
//   Renderer LOD pick (LeadD3DRender+0x824F): if (!opt->lodEnabled) lod = 0.
//   Far fade (LeadD3DRender+0x3132B): skipped entirely when CullDistance == 0.
//   GPU vis-query cFarCullDistance (LeadD3DRender+0x32969): FLT_MAX when 0.
//   Texture mip drop: Lead3DEngine+0x2792E reads +0x214/+0x218 as each asset pack loads.
//
//   Screen-size culling (small objects popping in, e.g. pipe holders):
//   The GPU visibility pass (vertex shader with cScreenCull = c228..) tests each
//   object as  frustum * typeEnabled * farCull * (projSize >= z^2 * c228[type].y).
//   c228[type].y = view[0x6234] * g_ScreenCullScale, where g_ScreenCullScale is
//   a .data float (LeadD3DRender+0x2E5750, default 1.0) read by
//   "mulss xmm0,[g]" at +0x32AAD (main pass) and "mulss xmm1,[g]" at +0x30EA0.
//   Setting it to 0 removes only the size test; frustum/occlusion stay on.
//
//   LODDistance f: LOD screen sizes (+0x118 / +0x11C) / f^2, so high LODs hold to f x the distance.
//   ShadowDistance f: +0x1D0 (min screen coverage of a shadowed light) / f^2 and +0x1D4 (shadow
//   distance multiplier) * f, on the values the video-options apply (exe 0x78D5F0) wrote.
//   NearEffects: exe 0x85E79D "mov al,[eax+100h]" (environment detail) -> "xor al,al" + 4 NOPs, so
//   the near-distance particle check behaves as at detail 0 on every setting. Live, code patch.
//
// [Limits] - keys of the INIs packed in UMDS\Conviction.umd (effect pools, corpse limits, ...),
//   changed in memory as the game reads them at start-up. Same mechanism as ConvictionINI (see
//   notes\ini-overrides.md): a chained hook on FConfigFile::Read (0x43E7B0); after the original
//   returns, the values are set through GConfig's SetString (vtable +0x3C) and the file's Dirty
//   flag is restored so nothing is written back. Installed last, this hook runs outermost, so its
//   values win over a ConvictionINI_<Name>.ini that sets the same key.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <share.h>
#include "scc.h"

using scc::g_log;
using scc::g_ini;
using scc::OpenLog;
using scc::Log;
using scc::ReadFloat;
using scc::CheckBytes;
using scc::WriteCode;

namespace {

char g_dir[MAX_PATH];

const char* BaseName(const char* p) {
    const char* b = p;
    for (const char* q = p; *q; ++q)
        if (*q == '\\' || *q == '/') b = q + 1;
    return b;
}

// =============================================================================================
// [Renderer]: l3d::Options
// =============================================================================================
constexpr DWORD kOffLodEnabled = 0x117;
constexpr DWORD kOffLodSize1 = 0x118;
constexpr DWORD kOffLodSize2 = 0x11C;
constexpr DWORD kOffMipDrop = 0x214;
constexpr DWORD kOffMipDropMinSize = 0x218;
constexpr DWORD kOffCullDistance = 0x21C;
constexpr DWORD kOffShadowMinSize = 0x1D0;
constexpr DWORD kOffShadowDist = 0x1D4;

struct Signature {
    DWORD rva;
    unsigned char bytes[8];
    size_t len;
    const char* what;
};

// Instructions in LeadD3DRender.dll that read the fields above. If any differs,
// this is a different build and the offsets cannot be trusted.
const Signature kRenderSigs[] = {
    {0x8266, {0xF3, 0x0F, 0x10, 0x80, 0x18, 0x01, 0x00, 0x00}, 8, "movss xmm0,[eax+118h] (lod size1)"},
    {0x8312, {0x38, 0x81, 0x17, 0x01, 0x00, 0x00}, 6, "cmp [ecx+117h],al (lod enabled)"},
    {0x3132B, {0x8B, 0x80, 0x1C, 0x02, 0x00, 0x00}, 6, "mov eax,[eax+21Ch] (far fade)"},
    {0x32969, {0x8B, 0x80, 0x1C, 0x02, 0x00, 0x00}, 6, "mov eax,[eax+21Ch] (cFarCullDistance)"},
    {0x32AAD, {0xF3, 0x0F, 0x59, 0x05}, 4, "mulss xmm0,[g_ScreenCullScale]"},
    {0x30EA0, {0xF3, 0x0F, 0x59, 0x0D}, 4, "mulss xmm1,[g_ScreenCullScale]"},
};

// Address operand of the mulss instructions above (absolute, relocated by the loader).
constexpr DWORD kScreenCullOperandRva[] = {0x32AAD + 4, 0x30EA0 + 4};

// Lead3DEngine.dll: start of the load-time mip drop (push ebp; mov ebp,esp; push ecx; push ecx;
// call GetMipSkip; test eax,eax; jle). Checked before FullResTextures touches +0x214/+0x218.
constexpr DWORD kMipDropRva = 0x2792E;
const unsigned char kMipDropSig[] = {0x55, 0x8B, 0xEC, 0x51, 0x51, 0xE8, 0xDF, 0x7C, 0xFE, 0xFF, 0x85, 0xC0, 0x0F, 0x8E};

float* g_screenCullScale = nullptr;
bool g_textureSigOk = false;

struct RenderConfig {
    bool forceMaxLod = true;
    int cullDistance = 0;      // -1 = leave the game's value alone
    float lodSize1 = -1.0f;    // < 0 = leave alone (only matters when forceMaxLod = 0)
    float lodSize2 = -1.0f;
    float screenCullScale = 0.0f;  // < 0 = leave alone (game default 1.0)
    bool fullResTextures = true;
    float lodDistance = 1.0f;     // 1 = off
    float shadowDistance = 1.0f;  // 1 = off
    bool nearEffects = false;
    DWORD intervalMs = 250;
};
RenderConfig g_rc;

using GetOptionsFn = unsigned char* (__cdecl*)();

bool VerifyRenderSignatures(HMODULE render) {
    auto base = reinterpret_cast<const unsigned char*>(render);
    bool ok = true;
    for (const Signature& s : kRenderSigs) {
        if (memcmp(base + s.rva, s.bytes, s.len) != 0) {
            Log("Signature mismatch at LeadD3DRender+0x%X (%s)", s.rva, s.what);
            ok = false;
        }
    }
    if (!ok) return false;

    // Both readers must reference the same global inside LeadD3DRender's image.
    DWORD size = reinterpret_cast<const IMAGE_NT_HEADERS*>(
        base + reinterpret_cast<const IMAGE_DOS_HEADER*>(base)->e_lfanew)->OptionalHeader.SizeOfImage;
    UINT_PTR addr[2];
    for (int i = 0; i < 2; ++i) memcpy(&addr[i], base + kScreenCullOperandRva[i], 4);
    if (addr[0] != addr[1] || addr[0] < (UINT_PTR)base || addr[0] + 4 > (UINT_PTR)base + size) {
        Log("Screen-cull global operand mismatch (%p vs %p)", (void*)addr[0], (void*)addr[1]);
        return false;
    }
    g_screenCullScale = reinterpret_cast<float*>(addr[0]);
    return true;
}

unsigned char* SafeGetOptions(GetOptionsFn fn) {
    __try {
        return fn();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return nullptr;  // ResourceDB not created yet
    }
}

// One overridden value: the game's own value (given back when the override is switched off while
// the game runs) and the value this mod last wrote.
template <typename T>
struct Pinned {
    bool on = false;
    T saved{};
    T written{};
};

template <typename T>
bool Pin(T* p, T value, Pinned<T>& s) {
    if (!s.on || *p != s.written) s.saved = *p;  // first time, or the game has set its own value since
    s.on = true;
    s.written = value;
    if (*p == value) return false;
    *p = value;
    return true;
}

// base (or, when base < 0, the game's own value) * mul.
bool PinScaled(float* p, float base, float mul, Pinned<float>& s) {
    if (!s.on || *p != s.written) s.saved = *p;
    return Pin(p, (base >= 0.0f ? base : s.saved) * mul, s);
}

// Override switched off by an INI reload: give the game its value back, unless it has set a new one.
template <typename T>
bool Unpin(T* p, Pinned<T>& s) {
    if (!s.on) return false;
    s.on = false;
    if (*p != s.written) return false;
    *p = s.saved;
    return true;
}

template <typename T>
inline T* At(unsigned char* opts, DWORD off) { return reinterpret_cast<T*>(opts + off); }

struct Pins {
    Pinned<unsigned char> lodEnabled;
    Pinned<float> lodSize1, lodSize2;
    Pinned<int> cullDistance, mipDrop, mipDropMinSize;
    Pinned<float> shadowMinSize, shadowDist;
};
Pins g_pins;                    // for the current Options block (RenderWorker only)
Pinned<float> g_pinScreenCull;  // RenderWorker only
volatile LONG g_reloads = 0;    // bumped by ConvictionReload

// Returns false if the Options block could not be touched. reloaded = the INI was re-read since the
// last call, so a value that changes now is the new setting, not the game resetting it.
bool Enforce(unsigned char* opts, bool first, bool reloaded) {
    __try {
        if (first) {
            Log("Options @ %p: lodEnabled=%u lodSize1=%.4f lodSize2=%.4f mipDrop=%d mipDropMinSize=%d cullDistance=%d",
                opts, opts[kOffLodEnabled], *reinterpret_cast<float*>(opts + kOffLodSize1),
                *reinterpret_cast<float*>(opts + kOffLodSize2), *reinterpret_cast<int*>(opts + kOffMipDrop),
                *reinterpret_cast<int*>(opts + kOffMipDropMinSize), *reinterpret_cast<int*>(opts + kOffCullDistance));
            g_pins = Pins{};  // a new block holds the game's own values
        }
        Pins& s = g_pins;
        bool changed = false, restored = false;
        if (g_rc.forceMaxLod) changed |= Pin<unsigned char>(At<unsigned char>(opts, kOffLodEnabled), 0, s.lodEnabled);
        else restored |= Unpin(At<unsigned char>(opts, kOffLodEnabled), s.lodEnabled);
        // Screen size falls with distance^2.
        float lodMul = 1.0f / (g_rc.lodDistance * g_rc.lodDistance);
        if (g_rc.lodSize1 >= 0.0f || lodMul != 1.0f)
            changed |= PinScaled(At<float>(opts, kOffLodSize1), g_rc.lodSize1, lodMul, s.lodSize1);
        else restored |= Unpin(At<float>(opts, kOffLodSize1), s.lodSize1);
        if (g_rc.lodSize2 >= 0.0f || lodMul != 1.0f)
            changed |= PinScaled(At<float>(opts, kOffLodSize2), g_rc.lodSize2, lodMul, s.lodSize2);
        else restored |= Unpin(At<float>(opts, kOffLodSize2), s.lodSize2);
        float sd = g_rc.shadowDistance;
        if (sd != 1.0f) {
            changed |= PinScaled(At<float>(opts, kOffShadowMinSize), -1.0f, 1.0f / (sd * sd), s.shadowMinSize);
            changed |= PinScaled(At<float>(opts, kOffShadowDist), -1.0f, sd, s.shadowDist);
        } else {
            restored |= Unpin(At<float>(opts, kOffShadowMinSize), s.shadowMinSize);
            restored |= Unpin(At<float>(opts, kOffShadowDist), s.shadowDist);
        }
        if (g_rc.cullDistance >= 0) changed |= Pin(At<int>(opts, kOffCullDistance), g_rc.cullDistance, s.cullDistance);
        else restored |= Unpin(At<int>(opts, kOffCullDistance), s.cullDistance);
        if (g_rc.fullResTextures && g_textureSigOk) {
            changed |= Pin(At<int>(opts, kOffMipDrop), 0, s.mipDrop);
            changed |= Pin(At<int>(opts, kOffMipDropMinSize), 4096, s.mipDropMinSize);
        } else {
            restored |= Unpin(At<int>(opts, kOffMipDrop), s.mipDrop);
            restored |= Unpin(At<int>(opts, kOffMipDropMinSize), s.mipDropMinSize);
        }
        if (changed && !first && !reloaded) Log("Game reset a renderer value; re-applied overrides");
        if ((changed || restored) && reloaded) Log("Renderer values updated from the reloaded INI");
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

// NearEffects (exe): call GetEngine ; mov al,[eax+100h] ; mov [ebp-1],al ; call GetEngine
constexpr DWORD kVaNearEffects = 0x0085E79D;
const BYTE kNearOrig[6] = {0x8A, 0x80, 0x00, 0x01, 0x00, 0x00};
const BYTE kNearPatch[6] = {0x32, 0xC0, 0x90, 0x90, 0x90, 0x90};
int g_nearState = -1;  // -1 = site unchecked, 0 = vanilla, 1 = patched, 2 = unsupported

void ApplyNearEffects(bool on) {
    if (g_nearState == 2 || g_nearState == (int)on) return;
    if (g_nearState < 0) {
        bool ok = GetModuleHandleA(nullptr) == reinterpret_cast<HMODULE>(0x400000) &&
                  CheckBytes(kVaNearEffects - 5, "E8 ?? ?? ?? ?? 8A 80 00 01 00 00 88 45 FF E8");
        if (!ok) {
            g_nearState = 2;
            Log("Unexpected bytes at %08lX (near effects); NearEffects disabled", kVaNearEffects);
            return;
        }
        g_nearState = 0;
        if (!on) return;
    }
    if (!scc::WriteCodeAtomic(kVaNearEffects, on ? kNearPatch : kNearOrig, 6)) {
        Log("VirtualProtect failed at %08lX (near effects)", kVaNearEffects);
        return;
    }
    g_nearState = on;
    Log("NearEffects %s", on ? "on" : "off");
}

DWORD WINAPI RenderWorker(LPVOID) {
    HMODULE engine = nullptr, render = nullptr;
    while (!(engine = GetModuleHandleA("Lead3DEngine.dll")) ||
           !(render = GetModuleHandleA("LeadD3DRender.dll"))) {
        Sleep(100);
    }
    // The signatures hold addresses the loader relocates, and its .data is set up by its DllMain:
    // wait until the loader is done with it.
    scc::WaitModuleReady(render);

    if (!VerifyRenderSignatures(render)) {
        Log("Unsupported renderer build; the [Renderer] options are disabled. Nothing was changed.");
        return 0;
    }
    g_textureSigOk = memcmp(reinterpret_cast<const unsigned char*>(engine) + kMipDropRva, kMipDropSig,
                            sizeof(kMipDropSig)) == 0;
    if (g_rc.fullResTextures && !g_textureSigOk)
        Log("Lead3DEngine mip-drop code differs from the known build; FullResTextures is disabled");

    auto getOptions = reinterpret_cast<GetOptionsFn>(
        GetProcAddress(engine, "?GetOptions@l3d@@YAPAUOptions@1@XZ"));
    if (!getOptions) {
        Log("l3d::GetOptions export not found; [Renderer] options disabled.");
        return 0;
    }

    Log("[Renderer] ForceMaxLOD=%d CullDistance=%d LODSize1=%.4f LODSize2=%.4f ScreenCullScale=%.4f "
        "FullResTextures=%d LODDistance=%.2f ShadowDistance=%.2f NearEffects=%d interval=%lums",
        g_rc.forceMaxLod, g_rc.cullDistance, g_rc.lodSize1, g_rc.lodSize2, g_rc.screenCullScale,
        g_rc.fullResTextures && g_textureSigOk, g_rc.lodDistance, g_rc.shadowDistance, g_rc.nearEffects,
        g_rc.intervalMs);
    if (g_rc.screenCullScale >= 0.0f) {
        Log("ScreenCullScale @ %p: %.4f -> %.4f", g_screenCullScale, *g_screenCullScale, g_rc.screenCullScale);
    }

    unsigned char* last = nullptr;
    LONG seenReloads = g_reloads;
    for (;;) {
        LONG reloads = g_reloads;
        bool reloaded = reloads != seenReloads;
        seenReloads = reloads;
        // .data global, always writable; pinned in case anything restores it.
        if (g_rc.screenCullScale >= 0.0f) Pin(g_screenCullScale, g_rc.screenCullScale, g_pinScreenCull);
        else Unpin(g_screenCullScale, g_pinScreenCull);
        ApplyNearEffects(g_rc.nearEffects);
        unsigned char* opts = SafeGetOptions(getOptions);
        if (opts) {
            bool first = opts != last;
            if (Enforce(opts, first, reloaded)) {
                if (first) Log("Renderer overrides applied");
                last = opts;
            }
        }
        Sleep(g_rc.intervalMs);
    }
}

// =============================================================================================
// [Limits]: INI keys, applied when the game reads the INI
// =============================================================================================
constexpr DWORD FN_ConfigFileRead = 0x0043E7B0;  // void __thiscall(FConfigFile*, const char* name, FFileManager*)
constexpr DWORD FN_MapFind = 0x0043DD0E;         // FConfigFile* __thiscall(TMap<FString,FConfigFile>*, FString*)
constexpr DWORD VA_GConfig = 0x013A0FE0;         // FConfigCache* (char)
constexpr DWORD VA_GConfig2 = 0x013A0FE4;        // second cache created right after it
constexpr DWORD VT_ConfigCacheIni = 0x00F40534;  // TConfigCacheIni<char>
constexpr DWORD CFG_Files = 0x4;                 // TMap<FString, FConfigFile>
constexpr DWORD FILE_Dirty = 0x18;
constexpr DWORD PAIR_Size = 0x34;                // section TMultiMap<FString,FString> pair
constexpr DWORD PAIR_Key = 0x4;
constexpr DWORD PAIR_Value = 0x1C;
constexpr DWORD VF_GetSectionPrivate = 0x28;     // TMultiMap* (section, force, const, file) -> 0x43EFCC
constexpr DWORD VF_SetString = 0x3C;             // (section, key, value, file) -> 0x43F0B1

enum ValueKind { V_INT, V_FLOAT };

struct Limit {
    const char* option;   // key in [Limits]
    const char* file;     // INI in Conviction.umd
    const char* section;
    const char* key;
    ValueKind kind;
    char value[32];       // empty = leave alone
};

// Retail values (bak\Conviction.umd) are in ConvictionMaxQuality.ini next to each option.
Limit g_limits[] = {
    {"DecalPool", "Pools.ini", "Global", "Engine.Decal", V_INT, ""},
    {"ParticleSystemPool", "Pools.ini", "Global", "Engine.ParticleSystem", V_INT, ""},
    {"SpriteEmitterPool", "Pools.ini", "Global", "Engine.SpriteEmitter", V_INT, ""},
    {"WallHitPool", "Pools.ini", "Global", "Echelon.EWallHit", V_INT, ""},
    {"TracerPool", "Pools.ini", "Global", "Echelon.Etracer", V_INT, ""},
    {"SoftCorpseLimit", "AiConfig.ini", "EchelonAI.ECoopSpawner", "m_SoftCorpseLimit", V_INT, ""},
    {"HardCorpseLimit", "AiConfig.ini", "EchelonAI.ECoopSpawner", "m_HardCorpseLimit", V_INT, ""},
    {"CitizenSimDistance", "AiConfig.ini", "Echelon.EchelonLevelInfo", "m_fSimDistThreshold", V_FLOAT, ""},
};

bool g_limitsWanted = false;

void LoadLimits() {
    for (Limit& l : g_limits) {
        l.value[0] = 0;
        char buf[64];
        GetPrivateProfileStringA("Limits", l.option, "", buf, sizeof(buf), g_ini);
        char* end = nullptr;
        double v = strtod(buf, &end);
        if (!buf[0] || end == buf || v < 0) continue;  // blank or negative = leave alone
        if (l.kind == V_INT) snprintf(l.value, sizeof(l.value), "%d", (int)v);
        else snprintf(l.value, sizeof(l.value), "%.1f", v);
        g_limitsWanted = true;
    }
}

struct FakeStr {  // read-only view laid out like FString (0x14 bytes)
    const char* data;
    int num;
    int max;
    int pad0, pad1;
};
static_assert(sizeof(FakeStr) == 0x14, "FString size");

FakeStr Str(const char* s) {
    FakeStr f{};
    f.data = s;
    f.num = f.max = (int)strlen(s) + 1;
    return f;
}

inline void** VT(void* obj) { return *reinterpret_cast<void***>(obj); }

using MapFindFn = void*(__thiscall*)(void* map, FakeStr* key);
using GetSectionFn = BYTE*(__thiscall*)(void* cfg, const char* sec, int force, int isConst, const char* file);
using SetStringFn = void(__thiscall*)(void* cfg, const char* sec, const char* key, const char* val, const char* file);

const char* StrData(BYTE* fstr) {
    const char* d = *reinterpret_cast<const char**>(fstr);
    int num = *reinterpret_cast<int*>(fstr + 4);
    return (num && d) ? d : "";
}

// Current value of sec/key (first one) and how many values the key has.
int CurrentValue(void* cfg, const char* sec, const char* key, const char* file, char* out, size_t outSize) {
    out[0] = 0;
    BYTE* map = reinterpret_cast<GetSectionFn>(VT(cfg)[VF_GetSectionPrivate / 4])(cfg, sec, 0, 1, file);
    if (!map) return 0;
    BYTE* pairs = *reinterpret_cast<BYTE**>(map);
    int num = *reinterpret_cast<int*>(map + 4), n = 0;
    for (int i = 0; i < num; ++i) {
        BYTE* pr = pairs + i * PAIR_Size;
        if (_stricmp(StrData(pr + PAIR_Key), key)) continue;
        if (!n++) strncpy_s(out, outSize, StrData(pr + PAIR_Value), _TRUNCATE);
    }
    return n;
}

// The cache whose file map holds `file` under `name`, or null.
void* OwningCache(void* file, const char* name) {
    const DWORD globals[2] = {VA_GConfig, VA_GConfig2};
    for (DWORD g : globals) {
        void* cfg = *reinterpret_cast<void**>(g);
        if (!cfg || *reinterpret_cast<DWORD*>(cfg) != VT_ConfigCacheIni) continue;
        FakeStr key = Str(name);
        void* found = reinterpret_cast<MapFindFn>(FN_MapFind)(static_cast<BYTE*>(cfg) + CFG_Files, &key);
        if (found == file) return cfg;
    }
    return nullptr;
}

void ApplyLimits(void* file, const char* name) {
    const char* base = BaseName(name);
    void* cfg = nullptr;
    bool looked = false;
    int& dirty = *reinterpret_cast<int*>(static_cast<BYTE*>(file) + FILE_Dirty);
    int wasDirty = dirty;
    for (Limit& l : g_limits) {
        if (!l.value[0] || _stricmp(base, l.file)) continue;
        if (!looked) {
            looked = true;
            cfg = OwningCache(file, name);
            if (!cfg) Log("%s loaded, but no config cache owns it under that name; [Limits] not applied", name);
        }
        if (!cfg) return;
        char before[64];
        int n = CurrentValue(cfg, l.section, l.key, name, before, sizeof(before));
        reinterpret_cast<SetStringFn>(VT(cfg)[VF_SetString / 4])(cfg, l.section, l.key, l.value, name);
        Log("%s [%s] %s=%s (was %s%s)", l.file, l.section, l.key, l.value, n ? before : "<unset>",
            n > 1 ? ", +more values" : "");
    }
    dirty = wasDirty;  // never write the merged INI back to disk
}

using ReadFn = void(__fastcall*)(void* file, void* edx, const char* name, void* fm);
ReadFn g_origRead;
volatile LONG g_depth = 0;

void __fastcall Hook_Read(void* file, void* edx, const char* name, void* fm) {
    g_origRead(file, edx, name, fm);
    if (!name) return;
    if (InterlockedIncrement(&g_depth) == 1) {
        __try {
            ApplyLimits(file, name);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            Log("%s: applying [Limits] faulted (code %08lX)", name, GetExceptionCode());
        }
    }
    InterlockedDecrement(&g_depth);
}

// Entry hook that chains onto an existing jmp (ConvictionINI, other mods) or relocates the prologue.
bool InstallReadHook() {
    BYTE* at = reinterpret_cast<BYTE*>(FN_ConfigFileRead);
    if (at[0] == 0xE9) {
        DWORD prev = FN_ConfigFileRead + 5 + *reinterpret_cast<int*>(at + 1);
        g_origRead = reinterpret_cast<ReadFn>(prev);
        Log("FConfigFile::Read already hooked (-> %08lX); chaining", prev);
    } else {
        // push ebp; lea ebp,[esp-70h]  (5 bytes, position independent)
        if (!CheckBytes(FN_ConfigFileRead, "55 8D 6C 24 90 81 EC 94 00 00 00 53 89 4D 68 E8")) {
            Log("FConfigFile::Read at %08lX has unexpected bytes", FN_ConfigFileRead);
            return false;
        }
        auto t = static_cast<BYTE*>(VirtualAlloc(nullptr, 16, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
        if (!t) return false;
        memcpy(t, at, 5);
        t[5] = 0xE9;
        *reinterpret_cast<DWORD*>(t + 6) = (FN_ConfigFileRead + 5) - reinterpret_cast<DWORD>(t + 10);
        FlushInstructionCache(GetCurrentProcess(), t, 16);
        g_origRead = reinterpret_cast<ReadFn>(t);
    }
    BYTE j[5] = {0xE9};
    *reinterpret_cast<DWORD*>(j + 1) = reinterpret_cast<DWORD>(&Hook_Read) - (FN_ConfigFileRead + 5);
    return WriteCode(FN_ConfigFileRead, j, 5);
}

bool CheckGame() {
    if (GetModuleHandleA(nullptr) != reinterpret_cast<HMODULE>(0x400000)) return false;
    const DWORD* vt = reinterpret_cast<const DWORD*>(VT_ConfigCacheIni);
    __try {
        if (vt[VF_GetSectionPrivate / 4] != 0x0043EFCC || vt[VF_SetString / 4] != 0x0043F0B1) return false;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
    return CheckBytes(FN_MapFind, "53 56 8B D9 8B 73") &&
           CheckBytes(0x0043EBEC, "8D 7E 04 50 8B CF E8 17 F1 FF FF") &&  // Find: map at cache+4, MapFind
           CheckBytes(0x0043EC94, "E8 17 FB FF FF") &&                     // Find calls Read
           CheckBytes(0x0043EA3B, "C2 08 00") &&                           // Read: ret 8
           CheckBytes(0x0044552D, "A3 E0 0F 3A 01");                       // GConfig store
}

// [Renderer] only: RenderWorker picks the values up on its next pass.
void LoadRenderConfig() {
    g_rc.forceMaxLod = GetPrivateProfileIntA("Renderer", "ForceMaxLOD", 1, g_ini) != 0;
    g_rc.cullDistance = (int)GetPrivateProfileIntA("Renderer", "CullDistance", 0, g_ini);
    g_rc.lodSize1 = ReadFloat("Renderer", "LODSize1", -1.0f);
    g_rc.lodSize2 = ReadFloat("Renderer", "LODSize2", -1.0f);
    g_rc.screenCullScale = ReadFloat("Renderer", "ScreenCullScale", 0.0f);
    g_rc.fullResTextures = GetPrivateProfileIntA("Renderer", "FullResTextures", 1, g_ini) != 0;
    auto range = [](float v) { return v < 1.0f ? 1.0f : (v > 4.0f ? 4.0f : v); };
    g_rc.lodDistance = range(ReadFloat("Renderer", "LODDistance", 1.0f));
    g_rc.shadowDistance = range(ReadFloat("Renderer", "ShadowDistance", 1.0f));
    g_rc.nearEffects = GetPrivateProfileIntA("Renderer", "NearEffects", 0, g_ini) != 0;
    UINT interval = GetPrivateProfileIntA("Renderer", "EnforceIntervalMs", 250, g_ini);
    g_rc.intervalMs = interval < 16 ? 16 : interval;
}

void LoadConfig() {
    snprintf(g_ini, sizeof(g_ini), "%s\\ConvictionMaxQuality.ini", g_dir);
    LoadRenderConfig();
    LoadLimits();
}

}  // namespace

// Re-reads this mod's INI and applies every setting that can change while the game runs.
// Called by Conviction.Sync on the game thread whenever the INI changes. Returns 1.
// Only [Renderer] is re-read: RenderWorker applies it on its next pass and gives the game its own
// value back for anything switched off. [Limits] is left alone: those values only matter while the
// game reads its INIs at start-up, and the FConfigFile::Read hook may be using them.
extern "C" __declspec(dllexport) int __cdecl ConvictionReload() {
    LoadRenderConfig();
    InterlockedIncrement(&g_reloads);
    Log("Settings reloaded (Conviction.Sync): ForceMaxLOD=%d CullDistance=%d LODSize1=%.4f LODSize2=%.4f "
        "ScreenCullScale=%.4f FullResTextures=%d LODDistance=%.2f ShadowDistance=%.2f NearEffects=%d interval=%lums",
        g_rc.forceMaxLod, g_rc.cullDistance, g_rc.lodSize1, g_rc.lodSize2, g_rc.screenCullScale,
        g_rc.fullResTextures, g_rc.lodDistance, g_rc.shadowDistance, g_rc.nearEffects, g_rc.intervalMs);
    return 1;
}

BOOL APIENTRY DllMain(HMODULE module, DWORD reason, LPVOID) {
    if (reason != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(module);
    GetModuleFileNameA(module, g_dir, MAX_PATH);
    if (char* slash = strrchr(g_dir, '\\')) *slash = '\0';
    LoadConfig();
    if (GetPrivateProfileIntA("MAIN", "Log", 1, g_ini) != 0) {
        g_log = OpenLog(g_dir, "ConvictionMaxQuality");
    }
    Log("ConvictionMaxQuality loaded");

    // [Limits] must be hooked now: the game reads its INIs at start-up, before the renderer exists.
    if (g_limitsWanted) {
        for (const Limit& l : g_limits)
            if (l.value[0]) Log("[Limits] %s=%s -> %s [%s] %s", l.option, l.value, l.file, l.section, l.key);
        if (!CheckGame()) Log("Unexpected Conviction_game.exe build; [Limits] disabled");
        else Log(InstallReadHook() ? "Hook installed on FConfigFile::Read" : "Hook install failed; [Limits] disabled");
    } else {
        Log("[Limits]: nothing set");
    }

    if (HANDLE h = CreateThread(nullptr, 0, RenderWorker, nullptr, 0, nullptr)) CloseHandle(h);
    return TRUE;
}

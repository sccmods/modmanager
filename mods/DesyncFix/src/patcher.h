// patcher.h - builds the trampolines for the x87 site table (x87_sites.h) and patches the windows.
// Shared by the ASI and the test harness (which runs it on synthetic code).
#pragma once
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <string.h>
#include <stdint.h>
#include "detmath.h"
#include "x87_sites.h"

namespace patcher {

enum { K_RAW = 0, K_TRIG = 1, K_CALL = 2, K_JMP = 3, K_JCC = 4 };

struct Arena {
    uint8_t* base = nullptr;
    uint8_t* cur = nullptr;
    uint8_t* end = nullptr;
    bool Init(size_t size) {
        base = (uint8_t*)VirtualAlloc(nullptr, size, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
        cur = base; end = base ? base + size : nullptr;
        return base != nullptr;
    }
};

static inline void PutRel32(uint8_t*& p, uint8_t op, uint32_t target) {
    *p++ = op;
    int32_t rel = (int32_t)(target - ((uint32_t)(uintptr_t)p + 4));
    memcpy(p, &rel, 4); p += 4;
}

// Writes the trampoline for `s`, whose window starts at `va` (normally s.va; the test harness runs
// tables relocated to its own buffers, so branch targets are given relative to s.va and moved by
// `delta`). Returns the trampoline start or nullptr if out of space.
static uint8_t* BuildTrampoline(Arena& a, const X87Site& s, uint32_t va, int32_t delta) {
    if (a.cur + 96 > a.end) return nullptr;
    uint8_t* t = a.cur;
    uint8_t* p = t;
    for (int i = 0; i < s.nins; i++) {
        const X87Ins& in = s.ins[i];
        switch (in.kind) {
        case K_RAW:  memcpy(p, s.bytes + in.off, in.len); p += in.len; break;
        case K_TRIG: PutRel32(p, 0xE8, (uint32_t)(uintptr_t)detmath::kHandlers[in.arg]); break;
        case K_CALL: PutRel32(p, 0xE8, in.arg + delta); break;
        case K_JMP:  PutRel32(p, 0xE9, in.arg + delta); break;
        case K_JCC:  *p++ = 0x0F; PutRel32(p, (uint8_t)(0x80 + in.cc), in.arg + delta); break;
        }
    }
    PutRel32(p, 0xE9, va + s.len);
    a.cur = (uint8_t*)(((uintptr_t)p + 15) & ~(uintptr_t)15);
    return t;
}

static bool Writable(uint8_t* p, size_t n, DWORD* old) {
    return VirtualProtect(p, n, PAGE_EXECUTE_READWRITE, old) != 0;
}

enum Result { OK, BYTES_DIFFER, CAVE_DIFFERS, NO_MEMORY, PROTECT_FAILED };

// Patches one window. `va` = where the window really is (s.va in game, buffer in tests).
// For cave sites, `cave` is the real cave address; it must hold either five 0xCC bytes or the
// 0xCC fill written by a host window patched before it.
static Result PatchSite(Arena& a, const X87Site& s, uint32_t va, uint32_t cave, int32_t delta) {
    uint8_t* w = (uint8_t*)(uintptr_t)va;
    if (memcmp(w, s.bytes, s.len) != 0) return BYTES_DIFFER;
    if (s.cave) {
        const uint8_t* c = (const uint8_t*)(uintptr_t)cave;
        for (int i = 0; i < 5; i++) if (c[i] != 0xCC) return CAVE_DIFFERS;
        int32_t rel8 = (int32_t)cave - (int32_t)(va + 2);
        if (rel8 < -128 || rel8 > 127) return CAVE_DIFFERS;
    }
    uint8_t* t = BuildTrampoline(a, s, va, delta);
    if (!t) return NO_MEMORY;
    DWORD old;
    if (s.cave) {
        uint8_t* c = (uint8_t*)(uintptr_t)cave;
        if (!Writable(c, 5, &old)) return PROTECT_FAILED;
        uint8_t* p = c;
        PutRel32(p, 0xE9, (uint32_t)(uintptr_t)t);
        VirtualProtect(c, 5, old, &old);
        FlushInstructionCache(GetCurrentProcess(), c, 5);
        if (!Writable(w, 2, &old)) return PROTECT_FAILED;
        w[0] = 0xEB;
        w[1] = (uint8_t)(int8_t)((int32_t)cave - (int32_t)(va + 2));
        VirtualProtect(w, 2, old, &old);
        FlushInstructionCache(GetCurrentProcess(), w, 2);
        return OK;
    }
    if (!Writable(w, s.len, &old)) return PROTECT_FAILED;
    uint8_t* p = w;
    PutRel32(p, 0xE9, (uint32_t)(uintptr_t)t);
    for (int i = 5; i < s.len; i++) w[i] = 0xCC;   // unreachable: no branch lands inside the window
    VirtualProtect(w, s.len, old, &old);
    FlushInstructionCache(GetCurrentProcess(), w, s.len);
    return OK;
}

} // namespace patcher

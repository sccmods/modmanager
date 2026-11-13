// Test harness for ConvictionDesyncFix (32-bit). Build: build.bat test
//  1. x87 handlers vs. the native instructions: values, and that everything else is preserved
//     (GPRs, EFLAGS, XMM0-7, MXCSR, x87 CW, the rest of a full 8-register x87 stack).
//  2. The patcher on synthetic code shaped like the real windows (plain copy, CALL/JMP/Jcc
//     relocation, cave), executed for real.
//  3. The deterministic D3DX functions vs. the real d3dx10_41.dll (reference path).
//  4. The generated site tables vs. the bytes of Conviction_game.exe.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <math.h>
#include <string.h>
#include <stdlib.h>
#include <initializer_list>
#include "../src/detmath.h"
#include "../src/d3dxdet.h"
#include "../src/patcher.h"
#include "../src/crt_sites.h"
#include "ref_trig.h"

static int g_fail = 0;
#define CHECK(c, ...) do { if (!(c)) { g_fail++; printf("FAIL %s:%d: ", __FILE__, __LINE__); printf(__VA_ARGS__); printf("\n"); } } while (0)

static double Rel(double a, double b) {
    if (a == b) return 0;
    double d = fabs(a - b), m = fabs(a) > fabs(b) ? fabs(a) : fabs(b);
    return m < 1e-300 ? d : d / (m > 1.0 ? m : 1.0);
}

// ---------------------------------------------------------------------------------------------
// 1. handlers
// ---------------------------------------------------------------------------------------------
struct State {
    uint32_t eax, ebx, ecx, edx, esi, edi, ebp, flags;
    uint32_t mxcsr; uint16_t cw, pad;
    uint8_t xmm[8][16];
    double st[8];
};

// Calls handler h with 4 values on the x87 stack and known GPRs/EFLAGS/XMM/MXCSR/CW, and captures
// what they are afterwards. Only globals are used inside the asm (ebp is overwritten).
static uint8_t g_xmmIn[8][16];
static void* g_h;
static State g_s;
static double g_vals[4] = { 0.75, 2.5, 11.5, -12.25 };
static uint32_t g_mxIn = 0x9FC0, g_mxSave;   // FTZ + DAZ, like Havok threads
static uint16_t g_cwIn = 0x007F, g_cwSave;   // PC_24 (what D3D9 leaves), all masked
static void Run(void* h, State* out) {
    g_h = h;
    __asm {
        pushad
        stmxcsr g_mxSave
        fnstcw g_cwSave
        fninit
        ldmxcsr g_mxIn
        fldcw g_cwIn
        lea eax, g_xmmIn
        movdqu xmm0, [eax]
        movdqu xmm1, [eax + 16]
        movdqu xmm2, [eax + 32]
        movdqu xmm3, [eax + 48]
        movdqu xmm4, [eax + 64]
        movdqu xmm5, [eax + 80]
        movdqu xmm6, [eax + 96]
        movdqu xmm7, [eax + 112]
        fld qword ptr [g_vals + 24]
        fld qword ptr [g_vals + 16]
        fld qword ptr [g_vals + 8]
        fld qword ptr [g_vals]
        mov eax, 0x11111111
        mov ebx, 0x22222222
        mov ecx, 0x33333333
        mov edx, 0x44444444
        mov esi, 0x55555555
        mov edi, 0x66666666
        mov ebp, 0x77777777
        stc
        std
        call [g_h]
        mov g_s.eax, eax
        mov g_s.ebx, ebx
        mov g_s.ecx, ecx
        mov g_s.edx, edx
        mov g_s.esi, esi
        mov g_s.edi, edi
        mov g_s.ebp, ebp
        pushfd
        pop eax
        mov g_s.flags, eax
        cld
        stmxcsr g_s.mxcsr
        fnstcw g_s.cw
        lea eax, g_s.xmm
        movdqu [eax], xmm0
        movdqu [eax + 16], xmm1
        movdqu [eax + 32], xmm2
        movdqu [eax + 48], xmm3
        movdqu [eax + 64], xmm4
        movdqu [eax + 80], xmm5
        movdqu [eax + 96], xmm6
        movdqu [eax + 112], xmm7
        fninit
        fldcw g_cwSave
        ldmxcsr g_mxSave
        popad
    }
    *out = g_s;
}

// Native reference results (separate, simpler: the instruction itself in 64-bit precision).
static void Native(int op, double x, double y, double* r0, double* r1) {
    double a = 0, b = 0;
    unsigned short cw = 0x037F, old;
    __asm { fnstcw old
            fninit
            fldcw cw
            fld y
            fld x }
    switch (op) {
    case 0: __asm { fsin } break;
    case 1: __asm { fcos } break;
    case 2: __asm { fsincos } break;
    case 3: __asm { fptan } break;
    case 4: __asm { fpatan } break;
    case 5: __asm { fyl2x } break;
    case 6: __asm { f2xm1 } break;
    }
    __asm { fstp a
            fstp b
            fninit
            fldcw old }
    *r0 = a; *r1 = b;
}

// Calls handler with the x87 stack loaded with `n` values and pops everything back out.
static void RunStack(void* h, const double* vin, int n, double* vout, int nout) {
    __asm {
        fninit
        mov esi, vin
        mov ecx, n
    l1: dec ecx
        fld qword ptr [esi + ecx * 8]
        test ecx, ecx
        jnz l1
        call h
        mov edi, vout
        mov ecx, nout
        xor edx, edx
    l2: fstp qword ptr [edi + edx * 8]
        inc edx
        cmp edx, ecx
        jne l2
        fninit
    }
}

static const char* kOpName[] = { "fsin", "fcos", "fsincos", "fptan", "fpatan", "fyl2x", "f2xm1" };

static void TestHandlers() {
    srand(1234);
    for (int i = 0; i < 8; i++) for (int j = 0; j < 16; j++) g_xmmIn[i][j] = (uint8_t)(i * 31 + j * 7 + 1);
    // values
    double worst[7] = {};
    for (int op = 0; op < 7; op++) {
        for (int k = 0; k < 20000; k++) {
            double x, y = 0.5 + (rand() % 1000) / 37.0;
            switch (op) {
            case 3: x = ((rand() / (double)RAND_MAX) - 0.5) * 3.0; break;          // tan away from pi/2
            case 5: x = (rand() / (double)RAND_MAX) * 1000.0 + 1e-6; break;          // log2 domain
            case 6: x = ((rand() / (double)RAND_MAX) - 0.5) * 2.0; break;            // f2xm1 domain [-1,1]
            case 4: x = ((rand() / (double)RAND_MAX) - 0.5) * 20.0; y = ((rand() / (double)RAND_MAX) - 0.5) * 20.0; break;
            default: x = ((rand() / (double)RAND_MAX) - 0.5) * 40.0; break;           // +-20 rad, incl. near k*pi
            }
            if (k < 8 && op <= 2) x = 3.14159265358979 * (k - 4);                              // exact-ish multiples of pi
            if (op == 5 && x <= 0) x = 1.0;
            double n0, n1, h0, h1;
            Native(op, x, y, &n0, &n1);
            double in[2] = { x, y }, outv[3] = {};
            int nout = (op == 4 || op == 5) ? 1 : (op == 2 || op == 3) ? 3 : 2;
            RunStack(detmath::kHandlers[op], in, 2, outv, nout);
            h0 = outv[0]; h1 = outv[1];
            double e = Rel(n0, h0);
            if (op == 2 || op == 3) { double e1 = Rel(n1, h1); if (e1 > e) e = e1; }
            if (e > worst[op]) worst[op] = e;
            if (op == 0 || op == 1 || op == 2) CHECK(e < 1e-13 || fabs(n0) < 1e-12, "%s(%.17g) native %.17g handler %.17g", kOpName[op], x, n0, h0);
        }
        printf("  %-8s max relative difference vs native over 20000 inputs: %.3g\n", kOpName[op], worst[op]);
        CHECK(worst[op] < 1e-9, "%s worst %.3g", kOpName[op], worst[op]);
    }
    // stack effect with a full stack: 8 registers for in-place ops, 7 for push ops
    for (int op = 0; op < 7; op++) {
        bool push = (op == 2 || op == 3), pop = (op == 4 || op == 5);
        int n = push ? 7 : 8;
        double in[8] = { 0.75, 2.5, 11.5, -12.25, 13.125, 1e10, -3.0, 0.0078125 };
        double outv[8] = {};
        int nout = push ? n + 1 : pop ? n - 1 : n;
        RunStack(detmath::kHandlers[op], in, n, outv, nout);
        double r0, r1;
        Native(op, in[0], in[1], &r0, &r1);
        int base = push ? 2 : 1;                    // first untouched register in the output
        int src = pop ? 2 : 1;                      // ... and where it came from in the input
        CHECK(Rel(outv[0], r0) < 1e-9, "%s full stack: ST0 %.17g expected %.17g", kOpName[op], outv[0], r0);
        if (push) CHECK(Rel(outv[1], r1) < 1e-9, "%s full stack: ST1 %.17g expected %.17g", kOpName[op], outv[1], r1);
        for (int i = base, j = src; i < nout; i++, j++)
            CHECK(outv[i] == in[j], "%s full stack: ST%d = %.17g expected %.17g", kOpName[op], i, outv[i], in[j]);
    }
    // register / flag / SSE / control word preservation
    for (int op = 0; op < 7; op++) {
        State s;
        Run(detmath::kHandlers[op], &s);
        CHECK(s.ebx == 0x22222222 && s.ecx == 0x33333333 && s.edx == 0x44444444 &&
              s.esi == 0x55555555 && s.edi == 0x66666666 && s.ebp == 0x77777777,
              "%s GPRs clobbered ebx %08X ecx %08X edx %08X esi %08X edi %08X ebp %08X", kOpName[op],
              s.ebx, s.ecx, s.edx, s.esi, s.edi, s.ebp);
        CHECK(s.eax == 0x11111111, "%s eax clobbered %08X", kOpName[op], s.eax);
        CHECK((s.flags & 1) == 1, "%s CF lost", kOpName[op]);
        CHECK((s.flags & 0x400) == 0x400, "%s DF lost", kOpName[op]);
        CHECK(s.mxcsr == 0x9FC0, "%s MXCSR %08X", kOpName[op], s.mxcsr);
        CHECK(s.cw == 0x007F, "%s CW %04X", kOpName[op], s.cw);
        CHECK(memcmp(s.xmm, g_xmmIn, sizeof g_xmmIn) == 0, "%s XMM clobbered", kOpName[op]);
    }
}

// ---------------------------------------------------------------------------------------------
// 2. patcher on synthetic code
// ---------------------------------------------------------------------------------------------
static double g_x, g_y, g_r;
static int g_helperCalls;
static void __cdecl Helper() { g_helperCalls++; }

struct Code {
    uint8_t* p; uint8_t* start;
    explicit Code(uint8_t* b) : p(b), start(b) {}
    void B(std::initializer_list<int> bs) { for (int b : bs) *p++ = (uint8_t)b; }
    void D(uint32_t v) { memcpy(p, &v, 4); p += 4; }
    uint32_t At() const { return (uint32_t)(uintptr_t)p; }
};

static void Exec(uint8_t* fn) { ((void(*)())fn)(); }
static double ExecEax(uint8_t* f, int eaxv) {
    g_r = 0;
    __asm { mov eax, eaxv
            call f }
    return g_r;
}

static void TestPatcher() {
    uint8_t* mem = (uint8_t*)VirtualAlloc(nullptr, 0x4000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    memset(mem, 0xCC, 0x4000);
    patcher::Arena arena; arena.Init(0x4000);
    uint32_t px = (uint32_t)(uintptr_t)&g_x, py = (uint32_t)(uintptr_t)&g_y, pr = (uint32_t)(uintptr_t)&g_r;

    // A: fld [x]; | fsin; fstp qword [r] | ret          window = fsin + fstp (2 + 6)
    {
        Code c(mem);
        c.B({ 0xDD, 0x05 }); c.D(px);
        uint32_t w = c.At();
        c.B({ 0xD9, 0xFE }); c.B({ 0xDD, 0x1D }); c.D(pr);
        c.B({ 0xC3 });
        X87Site s = {};
        s.va = w; s.len = 8; s.nins = 2;
        s.ins[0] = { 0, 2, patcher::K_TRIG, 0, detmath::OP_FSIN };
        s.ins[1] = { 2, 6, patcher::K_RAW, 0, 0 };
        memcpy(s.bytes, (void*)(uintptr_t)w, 8);
        CHECK(patcher::PatchSite(arena, s, w, 0, 0) == patcher::OK, "A patch");
        for (double x : { 0.5, 3.14159265358979, -100.25 }) {
            g_x = x; g_r = 0; Exec(c.start);
            CHECK(Rel(g_r, sin(x)) < 1e-15, "A sin(%g) = %.17g", x, g_r);
        }
    }
    // B: like 0x4511EA: fld [y]; fld [x]; | fpatan; fmulp st(1)?; call Helper | fstp [r]; ret
    //    (use fld1 before so fmulp multiplies by 1)
    {
        Code c(mem + 0x200);
        c.B({ 0xD9, 0xE8 });                       // fld1
        c.B({ 0xDD, 0x05 }); c.D(py);
        c.B({ 0xDD, 0x05 }); c.D(px);
        uint32_t w = c.At();
        c.B({ 0xD9, 0xF3 });                       // fpatan
        c.B({ 0xDE, 0xC9 });                       // fmulp st(1), st
        uint32_t callAt = c.At();
        c.B({ 0xE8 }); c.D((uint32_t)(uintptr_t)Helper - (callAt + 5));
        c.B({ 0xDD, 0x1D }); c.D(pr);
        c.B({ 0xC3 });
        X87Site s = {};
        s.va = w; s.len = 9; s.nins = 3;
        s.ins[0] = { 0, 2, patcher::K_TRIG, 0, detmath::OP_FPATAN };
        s.ins[1] = { 2, 2, patcher::K_RAW, 0, 0 };
        s.ins[2] = { 4, 5, patcher::K_CALL, 0, (uint32_t)(uintptr_t)Helper };
        memcpy(s.bytes, (void*)(uintptr_t)w, 9);
        CHECK(patcher::PatchSite(arena, s, w, 0, 0) == patcher::OK, "B patch");
        g_x = -0.75; g_y = 2.0; g_helperCalls = 0; Exec(c.start);
        CHECK(Rel(g_r, atan2(2.0, -0.75)) < 1e-15 && g_helperCalls == 1, "B atan2 %.17g calls %d", g_r, g_helperCalls);
    }
    // C: window with a short jcc taken / not taken: fld [x] | fcos; test eax,eax; jz L | fld1; faddp; L: fstp [r]; ret
    {
        Code c(mem + 0x400);
        c.B({ 0xDD, 0x05 }); c.D(px);
        uint32_t w = c.At();
        c.B({ 0xD9, 0xFF });                       // fcos
        c.B({ 0x85, 0xC0 });                       // test eax, eax
        uint32_t jzAt = c.At();
        c.B({ 0x74, 0x04 });                       // jz +4 (over fld1; faddp)
        c.B({ 0xD9, 0xE8 }); c.B({ 0xDE, 0xC1 });  // fld1; faddp
        uint32_t L = c.At();
        c.B({ 0xDD, 0x1D }); c.D(pr);
        c.B({ 0xC3 });
        CHECK(L == jzAt + 6, "C layout");
        X87Site s = {};
        s.va = w; s.len = 6; s.nins = 3;
        s.ins[0] = { 0, 2, patcher::K_TRIG, 0, detmath::OP_FCOS };
        s.ins[1] = { 2, 2, patcher::K_RAW, 0, 0 };
        s.ins[2] = { 4, 2, patcher::K_JCC, 4 /*e*/, L };
        memcpy(s.bytes, (void*)(uintptr_t)w, 6);
        CHECK(patcher::PatchSite(arena, s, w, 0, 0) == patcher::OK, "C patch");
        g_x = 1.25;
        CHECK(Rel(ExecEax(c.start, 0), cos(1.25)) < 1e-15, "C taken %.17g", g_r);
        CHECK(Rel(ExecEax(c.start, 1), cos(1.25) + 1.0) < 1e-15, "C not taken %.17g", g_r);
    }
    // D: cave: host window with a jmp, and a site reached by that jmp that patches through the
    //    host's dead bytes. host: | f2xm1; fld [y]; fld [y]; jmp T | ... T: fptan; fstp st0; ... ret
    {
        Code c(mem + 0x600);
        c.B({ 0xDD, 0x05 }); c.D(px);              // fld [x]
        uint32_t host = c.At();
        c.B({ 0xD9, 0xF0 });                       // f2xm1
        c.B({ 0xDD, 0x05 }); c.D(py);              // fld [y]  (6 bytes)
        c.B({ 0xDD, 0xD8 });                       // fstp st(0)
        uint32_t jmpAt = c.At();
        c.B({ 0xEB, 0x10 });                       // jmp short T
        uint32_t T = jmpAt + 2 + 0x10;
        c.p = (uint8_t*)(uintptr_t)T;
        c.B({ 0xD9, 0xF2 });                       // fptan (site)
        c.B({ 0xDD, 0xD8 });                       // fstp st(0)  -> ST0 = tan(f2xm1 result)
        c.B({ 0xDD, 0x1D }); c.D(pr);
        c.B({ 0xC3 });
        X87Site h = {};
        h.va = host; h.len = 12; h.nins = 4;
        h.ins[0] = { 0, 2, patcher::K_TRIG, 0, detmath::OP_F2XM1 };
        h.ins[1] = { 2, 6, patcher::K_RAW, 0, 0 };
        h.ins[2] = { 8, 2, patcher::K_RAW, 0, 0 };
        h.ins[3] = { 10, 2, patcher::K_JMP, 0, T };
        memcpy(h.bytes, (void*)(uintptr_t)host, 12);
        X87Site s = {};
        s.va = T; s.len = 2; s.nins = 1; s.cave = host + 5;
        s.ins[0] = { 0, 2, patcher::K_TRIG, 0, detmath::OP_FPTAN };
        memcpy(s.bytes, (void*)(uintptr_t)T, 2);
        CHECK(patcher::PatchSite(arena, h, host, 0, 0) == patcher::OK, "D host patch");
        CHECK(patcher::PatchSite(arena, s, T, host + 5, 0) == patcher::OK, "D cave patch");
        g_x = 0.3; g_y = 9.0; g_r = 0; Exec(c.start);
        double expect = tan(exp(0.3 * 0.69314718055994530942) - 1.0);
        CHECK(Rel(g_r, expect) < 1e-14, "D tan(2^x-1) %.17g expected %.17g", g_r, expect);
    }
    printf("  patcher: synthetic windows (copy, call, jcc, jmp + cave) executed\n");
}

// ---------------------------------------------------------------------------------------------
// 3. D3DX vs real d3dx10_41 (reference path)
// ---------------------------------------------------------------------------------------------
static float Rf() { return ((rand() / (float)RAND_MAX) - 0.5f) * 4.0f; }
static double Diff(const float* a, const float* b, int n) {
    double w = 0;
    for (int i = 0; i < n; i++) { double d = fabs((double)a[i] - b[i]) / (fabs((double)b[i]) > 1 ? fabs((double)b[i]) : 1); if (d > w) w = d; }
    return w;
}

static void TestD3DX() {
    HMODULE d = LoadLibraryA("d3dx10_41.dll");
    if (!d) { printf("  d3dx10_41.dll not found - skipped\n"); return; }
    auto cpu = (BOOL(WINAPI*)(BOOL))GetProcAddress(d, "D3DXCpuOptimizations");
    cpu(FALSE);
    srand(99);
    using namespace d3dxdet;
    struct R { const char* name; double worst; } rs[kFnCount] = {};
    for (int i = 0; i < kFnCount; i++) rs[i].name = kFns[i].name;
    for (int it = 0; it < 5000; it++) {
        M a, b, o1, o2; V3 v, w, u, r1, r2; Q q, p, q1, q2;
        for (int i = 0; i < 16; i++) { (&a.m[0][0])[i] = Rf(); (&b.m[0][0])[i] = Rf(); }
        v = { Rf(), Rf(), Rf() }; w = { Rf(), Rf(), Rf() }; u = { Rf(), Rf(), Rf() };
        q = { Rf(), Rf(), Rf(), Rf() }; p = { Rf(), Rf(), Rf(), Rf() };
        float qn = sqrtf(q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w), pn = sqrtf(p.x * p.x + p.y * p.y + p.z * p.z + p.w * p.w);
        Q qu = { q.x / qn, q.y / qn, q.z / qn, q.w / qn }, pu = { p.x / pn, p.y / pn, p.z / pn, p.w / pn };
        float f1 = Rf(), f2 = Rf(), f3 = Rf(), t = rand() / (float)RAND_MAX;
        for (int i = 0; i < kFnCount; i++) {
            void* real = (void*)GetProcAddress(d, kFns[i].name);
            void* mine = kFns[i].fn;
            if (!real) { printf("  %s missing in d3dx10_41\n", kFns[i].name); continue; }
            double e = 0;
            const char* n = kFns[i].name + 4;
            typedef void* (WINAPI* P2)(void*, const void*);
            typedef void* (WINAPI* P3)(void*, const void*, const void*);
            typedef void* (WINAPI* P4)(void*, const void*, const void*, const void*);
            if (!strcmp(n, "Vec3Normalize")) { ((P2)real)(&r1, &v); ((P2)mine)(&r2, &v); e = Diff(&r2.x, &r1.x, 3); }
            else if (!strcmp(n, "Vec3TransformCoord") || !strcmp(n, "Vec3TransformNormal")) { ((P3)real)(&r1, &v, &a); ((P3)mine)(&r2, &v, &a); e = Diff(&r2.x, &r1.x, 3); if (!strcmp(n, "Vec3TransformCoord")) e /= 1e2; }
            else if (!strcmp(n, "MatrixMultiply") || !strcmp(n, "MatrixMultiplyTranspose")) { ((P3)real)(&o1, &a, &b); ((P3)mine)(&o2, &a, &b); e = Diff(&o2.m[0][0], &o1.m[0][0], 16); }
            else if (!strcmp(n, "MatrixTranspose")) { ((P2)real)(&o1, &a); ((P2)mine)(&o2, &a); e = Diff(&o2.m[0][0], &o1.m[0][0], 16); }
            else if (!strcmp(n, "MatrixInverse")) {
                float d1 = 0, d2 = 0;
                typedef void* (WINAPI* PI)(void*, float*, const void*);
                void* x1 = ((PI)real)(&o1, &d1, &a); void* x2 = ((PI)mine)(&o2, &d2, &a);
                CHECK((x1 == nullptr) == (x2 == nullptr), "MatrixInverse null mismatch");
                if (x1 && fabs(d1) > 0.05) e = Diff(&o2.m[0][0], &o1.m[0][0], 16) * fabs(d1) / 10;
                double de = fabs(d1 - d2) / (fabs(d1) > 1 ? fabs(d1) : 1); if (de > e) e = de;
            }
            else if (!strcmp(n, "MatrixScaling")) { typedef void* (WINAPI* PS)(void*, float, float, float); ((PS)real)(&o1, f1, f2, f3); ((PS)mine)(&o2, f1, f2, f3); e = Diff(&o2.m[0][0], &o1.m[0][0], 16); }
            else if (!strcmp(n, "MatrixRotationQuaternion")) { ((P2)real)(&o1, &qu); ((P2)mine)(&o2, &qu); e = Diff(&o2.m[0][0], &o1.m[0][0], 16); }
            else if (!strcmp(n, "QuaternionRotationMatrix")) {
                M rm; MatrixRotationQuaternion(&rm, &qu);
                ((P2)real)(&q1, &rm); ((P2)mine)(&q2, &rm);
                // q and -q are the same rotation
                double e1 = Diff(&q2.x, &q1.x, 4); Q nq = { -q2.x, -q2.y, -q2.z, -q2.w }; double e2 = Diff(&nq.x, &q1.x, 4);
                e = e1 < e2 ? e1 : e2;
            }
            else if (!strcmp(n, "QuaternionMultiply")) { ((P3)real)(&q1, &q, &p); ((P3)mine)(&q2, &q, &p); e = Diff(&q2.x, &q1.x, 4); }
            else if (!strcmp(n, "QuaternionInverse")) { ((P2)real)(&q1, &q); ((P2)mine)(&q2, &q); e = Diff(&q2.x, &q1.x, 4); }
            else if (!strcmp(n, "QuaternionRotationAxis")) { typedef void* (WINAPI* PA)(void*, const void*, float); ((PA)real)(&q1, &v, f1); ((PA)mine)(&q2, &v, f1); e = Diff(&q2.x, &q1.x, 4); }
            else if (!strcmp(n, "QuaternionRotationYawPitchRoll")) { typedef void* (WINAPI* PY)(void*, float, float, float); ((PY)real)(&q1, f1, f2, f3); ((PY)mine)(&q2, f1, f2, f3); e = Diff(&q2.x, &q1.x, 4); }
            else if (!strcmp(n, "QuaternionSlerp")) { typedef void* (WINAPI* PL)(void*, const void*, const void*, float); ((PL)real)(&q1, &qu, &pu, t); ((PL)mine)(&q2, &qu, &pu, t); e = Diff(&q2.x, &q1.x, 4); }
            else if (!strcmp(n, "MatrixLookAtRH")) { ((P4)real)(&o1, &v, &w, &u); ((P4)mine)(&o2, &v, &w, &u); e = Diff(&o2.m[0][0], &o1.m[0][0], 16); }
            else if (!strcmp(n, "MatrixPerspectiveRH") || !strcmp(n, "MatrixOrthoRH")) {
                typedef void* (WINAPI* PP)(void*, float, float, float, float);
                float zn = 0.1f + fabsf(f1), zf = zn + 10 + fabsf(f2) * 100;
                ((PP)real)(&o1, 1 + fabsf(f3), 1 + fabsf(f1), zn, zf); ((PP)mine)(&o2, 1 + fabsf(f3), 1 + fabsf(f1), zn, zf); e = Diff(&o2.m[0][0], &o1.m[0][0], 16);
            }
            else if (!strcmp(n, "MatrixPerspectiveOffCenterRH")) {
                typedef void* (WINAPI* PO)(void*, float, float, float, float, float, float);
                float zn = 0.1f + fabsf(f1), zf = zn + 10 + fabsf(f2) * 100;
                ((PO)real)(&o1, -1 - fabsf(f3), 1 + fabsf(f1), -1 - fabsf(f2), 1, zn, zf); ((PO)mine)(&o2, -1 - fabsf(f3), 1 + fabsf(f1), -1 - fabsf(f2), 1, zn, zf); e = Diff(&o2.m[0][0], &o1.m[0][0], 16);
            }
            if (e > rs[i].worst) rs[i].worst = e;
        }
    }
    // aliasing (out == in) must work like D3DX
    {
        M a, o; for (int i = 0; i < 16; i++) (&a.m[0][0])[i] = Rf();
        M a2 = a; ((void* (WINAPI*)(void*, const void*, const void*))GetProcAddress(d, "D3DXMatrixMultiply"))(&o, &a, &a);
        MatrixMultiply(&a2, &a2, &a2);
        CHECK(Diff(&a2.m[0][0], &o.m[0][0], 16) < 1e-5, "MatrixMultiply aliasing");
        V3 z = { 0, 0, 0 }, zr, zm;
        ((void* (WINAPI*)(void*, const void*))GetProcAddress(d, "D3DXVec3Normalize"))(&zr, &z);
        Vec3Normalize(&zm, &z);
        CHECK(memcmp(&zr, &zm, sizeof zr) == 0, "Vec3Normalize(0) real %g %g %g", zr.x, zr.y, zr.z);
        M sing = {}; float dd = 1;
        void* r = ((void* (WINAPI*)(void*, float*, const void*))GetProcAddress(d, "D3DXMatrixInverse"))(&o, &dd, &sing);
        CHECK(r == nullptr && MatrixInverse(&o, &dd, &sing) == nullptr, "MatrixInverse singular");
    }
    for (int i = 0; i < kFnCount; i++) {
        printf("  %-36s max difference vs d3dx10_41: %.3g\n", rs[i].name, rs[i].worst);
        CHECK(rs[i].worst < 2e-5, "%s differs %.3g", rs[i].name, rs[i].worst);
    }
}

// ---------------------------------------------------------------------------------------------
// 3b. large-argument sin/cos/tan (detmath::Reduce) and the game-CRT thunks
// ---------------------------------------------------------------------------------------------
static double CallThunk(void* g, double x) {
    // like the game's SSE2 body at its "jmp <x87>": [esp] = ret, [esp+4] = x, xmm0 = x; result in ST0
    double r;
    __asm {
        movsd xmm0, x
        sub esp, 8
        movsd qword ptr [esp], xmm0
        call g
        add esp, 8
        fstp r
    }
    return r;
}
static double CrtUnder(double (__cdecl* fn)(double), double x, unsigned int mx, unsigned short cw) {
    unsigned int om; unsigned short oc; double r;
    __asm { stmxcsr om
            fnstcw oc
            ldmxcsr mx
            fldcw cw }
    r = fn(x);
    __asm { ldmxcsr om
            fldcw oc }
    return r;
}
static void TestLargeTrig() {
    double worstUlp = 0, worstAbs = 0; int checked = 0, tanChecked = 0;
    for (int i = 0; i < kTrigRefCount; i++) {
        const TrigRef& t = kTrigRef[i];
        double s, c, tn;
        s = detmath::Det1(detmath::DSin, t.x); c = detmath::Det1(detmath::DCos, t.x); tn = detmath::Det1(detmath::DTan, t.x);
        double ax = fabs(t.x);
        if (ax < 1647099.0) {
            // exact Cody-Waite: within a few ulp of the correctly reduced value
            double es = fabs(s - t.s) / (ldexp(1.0, ilogb(t.s) - 52) + 1e-300);
            double ec = fabs(c - t.c) / (ldexp(1.0, ilogb(t.c) - 52) + 1e-300);
            double m = es > ec ? es : ec;
            if (m > worstUlp) worstUlp = m;
            CHECK(es <= 2 && ec <= 2, "x=%a sin %.17g ref %.17g / cos %.17g ref %.17g (%.1f/%.1f ulp)", t.x, s, t.s, c, t.c, es, ec);
            if (fabs(t.t) < 1e8) {
                double et = fabs(tn - t.t) / (ldexp(1.0, ilogb(t.t) - 52) + 1e-300);
                CHECK(et <= 4, "x=%a tan %.17g ref %.17g (%.1f ulp)", t.x, tn, t.t, et);
                tanChecked++;
            }
        } else if (ax < 1e9) {
            // fmod by double(2pi): absolute error ~ x * 4e-17
            double e = fabs(s - t.s) > fabs(c - t.c) ? fabs(s - t.s) : fabs(c - t.c);
            if (e / ax > worstAbs) worstAbs = e / ax;
            CHECK(e <= ax * 1e-16 + 1e-15, "x=%a sin %.17g ref %.17g cos %.17g ref %.17g", t.x, s, t.s, c, t.c);
        } else {
            CHECK(fabs(s) <= 1 && fabs(c) <= 1 && fabs(s * s + c * c - 1) < 1e-15, "x=%a sin %g cos %g", t.x, s, c);
        }
        checked++;
        // the thunks the game's CRT exits jump to: same bits, any incoming FPU state
        uint64_t a, b;
        double g = CallThunk(detmath::GameCrtHandler(detmath::OP_FSIN), t.x);
        memcpy(&a, &g, 8); memcpy(&b, &s, 8);
        CHECK(a == b, "G_sin(%a) %.17g vs %.17g", t.x, g, s);
        g = CallThunk(detmath::GameCrtHandler(detmath::OP_FCOS), t.x); memcpy(&a, &g, 8); memcpy(&b, &c, 8);
        CHECK(a == b, "G_cos(%a)", t.x);
        g = CallThunk(detmath::GameCrtHandler(detmath::OP_FPTAN), t.x); memcpy(&a, &g, 8); memcpy(&b, &tn, 8);
        CHECK(a == b, "G_tan(%a)", t.x);
        double odd = CrtUnder(detmath::CrtSin, t.x, 0x7FC0 /* round toward zero, DAZ */, 0x0C7F /* PC_24, chop */);
        memcpy(&a, &odd, 8); memcpy(&b, &s, 8);
        CHECK(a == b, "CrtSin(%a) depends on the incoming MXCSR/CW", t.x);
    }
    // sanity on the special values
    CHECK(isnan(detmath::Det1(detmath::DSin, INFINITY)) && isnan(detmath::Det1(detmath::DCos, -INFINITY)) &&
          isnan(detmath::Det1(detmath::DTan, NAN)), "inf/NaN");
    printf("  large-argument sin/cos/tan: %d values (%d tan), worst %.1f ulp below 2^20*pi/2, %.2g*|x| above\n",
           checked, tanChecked, worstUlp, worstAbs);
}

// ---------------------------------------------------------------------------------------------
// 4. tables vs the exe file
// ---------------------------------------------------------------------------------------------
static void TestTables(const char* exePath) {
    HMODULE m = LoadLibraryExA(exePath, nullptr, LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    if (!m) { printf("  %s not loadable - skipped\n", exePath); return; }
    uint8_t* img = (uint8_t*)((uintptr_t)m & ~(uintptr_t)3);
    auto at = [&](uint32_t va) { return img + (va - 0x400000); };
    int ok = 0, trig = 0;
    for (int i = 0; i < kX87SiteCount; i++) {
        const X87Site& s = kX87Sites[i];
        bool same = memcmp(at(s.va), s.bytes, s.len) == 0;
        CHECK(same, "site %08X bytes differ from exe", s.va);
        int tot = 0;
        for (int k = 0; k < s.nins; k++) {
            CHECK(s.ins[k].off == tot, "site %08X instruction offsets", s.va);
            tot += s.ins[k].len;
            if (s.ins[k].kind == patcher::K_TRIG) {
                trig++;
                const uint8_t* b = s.bytes + s.ins[k].off;
                static const uint8_t opc[7] = { 0xFE, 0xFF, 0xFB, 0xF2, 0xF3, 0xF1, 0xF0 };
                CHECK(b[0] == 0xD9 && b[1] == opc[s.ins[k].arg], "site %08X trig opcode", s.va);
            }
        }
        CHECK(tot == s.len && (s.cave ? s.len == 2 : s.len >= 5), "site %08X length", s.va);
        if (s.cave) {
            bool hosted = false;
            for (int j = 0; j < kX87SiteCount; j++) {
                const X87Site& h = kX87Sites[j];
                if (!h.cave && s.cave >= h.va + 5 && s.cave + 5 <= h.va + h.len) hosted = true;
            }
            const uint8_t* c = at(s.cave);
            bool pad = c[0] == 0xCC && c[1] == 0xCC && c[2] == 0xCC && c[3] == 0xCC && c[4] == 0xCC;
            CHECK(hosted || pad, "site %08X cave %08X neither hosted nor int3 padding", s.va, s.cave);
        }
        if (same) ok++;
    }
    int crtok = 0;
    for (int i = 0; i < kCrtSiteCount; i++)
        if (memcmp(at(kCrtSites[i].jne), kCrtSites[i].bytes, kCrtSites[i].len) == 0) crtok++;
        else CHECK(false, "crt %08X bytes differ", kCrtSites[i].jne);
    int backok = 0;
    for (int i = 0; i < kCrtBackJumpCount; i++) {
        const CrtBackJump& b = kCrtBackJumps[i];
        const uint8_t* p = at(b.va);
        bool good = p[0] == 0xE9 && b.va + 5 + *(const int32_t*)(p + 1) == b.target &&
                    detmath::GameCrtHandler(b.op) != nullptr;
        CHECK(good, "crt large-argument exit %08X differs", b.va);
        if (good) backok++;
    }
    printf("  tables: %d/%d x87 windows (%d trig instructions), %d/%d CRT dispatchers, %d/%d sin/cos/tan "
           "large-argument exits match the exe\n", ok, kX87SiteCount, trig, crtok, kCrtSiteCount, backok,
           kCrtBackJumpCount);
    FreeLibrary(m);
}

int main(int argc, char** argv) {
    setvbuf(stdout, nullptr, _IONBF, 0);
    printf("[1] x87 handlers\n");   TestHandlers();
    printf("[2] patcher\n");        TestPatcher();
    printf("[3] D3DX\n");           TestD3DX();
    printf("[3b] large arguments\n"); TestLargeTrig();
    printf("[4] tables\n");
    TestTables(argc > 1 ? argv[1] : "C:\\Games\\Splinter Cell Conviction\\src\\system\\Conviction_game.exe");
    printf(g_fail ? "\n%d FAILURES\n" : "\nALL PASSED\n", g_fail);
    return g_fail ? 1 : 0;
}

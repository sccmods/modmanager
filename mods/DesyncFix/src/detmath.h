// detmath.h - deterministic replacements for the x87 transcendental instructions.
//
// Every handler below behaves like the x87 instruction it replaces (same effect on the x87 register
// stack) but computes the value with SSE2 double arithmetic, so all CPUs get the same bits:
//   - the caller's whole FPU/SSE state is saved with FXSAVE and restored with FXRSTOR, so all
//     general registers, EFLAGS, XMM0-7, MXCSR, the x87 control word and the other x87 registers
//     are left as they were;
//   - the math runs with an empty x87 stack (FNINIT, CW 0x37F) and MXCSR 0x1F80, so the static CRT
//     takes its SSE2 code path whatever state the game left behind;
//   - only basic IEEE operations and the CRT's SSE2 sin/cos/tan/atan2/log/exp are used.
// Calling convention: the trampoline does CALL H_xxx where the native code had the 2-byte opcode.
#pragma once
#include <math.h>
#include <stdint.h>

namespace detmath {

enum Op { OP_FSIN, OP_FCOS, OP_FSINCOS, OP_FPTAN, OP_FPATAN, OP_FYL2X, OP_F2XM1, OP_COUNT };

// 80-bit <-> double through the (empty, CW 0x37F) x87 unit: round-to-nearest, deterministic.
static __forceinline double Load80(const uint8_t* p) {
    double d;
    __asm {
        mov eax, p
        fld tbyte ptr [eax]
        fstp d
    }
    return d;
}
static __forceinline void Store80(uint8_t* p, double d) {
    __asm {
        fld d
        mov eax, p
        fstp tbyte ptr [eax]
    }
}

static const double kLn2 = 0.69314718055994530941723212145818;
static const double kInvLn2 = 1.4426950408889634073599246810019;

// Argument reduction for sin/cos/tan. The CRT's SSE2 sin/cos (|x| > ~86016) and tan (|x| > 12288)
// hand large arguments to their x87 code (FSIN/FCOS/FPTAN, CPU-specific), in the game's CRT and in
// ours. So for |x| >= kReduceFrom we reduce here with basic IEEE operations only and the CRT only ever
// sees |r| <= pi/4 + tiny. Returns r and the quadrant q (x = r + q*pi/2).
//   |x| < 2^20*pi/2: Cody-Waite with fdlibm's 33-bit pieces of pi/2 (k*P1 and k*P2 are exact)
//   larger:          fmod(x, 2pi) first (fmod is exact), then the same
//   inf/NaN:         r = NaN
static const double kReduceFrom = 8192.0;
static double Reduce(double x, int* q) {
    const double kInvPio2 = 6.36619772367581382433e-01;
    const double kP1 = 1.57079632673412561417e+00;    // 0x3FF921FB54400000
    const double kP2 = 6.07710050630396597660e-11;    // 0x3DD0B4611A600000
    const double kP3 = 2.02226624871116645580e-21;    // 0x3BA3198A2E000000
    const double kP3t = 8.47842766036889956997e-32;
    const double kTwoPi = 6.28318530717958623200e+00;
    if (!(x - x == 0.0)) { *q = 0; return x - x; }     // inf or NaN -> NaN
    if (fabs(x) >= 1647099.3291652855) x = fmod(x, kTwoPi);
    double k = x * kInvPio2;
    k = (k + 6755399441055744.0) - 6755399441055744.0;  // round to nearest integer (|k| < 2^51)
    double r = ((x - k * kP1) - k * kP2) - k * kP3;
    r -= k * kP3t;
    *q = (int)k & 3;                                   // two's complement: -1 & 3 == 3
    return r;
}

// The values, kept separate so the self-test can hash them without the x87 plumbing.
static __declspec(noinline) double DSin(double x) {
    if (fabs(x) < kReduceFrom) return sin(x);
    int q; double r = Reduce(x, &q);
    switch (q) { case 0: return sin(r); case 1: return cos(r); case 2: return -sin(r); default: return -cos(r); }
}
static __declspec(noinline) double DCos(double x) {
    if (fabs(x) < kReduceFrom) return cos(x);
    int q; double r = Reduce(x, &q);
    switch (q) { case 0: return cos(r); case 1: return -sin(r); case 2: return -cos(r); default: return sin(r); }
}
static __declspec(noinline) double DTan(double x) {
    if (fabs(x) < kReduceFrom) return tan(x);
    int q; double r = Reduce(x, &q);
    double t = tan(r);
    return (q & 1) ? -1.0 / t : t;
}
static __declspec(noinline) double DAtan2(double y, double x) { return atan2(y, x); }
static __declspec(noinline) double DYl2x(double y, double x) { return y * (log(x) * kInvLn2); }
static __declspec(noinline) double D2xm1(double x) { return exp(x * kLn2) - 1.0; }

// area = FXSAVE image (ST0 at +32, ST1 at +48, 16-byte slots), +512 = extra double out (fsincos)
static void __cdecl DoTrig(int op, uint8_t* area) {
    uint8_t* st0 = area + 32;
    uint8_t* st1 = area + 48;
    double x = Load80(st0);
    switch (op) {
    case OP_FSIN:    Store80(st0, DSin(x)); break;
    case OP_FCOS:    Store80(st0, DCos(x)); break;
    case OP_FSINCOS: Store80(st0, DSin(x)); *(double*)(area + 512) = DCos(x); break;
    case OP_FPTAN:   Store80(st0, DTan(x)); break;
    case OP_FPATAN:  Store80(st1, DAtan2(Load80(st1), x)); break;
    case OP_FYL2X:   Store80(st1, DYl2x(Load80(st1), x)); break;
    case OP_F2XM1:   Store80(st0, D2xm1(x)); break;
    }
}

// [esp] = op, [esp+4] = return address into the trampoline.
__declspec(naked) static void TrigCore() {
    __asm {
        push ebp
        mov ebp, esp            // [ebp+4] = op
        pushfd
        pushad
        mov esi, esp
        sub esp, 544
        and esp, 0xFFFFFFF0
        mov edi, esp            // edi = FXSAVE area (512) + 16 bytes extra
        fxsave [edi]
        fninit
        push 0x1F80
        ldmxcsr [esp]
        add esp, 4
        push edi
        push dword ptr [ebp + 4]
        call DoTrig
        add esp, 8
        fxrstor [edi]
        mov eax, [ebp + 4]
        cmp eax, OP_FSINCOS
        jne not_sincos
        fld qword ptr [edi + 512]   // ST0 = cos, ST1 = sin
        jmp done
    not_sincos:
        cmp eax, OP_FPTAN
        jne not_ptan
        fld1                        // ST0 = 1.0, ST1 = tan
        jmp done
    not_ptan:
        cmp eax, OP_FPATAN
        je do_pop
        cmp eax, OP_FYL2X
        jne done
    do_pop:
        fstp st(0)                  // result was written to ST1
    done:
        mov esp, esi
        popad
        popfd
        pop ebp
        lea esp, [esp + 4]          // drop op (above the return address); lea keeps EFLAGS
        ret
    }
}

__declspec(naked) static void H_fsin()    { __asm { push OP_FSIN    } __asm { jmp TrigCore } }
__declspec(naked) static void H_fcos()    { __asm { push OP_FCOS    } __asm { jmp TrigCore } }
__declspec(naked) static void H_fsincos() { __asm { push OP_FSINCOS } __asm { jmp TrigCore } }
__declspec(naked) static void H_fptan()   { __asm { push OP_FPTAN   } __asm { jmp TrigCore } }
__declspec(naked) static void H_fpatan()  { __asm { push OP_FPATAN  } __asm { jmp TrigCore } }
__declspec(naked) static void H_fyl2x()   { __asm { push OP_FYL2X   } __asm { jmp TrigCore } }
__declspec(naked) static void H_f2xm1()   { __asm { push OP_F2XM1   } __asm { jmp TrigCore } }

static void* const kHandlers[OP_COUNT] = {
    (void*)H_fsin, (void*)H_fcos, (void*)H_fsincos, (void*)H_fptan,
    (void*)H_fpatan, (void*)H_fyl2x, (void*)H_f2xm1,
};

// Det1(fn, x): call fn with MXCSR 0x1F80 and x87 CW 0x27F (all exceptions masked,
// 53-bit, nearest), restoring the caller's MXCSR and CW afterwards; the result stays in ST0. The CRT
// only takes its SSE2 code in that state, and it fixes the rounding of our own arithmetic. The switch
// is done in asm around the call itself: MSVC moves calls across inline-asm blocks, so an RAII guard
// (ctor/dtor with __asm) ends up restoring the state BEFORE the guarded call.
typedef double(__cdecl* DFn1)(double);
__declspec(naked) static double __cdecl Det1(DFn1 fn, double x) {
    __asm {
        push ebp
        mov ebp, esp
        sub esp, 16                     // [esp] saved MXCSR, [esp+4] saved CW, [esp+8] new MXCSR, [esp+12] new CW
        stmxcsr dword ptr [esp]
        fnstcw word ptr [esp + 4]
        mov dword ptr [esp + 8], 0x1F80
        mov word ptr [esp + 12], 0x27F
        ldmxcsr dword ptr [esp + 8]
        fldcw word ptr [esp + 12]
        push dword ptr [ebp + 16]       // x
        push dword ptr [ebp + 12]
        call dword ptr [ebp + 8]
        add esp, 8
        ldmxcsr dword ptr [esp]
        fldcw word ptr [esp + 4]
        mov esp, ebp
        pop ebp
        ret
    }
}
static __declspec(noinline) double DAcos(double x) { return acos(x); }

// Targets for the game CRT's large-argument exits (SSE2 sin/cos/tan "jmp <x87 version>", see
// crt_sites.h). State there: [esp] = return address, [esp+4] = x, xmm0 = x; the x87 code they replace
// returns ST0 = result and may clobber eax/ecx/edx/xmm, like the SSE2 code itself.
static double __cdecl CrtSin(double x) { return Det1(DSin, x); }
static double __cdecl CrtCos(double x) { return Det1(DCos, x); }
static double __cdecl CrtTan(double x) { return Det1(DTan, x); }
__declspec(naked) static void G_sin() { __asm { sub esp, 8 } __asm { movsd qword ptr [esp], xmm0 } __asm { call CrtSin } __asm { add esp, 8 } __asm { ret } }
__declspec(naked) static void G_cos() { __asm { sub esp, 8 } __asm { movsd qword ptr [esp], xmm0 } __asm { call CrtCos } __asm { add esp, 8 } __asm { ret } }
__declspec(naked) static void G_tan() { __asm { sub esp, 8 } __asm { movsd qword ptr [esp], xmm0 } __asm { call CrtTan } __asm { add esp, 8 } __asm { ret } }
// indexed by Op (OP_FSIN, OP_FCOS, OP_FPTAN used)
static void* GameCrtHandler(int op) {
    return op == OP_FSIN ? (void*)G_sin : op == OP_FCOS ? (void*)G_cos : op == OP_FPTAN ? (void*)G_tan : nullptr;
}

} // namespace detmath

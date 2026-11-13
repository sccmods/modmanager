# Co-op / multiplayer netcode (Quazal Net-Z SyncSim lockstep)

Exe addresses are absolute VAs (base 0x400000).

## Model

Co-op and MP use Quazal Net-Z **SyncSim**: deterministic lockstep. Peers don't replicate any world state. They exchange only inputs, and every machine runs the full simulation (AI, Havok, animation).

- Duplicated object `NetInputSync` (vtable 0x10E98BC; `_DO_NetInputSync` 0x10E5F1C) has 6 datasets: `ControllerAxisDataset`, `GameInputsDataset`, `KeyInputsDataset`, `MouseAxisDataset`, `SoundInfoDataset`, `SyncEventDataset`. Members: `m_InputQueue`, `m_MouseQueue`, `m_GameInputs`, `m_ControllerAxis`, `m_SyncEventQueue`, `m_StopSoundQueue`.
- `NetClientInfo` (vtable 0x10E6114) holds RMCs: `RMCSyncSimCreated`, `RMCSyncSimLogsDumped`, `RMCSyncDebugState`, `RMCKickPlayer`, `RMCVoiceDataPacket`, …
- Divergence detection uses checksums (`StationChecksum` dataset). Debug output goes to `DivergenceTracking\%s\Station%u\`, plus `Replay_Divergence` and `DivergenceReport`.

## `[NetZ]` keys (ConvictionSettings.ini, retail values)

`SyncMinInputDelay=70`, `SyncMaxInputDelay=200`, `SyncInitialInputDelay=100` (ms), `SyncInitialStepFrequency=10`, `SyncMaxStepFrequency=30` (Hz = sim steps/s = co-op frame rate), `NbStepBundling=2` (each packet carries current + 2 past steps), `MaxBufferedSteps=7`, `EnableCheckSum=true`, `UseCheckSumLogging=true`, `FullChecksumLogs=false`, `AssertOnDivergence=false`, `EnablePackageCRC=true`, `DoMSAssetsCRC=false`, `DoHavokXML=false`, `DoAnimModelBoneChecksum=true`. They're read in the code around 0x7C372F (Ghidra has no function there).

## Frame delta (main loop 0x42CE22)

- `g_SyncSim = [0x142DBA0]`. `IsSyncSimRunning` 0x7C0B5F: `g_SyncSim && [g_SyncSim+0x7C] == 3`. `GetSyncStepDelta` 0x7C09BD: `1.0 / float[g_SyncSim+0x90]` (0.033 if no SyncSim).
- **Running SyncSim:** delta = 1/stepFrequency, one engine tick per rendered frame. If `float [0x142DFD8] > 0`, the loop sleeps until that frame time has passed and uses it as the delta. That global is cleared by 0x7C409F (SyncSim teardown), 0x79D7E7 and 0x7A0433 (level load), and is also written near 0x550691. **So in co-op, sim dt is already fixed, but render rate == sim rate and the slowest peer paces everyone.**
- **Offline:** delta = real frame time clamped to [1/MaxFPS, 0.1] (MaxFPS read from `Engine.Display`, User.ini, clamped 30–1000), averaged over the last 6 frames (ring at 0x12653A0, index 0x1394F64).
- Engine Tick 0x79F0D9 (`__thiscall(engine, float dt)`) runs the sim and the frame in one function. `Level->Tick(2 /*LEVELTICK_All*/, dt)` is level vtbl +0x60. It sets LevelInfo+0x70C bit 0x40000 when dt > 0.042 and LevelInfo+0x72C bit 0 when dt > 0.05.

## Cross-machine determinism risks

- **D3DX vendor paths (known cause of Intel/AMD desync):** the exe imports d3dx10_41 `D3DXVec3Normalize`, `D3DXVec3TransformCoord/Normal`, quaternion/matrix helpers, and `D3DXCpuOptimizations`. With optimizations on, D3DX uses vendor-specific SSE/3DNow paths whose rsqrt differs bitwise between Intel and AMD.
- x87 transcendental instructions in the exe (linear sweep counts): fsin 79, fcos 111, fsincos 7, fptan 25, fpatan 95, fyl2x 12, f2xm1 2. Their last bits are microarchitecture-dependent. fldcw 746.
- `rsqrtss` ×3, all in one function 0xBC02E0 (not identified yet).
- Threads: `CSCAnimThreading`, Lead3D particle/soft-body/render threads, `SetProcessAffinityMask` (vanilla mask 1). Any sim result that depends on thread count or scheduling is a risk.
- DXVK d3d9 `SetupFPU()` copies native behaviour (PC_24, RC_NEAR, exceptions masked, unless `D3DCREATE_FPU_PRESERVE`), so DXVK and native D3D9 peers get the same x87 state.
- Unverified: does any render-thread result feed the sim? For example `SampleBoneLighting` (stealth light level?), GPU vis queries, or a shared RNG advanced by particles. If so, GPU, driver or frame differences would desync.

## CPU-dependent float paths in the exe (what ConvictionDesyncFix removes)

Source: `mods/DesyncFix/`. Plugin: `ConvictionDesyncFix.asi` + `.ini` in `scripts\`. It writes `MathHash=XXXXXXXX` to its log (`scripts\.log\ConvictionDesyncFix.log`), and every peer must show the same value.

The plugin only patches the retail 1.04 exe: PE timestamp `0x4BF6EA5E`, SizeOfImage `0x1121000` (an early build checked `SizeOfImage > 0x1400000` and so never patched anything; the log then says "base/size mismatch, nothing patched").

- **D3DX switch-on:** besides the explicit `D3DXCpuOptimizations` import, the game enables the vendor paths itself whenever every station reports the same CPU class byte (0x7C5957 reads station +0x434). Intel and Ryzen report the same byte, so the paths stay on in mixed sessions. Wine/Proton ship a different d3dx10_41, so even the reference path differs between Windows and Proton. The plugin's `D3DXMath=2` replaces the 19 imported helpers (exe + Lead3DEngine.dll) with scalar-SSE versions, all within 2.7e-6 of real D3DX.
- **Inline x87 trig:** 331 FSIN/FCOS/FSINCOS/FPTAN/FPATAN/FYL2X/F2XM1. 326 are redirected through trampolines (323 windows; `mods/DesyncFix/tools/gen_x87_sites.py`, report in `x87_sites_report.txt` next to it). Not patched:
  - 0xDB7E62: decode disagreement;
  - 0xDC159D, 0xDC16CD, 0xDC1D0D: CRT x87 sin/cos/tan, where `fnstsw` reads C2 afterwards;
  - 0xDC1BEF: a branch target.

  The four CRT ones are unreachable once the next two fixes are in.
- **Static CRT dispatchers (23 entries, flag `__use_sse2_mathfcns` = 0x14A5EBC):** each one checks that the flag is set, that `MXCSR & 0x1F80 == 0x1F80`, and that `CW & 0x7F == 0x7F`. Otherwise it runs the x87 version. The plugin sets the flag and NOPs the final JNE (`mods/DesyncFix/tools/gen_crt_sites.py`). The cdecl entry's SSE2 body starts with `movlpd xmm0,[esp+4]`, and the `_CIxxx` one with `push ebp; … fstp [esp]`.
- **Large arguments in SSE2 sin/cos/tan still go to x87.** The bodies test the high word of x and jump back to the x87 version:

  | Function | Threshold | Back-jump |
  |---|---|---|
  | sin | `(hi&0x7FFF)-0x3030 > 0x10C5`, i.e. \|x\| ≥ 2^16·1.3125 = 86016 | 0xDD60F2 → 0xDC157F |
  | cos | same as sin | 0xDD62A4 → 0xDC16AF |
  | tan | `-0x3820 > 0x8A8`, i.e. \|x\| ≥ 12288 | 0xDD69DD → 0xDC1CEF |

  Results there are bit-identical to FSIN and wrong by up to 1e7 ulp at 2^40. The plugin retargets the three jumps to its own Cody-Waite reduction (fdlibm 33-bit pi/2 pieces, exact products for \|x\| < 2^20·π/2, fmod(x, 2π) above that). Accuracy is ≤ 2 ulp (tan ≤ 4) against Python/UCRT. No other SSE2 body jumps back into x87 code. In the modern MSVC static CRT (the plugin's own), log/acos fall back only on the MXCSR/CW check, and atan2/exp never do.
- **MSVC pitfall:** an RAII guard that does `ldmxcsr`/`fldcw` in `__asm` in its ctor/dtor does not protect a call. `/O2` emitted the dtor's restore *before* `call DSin` in `{ Guard g; return DSin(x); }`. Switch the FPU state in a naked asm wrapper that makes the call itself (`detmath::Det1`).
- Not covered: MXCSR FTZ/DAZ are not part of the CRT check, so SSE math runs under whatever FTZ/DAZ the game thread has. That matches across peers unless a third-party DLL (overlay, driver) changes it on one machine.

## Community projects

| Project | Approach |
|---|---|
| [Maksidrol/scc-lan-fix](https://github.com/Maksidrol/scc-lan-fix) | Community LAN co-op fix; install as documented by its author and use Fusion Fix `FixLAN = 0` for compatibility |
| [Ododo/scc-lan-restore](https://github.com/Ododo/scc-lan-restore) | Community LAN co-op tool |
| Fusion Fix | Community compatibility option |
| Steam "Co-op 30 fps unlocker" (2017) | Community co-op frame-rate option |

Radmin VPN: join the network, set the Radmin adapter IPv4 metric to 1 (other adapters automatic or higher). Ports in use: UDP 9100, 9103, 10196, 46000.

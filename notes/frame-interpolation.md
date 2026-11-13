# Extra frames between co-op sim steps (ConvictionSmooth)

Exe addresses are absolute VAs (base 0x400000). Source: `mods/Smooth/`. Background on the lockstep loop: [coop-netcode.md](coop-netcode.md).

## Problem

In a lockstep session (co-op, LAN; `IsSyncSimRunning` = `[0x142DBA0]+0x7C == 3`) one engine tick = one sim step = one drawn frame, at the SyncSim step frequency (float `g_SyncSim+0x90`, retail 10..30 Hz). Between steps the main thread sleeps in the step-wait loop. The goal: draw more frames in that wait without changing the sim.

## Frame structure (verified statically)

- Main loop 0x42CE22 → 0x7C4DAD → **step-wait loop 0x7C330E**: `while (!0xAE4920(g_SyncSim) && client->vtbl[0xAC]())`, switch on the step state from 0x7C0ED7 (Quazal 0xAE4C10):
  - 0 = step ready → 0x8C3FA3, leave.
  - 1 = before the next step time → `Sleep(0.001f)` = **E8 at 0x7C3526** (`D9 05 68 54 F4 00 51 D9 1C 24` before it).
  - 2 = a peer's inputs for the step are missing → the same sleep, **E8 at 0x7C344B**, then the 60 s timeout / divergence handling.
- 0x447065 = `void __cdecl(float seconds)` → `Sleep(ms)`. Caller pops the arg.
- `[0x142DFD8]` (main-loop frame-time sleep) is only non-zero while paused (0x55063A), so in co-op the pacing is the step-wait loop alone.
- Engine Tick 0x79F0D9: Level->Tick (vtbl+0x60 at 0x79F455), then the render half (skipped when the step flag `[ebp+0x68]` is 0): actor / particle prep, per-player PlayerCalcView(update = 1), worker threads, audio, Flash, **Client->Tick at 0x79FC66** (`[engine+0x44]` vtbl+0x74, `void __thiscall()`), waits for all workers, GFrameNumber (0x1266038, 64-bit) += 1.
- UWindowsClient::Tick 0x8EF36D: per viewport (`client+0x2C` array, `+0x30` count): IsWindow check, then Repaint (vtbl+0xB4). In a networked session it repaints even at size 0.
- Repaint 0x8F0163: sets controller(`vp+0x30`)+0x410 bit 0x4000, calls engine (`[[vp+0x18]+0x28]`) vtbl+0x78 = **UGameEngine::Draw 0x795E07**, clears the bit.
- Draw: needs `[0x13A21A0]` and `vp+0x37C == 0`. 0x788449 (thiscall on the view context) fills the context and runs `eventPlayerCalcView` (0x788314, FName "PlayerCalcView") with update = 0. Then **E8 at 0x795E54** → 0x789A6D(ctx) (cdecl; `8D 44 24 10 50` before it). Then 0x87C1EC(vp, ctx[1..7], FOV = controller+0x38C) builds the camera scene node, copied (0x30 dwords) to `vp+0x2BC`.
- View context (dwords): [0] viewport, [1] view actor, [2..4] camera location, [5..7] camera rotation (int, 65536 = 360°), [0xF] visibility, [0x10] level (+0x21C HGrid), byte +0x26 AllowRenderPresent.
- 0x789A6D: prim batcher reset, PiP views, 0x7898D6 (camera node from ctx[1..7]), bone transform issue from the current pose (0x84B6C4 → 0x84B397), scene build, then `if (!0x7875DE()) { AllowRenderPresent; RenderFrame }`: in single-threaded mode the frame is rendered and presented inline.
- 0x7875DE = render thread in use: `GetOptions()+0x1C && ![0x13A2178] && ![0x13A217C]`. Threaded mode kicks the frame from the main loop at 0x78A1EE after the frame boundary 0x78BEEC (waits for render / particle / soft-body threads, l3d::Update, deferred geom updates 0x891E51, SwapBuffers, CompactBuffers, PostOptions blend, bone lighting, Level vtbl+0x520(dt)). No exe code was found that sets Options+0x1C other than the `l3d-thread` console toggle; the default was not confirmed.
- Lead3D command buffers in immediate mode execute at issue; RenderFrame consumes and empties the read buffers, so nothing is executed twice.
- Synced RNG: appRand 0x446820 calls `[0x13C766C]` = 0x7C09A2 in a session → Mersenne Twister at `g_SyncSim+0xC0` (0xAE2DC0 → 0xB06E80): 624 state dwords, index +0x9C0, then mag01; 0x9CC bytes.
- `g_SyncSim+0x70` = step counter (incremented per step in 0xAE4C10).
- Engine getter 0x792C63 (`[0x13A2370]`, else `[0x13A236C]`); client = engine+0x44.
- Divergence: 0x7C4991 shows `DivergenceMessageBoxTitle`.

## What the mod does

1. **Hook A** (0x7C3526, 0x7C344B → own `__cdecl(float)`): if enabled, the SyncSim runs, a real frame was drawn in the last 0.5 s, the next frame is due (`1/TargetFPS` since the last present), rendering is single-threaded, the cost estimate ≤ MaxFrameCostMs, and (state 1 only) `waitEnd + stepPeriod − now > 1.25·cost + MarginMs`: snapshot the MT, set the in-extra flag, call `client->vtbl[0x74]()` under SEH, compare / restore the MT, check the step counter. Otherwise the original sleep. State 2 draws only with WhileWaiting=1 (no deadline known there).
   - The exe never calls timeBeginPeriod (only d3d9.dll / version.dll / binkw32.dll reference it), so the 1 ms sleep may last a whole timer tick (~15.6 ms), which leaves only one or two chances per step. `PreciseWait=1` (off by default) does the 1 ms with a high-resolution waitable timer while a session runs; that also lets steps start closer to their due time (content unchanged). The stats line logs the measured sleep length.
2. **Hook B** (0x795E54 → own `__cdecl(ctx)`): on a real frame (first viewport per GFrameNumber value) record per-viewport history (up to 4): location, rotation, view actor, pivot. Pivot = camera + forward·t, t = (actor.Location (+0x94) − camera)·forward, kept when 1 < t < 2000. A view-actor change, a rotation component change > CutAngle or a move > CutDistance in one step is a cut (no smoothing).
   - Camera: Interpolate shows `cur + (a − 1)·Δ` (real frame = previous step, one step of latency), Extrapolate `cur + a·Δ`, Hold `cur`; a = (now − realFrameTime)·stepHz clamped to [0, 1], Δ = wrap-aware cur − prev. Extrapolated pitch is held short of ±16000. Values in 0..65535 stay in that range.
   - Location is orbited: `pivot − forward(rot)·t` (Orbit=1); unchanged when the rotation equals cur.
   - The original 0x789A6D runs with that camera; afterwards each ctx[2..7] dword that still holds the written value gets the true value back, so 0x87C1EC and `vp+0x2BC` see what vanilla computes.
   - Real frames are only shifted while extra frames ran in the last 0.5 s.
3. Install: byte checks at all three sites and the E8 targets (0x447065, 0x447065, 0x789A6D); any mismatch (another mod hooking the site) patches nothing. rel32 writes under `PatchLock` with `WriteCodeAtomic`.
4. Stats line once a second: step Hz, ticks/s, extra frames/s and cost, skipped wait iterations (budget / cost / threaded), average sleep length, RNG restores, camera drift (Draw's own camera differing from the real frame's in an extra frame).

## Why it should not touch the sim

- No tick, no Level call, no frame-boundary call (0x78BEEC) runs for an extra frame; GFrameNumber does not move.
- Vanilla Draw already runs per local viewport only (each peer draws its own player), so any per-player state Draw writes cannot be checksum-relevant, or vanilla co-op would desync.
- Draw's PlayerCalcView passes update = 0 (Tick passes 1).
- The remaining risk is anything global that counts Draw calls. Guarded: the synced RNG (restored, logged) and the step counter (mod switches off). Not guarded: unknown counters.
- Timing, the camera history and all decisions use QueryPerformanceCounter in render-only code; nothing is written back to the sim. The camera values Draw stores in the viewport are vanilla's.

## Assumed, not verified

- ctx[5..7] order is Pitch, Yaw, Roll (UE2). Orbit uses it; Orbit=0 avoids it.
- Script code reached by Draw's PlayerCalcView(update = 0) does not change synced state.
- Particles, Flash and audio need no per-frame call for a repeated frame (they keep last step's output).
- The bracket around 0x7C4DCD (0x45FC4F / 0x45F5B0, singleton 0x1419204+0x39) doesn't make a draw inside the wait unsafe.
- After a peer wait (state 2) the next step is due about one period after the wait ended; if Quazal keeps a fixed grid instead, an extra frame can make one step late by up to its cost (local only).
- Rendering is single-threaded by default on PC.

## Not done

- **Local look-input prediction:** input reaches the sim 70–200 ms later (`SyncMin/MaxInputDelay`); doing it right needs the pending-input queue / delay in NetInputSync, not located. Messages are not pumped during the wait either.
- **Tier 2, actors:** node matrices go through IssueGeomUpdate (0x891673) → SpatialUpdate (HGrid re-association), occluders, decals; writing interpolated transforms and restoring them would re-link the grid twice per frame. Needs a render-side transform override. Keys `ActorInterpolation` (hidden, ignored).
- **Tier 3, bones:** re-issued from the anim pose every Draw (0x84B397, 0x2C bytes per bone, format unknown). Key `BoneInterpolation` (hidden, ignored).
- Split screen: extra frames only happen if it runs through the SyncSim step-wait loop (not checked).

## In-game test checklist (nothing has been run in game)

1. Solo: log says `Hooks installed`; game unchanged; no stats lines.
2. Co-op, both PCs modded: stats lines appear; `extra` > 0; `threaded` stays 0 (else the default is threaded and the mod does nothing); `rng restores` 0; `camera drift` ideally 0. If `1 ms sleep took` is ~15 ms and `extra` is low, try PreciseWait=1.
3. Turn the camera at the 30 Hz cap: smooth with Interpolate; compare Extrapolate; Hold must look like vanilla but at the higher FPS counter.
4. **Desync check:** a full co-op mission / Deniable Ops match with only ONE peer modded (Enabled=1, TargetFPS=144), then with Enabled=0 vs 1 mid-session (live reload). No DivergenceMessageBox, no `Divergence` folders under `DivergenceTracking\`. Repeat with WhileWaiting=0/1.
5. Stress: low step rate (10 Hz at start of a session), loading, checkpoint reload, cutscenes / camera cuts (no smear), Mark & Execute and HUD markers line up with the world, aiming in first-person cover (Orbit off?).
6. Frame pacing: step Hz in the log must not drop with the mod on (extra frames must not delay steps); try vsync on and off.
7. Alt+Tab / minimize during a session; ConvictionWindowed toggle.
8. Another mod hooking 0x7C3526 / 0x7C344B / 0x795E54: Smooth logs `another mod?` and patches nothing.

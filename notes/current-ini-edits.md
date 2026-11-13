# A repacked Conviction.umd vs retail, and what the PC build reads

These notes were made on an install whose `Conviction.umd` had been repacked with UMDModTemplate. Several mods take its values as defaults or reference points (ConvictionMaxQuality `[Limits]`, ConvictionSights `AimZoom`), so its semantic diff against retail is summarised here (produced with `scripts/renderer-re/inidiff.py`).

| File | Change |
|---|---|
| weapontuning.ini | 436 changed lines (weapon balance) |
| weapontuning_npc.ini | 364 changed lines |
| npcconfig / npcthug / other npc*.ini | 86 / 74 / 70 each: detection-cone changes |
| convictioninputsretail.ini | F1 = `l3d-post`, F2 = `Invisible`, F3 = `Invincibility`, F6 = `LOADINITIALCHECKPOINT`, F7 = `ToggleFreeFixCam`, F8 = `FIXCAM`, F9 = `CycleTestCameras`; Joy bindings removed |
| convictioncamera.ini | zoom FOV values set to 1.0 |
| healthtuning.ini | InitialHealth 1000→400, RegenRate 80→30, RegenDelay 0→5, CombatRegenRate 80→5, CombatRegenDelay 10→30, UseAcceleratingRegen → false |
| pools | Decal 250→1000, ParticleSystem 250→500, SpriteEmitter 1000→2000, EWallHit 10→20, Etracer 50→100 |
| aiconfig.ini | corpse limits 5/8 → 20/24; diversion list changed |
| convictionxbox.ini | CacheSizeMegs 4→8, Channels 32→64 |
| threadconfig.ini | AnimThread / CQThread PCQuad 3→4 |

The pool and corpse-limit values above are also the defaults of ConvictionMaxQuality's `[Limits]` section. That mod sets them in memory, so they keep working with a vanilla UMD.

## What the PC build actually reads
- **convictionxbox.ini `CacheSizeMegs` / `Channels`: probably no effect on PC.** `CacheSizeMegs` is a native config property of `Engine.GameEngine` (registered at exe `0x7944C1`), which is filled from the system INI. On PC that is the loose `system\Conviction.ini` (`[Engine.GameEngine] CacheSizeMegs=4`), not ConvictionXbox.ini. It sizes the Unreal `GCache`, which the Lead3D renderer barely uses. The string `Channels` doesn't appear in the exe at all, and Conviction.ini has no `[DareAudio.DareAudioSubsystem]` section. Neither one is verified in game.
- **`[l3d]` keys are read from `Conviction.ini`** (GConfig, file = NULL), by exe `0x78A74A`: `Threading` → Options+0x1C, `MultipassLighting` → +0xD4 (PC false, Xbox true), `Shadows` → +0xD5, `BudgetCoopSpots` → +0x20C, `BudgetCoopOmnis` → +0x210. The budgets are **not a quality setting**. Their only reader in LeadD3DRender is a debug colour view at `+0x126F8` that shades lights green or red against the budget. They are not light limits.

## Other keys worth modding (seen in level / class data, not edited yet)

- **Actor properties:** `bScreenCull`, `ScreenCullRadiusScale`, `CameraFadeMode`, `AnimLOD`, `DrawScale`, `DrawScale3D`, `bHidden`
- **engine.u properties:** `DistanceFadeStart` / `DistanceFadeEnd`, `EmitterLODDistance`, `ShadowDistanceFadeStart`
- **aiconfig:** `m_bAllowLODNoRoot`, `m_fLODNoRootDistThreshold`

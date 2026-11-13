# Accuracy, reticle and FOV (ConvictionSights)

Found while building ConvictionSights (`mods/Sights/`).

## Installed UMD vs retail (accuracy / FOV only)

- **weapontuning.ini**: only the three shotguns (M3, SPAS-12, 500) differ. Their `m_FireDispersionDef` was cut to min 0.002 / max 0.015 / per shot 0.01 (retail 0.013 / 0.074-0.078 / 0.057-0.06), and the pellet cones `m_fMinimum/MaximumShellConeAngle` to 0.01 / 0.02 (retail 0.04 / 0.065). No other gun's spread was changed, and spread was never zero.
- **convictioncamera.ini**: ten zoom FOV multipliers set to 1.0 (`_Zoom` 0.5, `Downed_zoom` 1.8, `Peek*_Zoom` 1.5 / 1.33, `ExtendedPeek*_Zoom` 1.33, `Back2WallStand*_Zoom` 1.5 / 1.33). The installed `Back2Wall_Zoom FoV=1.5` and `NarrativeWalk/Grim_Zoom` 1.2 were left at retail.
- No reticle key differs.

## Player spread (Conviction_game.exe)

| Address | What |
|---|---|
| 0x53DFBA | `float __thiscall GetCurrentDispersion(weapon)`. Returns `weapon+0xCB0` when the owner (`weapon+0x7C`) has flag `0x100000` at `+0x64`, otherwise 0. NPC aim does **not** use it. Prologue `83 EC 20 56 8B F1` (6 bytes, position independent) |
| 0x53FA84, 0x53FE73 | Fire paths: call it, then rotate the shot by a random angle in [-spread, +spread] (two `fptan`). Spread is applied if (target check `0x53EBB6` && !pawn `+0xA44 & 0x400`) or pawn speed > 20 or current > min (`0x53DFE9`) + 1e-6. Then vtable `+0x704` fires the trace |
| 0xDB71BC | HUD reticle update: `call 0x53DFBA` and store at `hud+0xB0` (reticle bloom) |
| 0x53DAE3 | Copies the active `m_FireDispersionDef` (8 floats at `weapon+0xCC0`) to the caller, then lets each upgrade replace it (vtable `+0x6BC`) or modify it (`+0x6C0`) |
| 0x53E251 | Per-shot add: `weapon+0xCA0 += per-shot`, clamped to max. 0 if `weapon+0x85C & 0x400` (= `m_bDisableSpread`, set false in retail `[Echelon.BasicWeapon]`) |
| 0x53E0B0-0x53E24E | Recovery: lowers `+0xCA0` toward the min, applies the precision / crouch modifiers, smooths into `+0xCB0` (`0x454FFD`) |
| `[esi+0xCA0]` | What the CT's "No Recoil" zeroes. It is the current spread, not recoil |

The pellet cone (`m_fMinimumShellConeAngle` etc.) is separate from this. GunStock copies `m_GunStockFireDispersionDef` over `m_FireDispersionDef` through GConfig at 0x54DF27.

## Camera config

Camera modes are read from `ConvictionCamera.ini` (plus `...Chase/Coste/Test.ini`, picked at 0x5A0C30) through GConfig `GetSectionPrivate` (0x5A70D8), so a `FConfigFile::Read` hook can change them. Values are strings like `t== v=90` (`t==` absolute, `t=*` multiplier on the parent / modifier) or `t== x=0 y=9`. Key names are registered at 0x5BB02F (`FOV`), 0x5BB42B (`reticle`) and 0x5BB48E (`reticlePos`). `[Default] FOV=90`, `[_Zoom] FOV t=* 0.5`, `[_Scope] FOV t== 65`, `[Default] reticlePos x=0 y=9`, `[Echelon.ECamera] m_splitscreenFOVmultiplier=0.7`.

## ConvictionSights

- **[Accuracy]**: entry hook on 0x53DFBA; result × (100 − Accuracy)/100. This covers fire and the reticle. `PelletSpread` scales the retail pellet cones in WeaponTuning.ini.
- **[Reticle]**: `ReticleBloom` ≥ 0 redirects the HUD call 0xDB71BC to the unscaled original × percent. `ReticleX/Y` and `HideReticle` edit `[Default]`.
- **[FOV]**: `BaseFOV`, `AimZoom` (percent of the retail zoom: 0 = the installed UMD's no zoom, 100 = retail; each `*_Zoom` keeps its retail share), `ScopeFOV`, `SplitscreenFOVMultiplier`.
- Open questions: whether `reticlePos` moves the aim ray, and the camera-mode composition at intermediate AimZoom values (the endpoints reproduce the UMD and retail exactly).

## FOVFactor

- Camera mode step **0x5B32D0**, thiscall(camera). Verified bytes `55 8B EC 83 EC 1C 53 8B D9 8B 4B 28 8B 01 FF 90 B4 00 00 00 83 F8 01`. Types 2..7 take the path that writes `camera+0x2C = mode->vt+0x90() * 0x51AF67(camera)` (0x5B331C) on every step, so scaling it after the call never compounds. Type 1 writes nothing.
- Mode entity at camera+0x28: vt+0xB4 = type (2 = gameplay), vt+0xB0 = mode id (0x51BCAB passes vt+0xB0 to the id → name switch). The mod calls both virtuals instead of reading raw fields.
- Mode names: cdecl switch **0x5A1A9E**(FString*, id), ids 1..245 (1 `Same`, 2 `Walk`, … 245 `Test_Zoom`). Name = the `[Section]` in ConvictionCamera.ini; `_Zoom`/`_Scope`/`_Execute`/`_CrawlSpace` suffixes compose the modifier sections.
- The list covers modes in the retail `bak\Conviction.umd` (md5 1878DB71…) ConvictionCamera.ini: a mode qualifies when its suffixes are only `_CrawlSpace` and its FOV chain (parent=, then modifiers) holds no absolute `t==` FOV but [Default]'s (a `t=*` share is fine), minus scripted / close-up sets (Same, Dead, Explosion, Interrogate*, INTERRO_*, H2H_*, MAE_*, DeathFromAbove, ScriptedEvents, SE*, COOP_LDE_*, Narrative*, Marketing, NPC, Animated, TutorialCam*, Filming*, Test). Sectionless JumpWindow (14) and Back2WallStandShootOver (132) are kept. 53 ids: 2 5 6 9 12–20 22 24 26 28–30 34 35 39 41 43 47 51 53 55 57 62 67 72 77 82 87 92 97 102 107 112 117 118 124 132 137–139 214 217 220 223 226 229.
  - Also covers GunPoint, JumpWindowAnim, JumpRailingAnim, HorPipeShoot, LedgeShoot, LedgeShootOver, Combat, Downed, DownedShooting, Back2WallStandShootOver, HumanShield (all un-zoomed modes at the base FOV, so hip-fire from a ledge or pipe no longer pops back to the unscaled FOV).
- ConvictionSights `[FOV] FOVFactor` (0.5..2, default 1 = off, live): entry hook with a 6-byte trampoline, chains onto an existing `E9` at 0x5B32D0 (Fusion Fix, or a later Widescreen hook). Result clamped to 1..150°. Local: camera only, not sim input.
- In-game test: FOVFactor 1.3 widens walk / crouch / cover / ledge views; aiming, scopes, gadgets, interrogations and cutscenes unchanged; live edit applies at once; a mode change (walk → aim) has no FOV pop beyond the normal blend; split screen and Coste flashbacks look right; with Fusion Fix FOVFactor also on, both stack.

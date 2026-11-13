# Cut taser (GI_Gun_Tazer)

What is left of the cut taser weapon in the retail files.

## What survives

- Native class `AGI_Gun_Tazer`, vtable **0xFB3D7C**. RTTI chain: AOneHandFireWeapon → ABasicWeapon → AInventoriableItem → AGameItems → AEngineGameItems → AActor → UObject.
  - It differs from the MP446 pistol (vtable 0xFB037C) in only two slots: +0x0 dtor (0x4A803B) and **+0xA4 Tick 0x5429D5**. That Tick runs a distance-based on/off sound and then calls the normal one-hand gun tick 0x5415FF. So firing is plain pistol code.
  - Tick fields: +0xE60 flags (bit0 enabled, bit1 on, bit2 loop playing). +0xE64/+0xE68 on/off distances (squared vs the +0x7C actor's XY distance). Sounds +0xE54, +0xE5C and +0xE6C go through vfunc +0x320 PlaySound. These match the script vars m_bTazerON, m_sTazerLoopStart/LoopStop/TurnOff/ImpactSound and m_fTazerOn/OffSoundDistance in echelon.u.
- `AGI_Tazer_Darts`, vtable 0xF9F304 (ammo item).
- Ammo type 4 `Ammo_TazerDarts` in the ammo loader (weapon INI load 0x5425DE). The vanilla weapontuning.ini has Damage=515, DamageGI=80, Impulse=50, commented out.
- `[Echelon.GI_Gun_Tazer]` in weapontuning(_npc).ini: AI range 400–2000, RF_Single, eWeaponCategory_Special. Ubisoft's comment: "Tazer (Obsolete?)".
- engine.u: `EDamageMethod_Tazer`, `uMValueCATEGORY_GUN_TAZER`, `uMValueGUNTYPE_TAZER`. echelonplayer.u: `EBUTTON_ACTION_PICKUP_TAZER`. Exe: `TazerLBone` / `TazerRBone`.
- MoveMgrNamed.bin: `Gun_Tazer` category, `Tazer` gun type and a `Tazer` one-handed grip value.
- Meshes `Gadget_Tazer`, `_Glass`, `_Display`, `_Dart` (libm-weapon-gadget.usx). Their D/N/S textures are in libt-weapon-gadget.utx. Both are in every map package.

## Missing / unknown

- No `WPT_` weapon type (the enum has no tazer), so the stash, upgrades and the HUD icon probably don't know it.
- No map places one. No sound named Tazer in data\Sounds.
- Not checked: whether the class defaults in echelon.u still point at a mesh and sounds. Not checked: what EDamageMethod_Tazer does on hit (possibly nothing, in which case 515 damage just kills).

## Disabling one light for a while (the low-EMP path)

`scripts/tazer-re/rtti.py <Class> [Base]` prints a vtable, its base chain and the slots that differ.

- Light fixtures are `AEGameplayObjectLight` (vt **0xF7E944**). `AGI_LightFixture_Standard` (vt 0xF7F004) only overrides the dtor. Both derive from AGameItems (vt 0xF738DC).
- **EMP receive is vtable +0x64C**. On lights it is **0x531751**: thiscall `(AActor* instigator, float duration, AActor* source, int spawnEffect, int strongEffect, int a6)`, `ret 0x18`. It does nothing if `+0x578 & 1` is set. It stores +0x818 = instigator and +0x814 = timer = duration. Unless the light is already EMP-off (0x531585: +0x814 > +0x7F4), it calls the AGameItems base 0x52162A, which plays a sound, fires event `GI_EMP_DEACTIVATED` and optionally spawns the effect class +0x670 (strong) or +0x668 (low). Then it calls vfunc +0x2B8(0).
- The light's Tick 0x5322D3 → **0x5321CB** counts +0x814 down. While it is above +0x7F4 the light is off (0x53184C(0, instigator); 0x5318C0 posts AI light events 0xF4/0xF5/0xDE so guards notice). At +0x7F4 it starts the flicker (0x531FFD(1, remaining)). When that runs out (0x532096) the light is back on. **The light restores itself, so the mod only has to make one call.**
- The portable EMP (`AGI_PortableEMP` Tick 0x545397) calls `+0x64C(ownerPawn, [emp+0x7FC], emp, 0, 0, 0)` on each actor in range. The EMP grenade's call is at 0x545355.
- Any actor with `vtbl[0x64C/4] == 0x531751` is a light fixture.
- Aim ray: weapon shot trace 0x5712C0 (thiscall on the pawn, `(out, End, Start, a4, a5)`). It calls SingleLineCheck 0x7D7553 with `Src = pawn+0x664` (the current weapon) and flags 0xC9400004. Start/End are built upstream in the fire paths 0x53FA84 / 0x53FE73 (vtable +0x704) from the camera aim; see "Player aim" below.

## ConvictionTaser

Source: `mods/Taser/`. A taser mode for the player's gun: each shot is a semi-auto dart that knocks out a light for a while instead of firing a round.

- **Gun single shot = vtable +0x71C = 0x53F641** (thiscall(weapon, int first), `ret 4`), shared by all 33 gun classes (37 vtables). The gun tick 0x5415FF calls it while weapon +0x854 & 0x4000 (trigger) is set, +0x82C > 0 and the rate timer +0x84C ≥ +0x840 allows. Inside it: the fire sound weapon +0x89C (PlaySound slot 5), `+0x82C--` unless +0x85C & 0x200, vf +0x710 / +0x70C, the aim, vf +0x704 (trace + hits), and the AI events (0x593B45 types 4 and 5, CEShotFired).
- Player aim inside 0x53F641: camera = controller (pawn +0x3D0) +0x704 (0x514702). If +0x85C & 4, the aim is already at +0x868. Else, if 0x5BF00E (aim assist) doesn't apply: camera +0x59C ? 0x5AAF81(cam, out) : cam +0x94 + 0x450EF5(0x5AA546(cam)) × 25000. Stored at weapon +0x868. Muzzle = 0x53D385(weapon, out). End = muzzle + normalise(aim − muzzle) × (dist + 50), plus spread.
- The mod patches all 37 slots. With taser mode on (a toggle key, with game on / off sounds), for the local player's gun it skips 0x53F641 entirely: no round, gunshot, flash, recoil or AI event. It fires the dart itself: aim as above (no aim assist, no spread), then 0x5712C0 directly into its own TArray (freed with 0x6CAD65), then the light EMP call. The light's EMPSound +0x710 (vanilla Play_PHYS_Medium_Light_Destruction) is swapped for [Sounds] Impact during that call.
- Semi-auto: a dart (or a recharge click) needs the trigger flag to have been seen clear by the engine tick since the last one.
- Sounds (class defaults from the retail echelon.u). The cut taser has none of its own (no mesh either; m_fTazerOn/OffSoundDistance 800/900, 1-round clip):
  - Fire: Play_Sfx_Surv_Cam_disable_EMP
  - Impact: Play_Sfx_EMP_Portable
  - On: Play_Sfx_Surv_cam_Enable
  - Off: Play_sfx_sonic_goggles_off
  - Empty: the gun's m_sEmptyClip. Its offset is found at runtime by scanning weapon +0x400..+0x1000 for any of the 23 known empty-clip sound objects. The fallback is W_MP446_Viking_Empty.
- Log lines to check: "Gun single shot replaced in 37 vtables", "Sound … : <ptr>" (null = not loaded), "Gun empty-clip sound field: weapon +0x…", "Dart #n … hit light". Still to confirm in game: whether Sam's fire animation / recoil plays without 0x53F641.
- Signatures: `scripts/tazer-re/checksigs.py <plugin.cpp>` checks a plugin's Sig table, the light vtables, the engine vtable and the call site against the exe on disk.

An earlier design redirected the pawn's shot trace instead (the E8 at 0x574F0B → 0x5712C0, chaining another plugin's redirect): after the original trace, if a dart was armed and `ecx` was the local pawn, it sent the first hit actor (or its +0x7C owner) the light EMP call and set `out->count = 0` so 0x571407 applied nothing. It loaded but fired no darts in game and was replaced. A finding from it still holds: passing a null instigator to the EMP call still switches the light (0x53184C only forwards it to vf 0x6B0 / 0x6B4), but 0x5318C0 then skips the AI light event, so guards don't notice.

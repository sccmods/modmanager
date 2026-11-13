# Whistle (ConvictionWhistle)

A key that makes Sam whistle to lure guards. It uses the game's sticky-camera whistle with Sam as the source. Source: `mods/Whistle/`. RE helpers: `scripts/whistle-re/` (`t_bc.py` lists broadcast/PostEvent calls near an event id, `t_d.py <va> <len>` disassembles). DareStudio.uax holds 18,846 sound events.

## The vanilla whistle

- `UseStickyCamState` action handler 0x761F05: `cam = 0x5762C3(pawn)`, requires `cam+0x56C == 0xF`; action 2 calls **0x54C012** `void __thiscall(GI_Sticky_Camera*)`. Action 1 (0x761F64) and 4 go through `pawn+0x11EC` vf+0x144; action 3 is cam vf+0x584 (explode). Input: actionscheme.ini `Event=Whistle, eActionType_PressB, EBUTTON_ACTION_WHISTLE`.
- 0x54C012:
  - if `GetEngine()+0xD4` (co-op map), it plays `[cam+0x93C]` = m_sndCamNoise_COOP, else `[cam+0x938]` = m_sndCamNoise. It skips everything when 0x7CBE0C(sound) is non-zero.
  - Play: actor vf **+0x320** PlaySound `(USound*, BYTE slot, float, int, int, int)`, ret 0x18, called with `(snd, 0, 0.0f, 0, 1, -1)`.
  - Event: 0x3C zeroed, type **0x14 AI_HEAR_WHISTLE**, +0x08 = cam+0x94 location, +0x28 |= 1, +0x14 = the camera, +0x18 = `[cam+0x934]+0x3D0` (owner's controller) when +0x934 is set. Then `0x586161(ev, 1, 1, 0)` (the takedown-noise broadcast, see [non-lethal.md](non-lethal.md)).
- Sounds (GI_Sticky_Camera defaults in echelon.u): `DareStudio.Play_Sfx_Gadget_sticky_cam_make_noise`, `..._make_noise_coop`, `Play_sfx_sticky_cam_noise_no_signal`. **DareStudio has no human whistle.** The only other "whistle" events are wind (`Play_SFX_Window_Wind_Whistling`, `Play_rnd_wind_burst_whistle`, `Play_sfx_whistle_wind_POV_window`). Script names `EchelonLevelInfo.RandomWhistle`, `EMOTION_Whistle` / `EMT_Whistle`, `AI_HEAR_CAMERA_WHISTLE` exist but were not followed.
- Diversion row (aiconfig.ini): HEAR_WHISTLE fRange 1300, fCitRange 600, AL_SEARCH, RT_Big, IT_Interaction, IS_Walk, post-investigate 10 s, stop distance 300, bReactInCombat true, CIT_REACTION_LOOK.

## Pawn PlaySound

AEPlayerPawn (vtable 0xFFF134) +0x320 = **0x556576**, the camera's (0xFCECFC) = 0x7E705F. Both have the same arguments and both end in the audio subsystem Play (`[[actor+0x134]+0x3C]+0x48` vf+0x8C). The pawn version refuses slot 1 for a player with `+0x680 & 0x100000`; slot 0 is fine. AEPlayerPawn vf+0x2D0 IsDead = 0x4AA5EC (`[+0x68] >> 15 & 1`).

## ConvictionWhistle

- The UGameEngine::Tick hook (chained, same as Cheats / Checkpoints) polls the key, and only acts when the game time `[AIManager+0x130]+0x688` advanced since the previous tick (not paused / menu / loading), the local pawn is an AEPlayerPawn and alive, and the cooldown has passed. In a networked session it does nothing unless Coop=1.
- Sound: `StaticFindObject(NULL, ANY_PACKAGE, "DareStudio.Play_Sfx_Gadget_sticky_cam_make_noise[_coop]", 0)`, cached. It is not loaded with StaticLoadObject. If the find fails, the log says `Whistle sound ...: 00000000` and the whistle is silent but still heard by guards.
- Event: exactly the vanilla layout, but +0x08 = Sam's location, +0x14 = Sam's pawn (a player, so the perception resolver 0x7E26AC takes it directly), +0x18 = the local controller.
- Loudness %: the five soldier-class HEAR_WHISTLE rows (`AIM+0x5AC`, index `class*256 + 0x14`, +0x0C) are scaled for this broadcast only and then restored. Civilians (fCitRange) are not scaled.
- Interaction: guards put into search mode by a whistle can trigger ConvictionSmartAI's Alert call (mode 1 for RadioDelay s) if it is installed.
- Expected log: `Whistle sound ...: <non-null>`, then one line per whistle (below).

### Nearest guard only

Only the nearest guard reacts: the broadcast 0x586161 is not called. The mod walks the LevelInfo AI pawn list (`[AIM+0x130]+0xC64/+0xC68`), using the same eligibility as ConvictionSmartAI's scan:
- not a player;
- pawn+0x6A bit0 clear;
- ctrl = pawn+0xA38 with ctrl+0x5D0 == pawn;
- perception ctrl+0x5E8 with a warrior / undercover vtable and +0xA8 bit0 set;
- not IsDead.

It keeps the nearest guard within `row fRange × Loudness + pawn+0x860` (3D distance) and sends the event with `PostEvent(ctrl, ev, 0, 0)`. The flags are `1 | 2` when perception mode +0x568 is 0, as SmartAI does. The rows stay scaled during the send, so a range check inside perception sees the same range. Civilians are no longer told. With no guard in range, only the sound plays.

Log: `Whistle #n ...: nearest guard <pawn> at <dist> (range r, mode m): sent`, or `no guard in range r`.

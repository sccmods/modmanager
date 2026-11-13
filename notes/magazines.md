# Weapon ammo and reloading (ConvictionMagazines)

Source: `mods/Magazines/`.

## Weapon ammo fields (ABasicWeapon, vtable 0xFAD7FC)

| Offset | Meaning |
|---|---|
| +0x7C | owner pawn. Actor +0x64 bit 0x100000 = player pawn; word +0x68 bit 0x4000 = may reload without reserve (NPC side) |
| +0x828 | base magazine capacity (`m_CartridgeCapacity`) |
| +0x82C | rounds in the gun (`m_CurrentCartridgeAmmo`); the CE "Lock Ammo" skips its `dec` at 0x53F94F (the fire path; +0x85C bit 0x200 also skips it) |
| +0x830 | reserve (`m_CurrentSpareAmmo`) |
| +0x854 | bit 0x40 = `m_bUnlimitedAmmo`; bit 0x2000 set by the fire path |
| +0xDA0 / +0xDA4 | upgrade array / count; each upgrade's vtable +0x6B8 can raise capacity (extended magazine) |
| +0xDD8 / +0xDDC | saved magazine / reserve, restored by 0x53C3CB |

## Functions (thiscall, ecx = weapon)

| Address | Slot | What |
|---|---|---|
| 0x53D98D | — | Capacity: max(+0x828, every upgrade's +0x6B8 value) |
| 0x53CEBF | — | Unlimited: +0x854 bit 0x40, or [weapon+0x130]+0xC84 bit 0x10000000 |
| 0x53CEFB | — | Total ammo: magazine + reserve, or 0x7FFFFFFF if unlimited |
| 0x53E528 | — | SetAmmo(total): magazine = min(total, capacity), reserve = the rest |
| **0x53F198** | +0x6E4 | Reload finished: if CanReload, magazine += ReloadAmount(); fires a weapon event. The shotgun's +0x6E4 (0x543470) calls it too |
| **0x53E4E8** | +0x6E8 | ReloadAmount: need = Capacity − magazine. If the owner is a player pawn and the weapon is not unlimited, take need from the reserve (or all of the reserve if less). Returns the rounds added. The only weapon caller is 0x53F198 (call at 0x53F1B1, return 0x53F1B7) |
| 0x54336D | +0x6E8 (AShotgunFireWeapon and its 3 subclasses) | One shell per step: reserve −1, returns 1 |
| **0x53E55B** | +0x6F0 | CanReload: owner set, magazine < Capacity, and (owner +0x68 bit 0x4000 or vtable +0x6FC ≥ 1). The shotgun's +0x6F0 (0x5433CC) calls it directly |

Other `call [eax+0x6E8]` sites (0x4C0F80 AEAIPawn +0x72C, 0x607CE5, 0x62902B … through `[x+0x5D0]`) are slot +0x6E8 of non-weapon classes; 0x534085 is ADoor's (+0x5AC → 0x5342E8).

So the retail reload is a "top-up": the rounds left in the old magazine stay in the gun, which in effect returns them to the reserve.

## Unlimited pistols

The retail `weapontuning.ini` (vanilla UMD) sets `m_bUnlimitedAmmo=true` on every pistol and on `TurretFireWeapon`. A loose `update\weapontuning.ini` override can disable unlimited ammo. With unlimited ammo, ReloadAmount never touches the reserve, and ConvictionMagazines leaves the weapon alone.

## ConvictionMagazines

Both functions start with `E9` jumps to C copies, which run the retail logic for everything else.
- ReloadAmount uses the new rules only when it returns to 0x53F1B7, the owner is a player pawn, the weapon's +0x6E8 is 0x53E4E8 (so not a shotgun), it isn't unlimited, and the session isn't networked (or Coop=1).
- **Discard**: new magazine = min(capacity, reserve), taken from the reserve. The old rounds are lost. It returns new − old, which the caller adds.
- **Keep**: there is a pouch per weapon object (32 slots, LRU). It holds up to 16 part-full magazines, and the rest of the reserve counts as loose / full rounds. A reload takes the fullest of min(capacity, loose) and the best partial. The old magazine goes back into the reserve and, if it's part-full, into the pouch.
  - If the reserve changes outside a reload (stash refill, SetAmmo, checkpoint load), or the capacity changes, the pouch is cleared: the whole reserve counts as full magazines again.
- **RefuseUselessReload**: CanReload also returns 0 when the next magazine would not hold more than the gun does. This stops the reload animation as well, so in Discard mode a reload never loses rounds for nothing.
- The INI is live-reloaded (checked at most once a second, from the hooks). A mode change clears the pouches.
- Log: `scripts\.log\ConvictionMagazines.log`, one line per player reload.

## How to verify

1. The log shows `Hooks installed`.
2. Fire 3 shots from a full 12-round magazine and reload. Discard: the reserve drops by 12 (retail: 3), and the log says `gun 9 -> 12, 9 round(s) dropped`. Keep: the reserve drops by 3, as in retail, but the log lists a partial magazine `[9]`. Retail would let the next reload top up from loose rounds; Keep never does.
3. Press reload with a full gun, or (Discard) with fewer rounds in the reserve than in the gun: nothing happens.
4. Refill at a weapon stash: the reserve fills. Keep: the log says `repacked` on the next reload.
5. Shotgun reloads are unchanged.

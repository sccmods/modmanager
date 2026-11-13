# Guard attachments (ConvictionEnemyUpgrades)

Source: `mods/EnemyUpgrades/`. Weapon upgrade fields and the player apply path: [bench-upgrades.md](bench-upgrades.md).

## Retail

- GiveTo 0x53F53C only touches upgrades for a player owner (`+0x64 & 0x100000`). Guards' guns never get any.
- NPC pawns: `+0x68 & 0x4000` (the damage code tests `& 0x14000`). Player `+0x68 = 0x2018`, NPC corpse `0xE018`.
- 0x53EC45 (thiscall, index, ret 4) spawns `+0xD90[index]` through XLevel (+0x134) vtable +0xA4 and attaches it. It works with any owner. The laser's on-attach (+0x6CC 0x54E27F) switches the beam on when the weapon has an owner.

## What each upgrade does for an NPC

| Upgrade | Overrides | NPC effect |
|---|---|---|
| Suppressor | +0x6CC 0x54E62B → 0x53F076 | IsSilenced 0x53ED04 is owner-independent (fire 0x53F641 calls it) |
| ExtendedMagazine | +0x6B8 capacity, +0x6CC/+0x6D0 | Capacity 0x53D98D; NPC CanReload 0x53E55B compares against it, so fewer reloads |
| LaserSight | +0x6C0 dispersion, +0x6C8, +0x6CC | Beam on; spread only matters to the player (0x53DFBA returns 0 for NPCs) |
| HollowPointAmmo | +0x6B0 damage by ammo type (0x54DF68) | Only through the player damage formula |
| MatchGradeAmmo, Scope2X/4X | +0x6C4 extra shooting / precision range | Range 0x53D9E5 / 0x53DA38: player formula and max-range check 0x53E370 |
| ReflexSight, GunStock | marking slots / dispersion | None (mesh only) |

## Bullet damage 0x53E593 (ebx = weapon)

- 0x53E5CA: `test [owner+0x68], 0x14000; jne 0x53E697`.
- AI shooter (0x53E697): weapon vtable +0x6EC(distance), ftol 0xDB9D20 → `m_NPCBulletDamage*` (weapontuning_npc, per-map `AICustomParameter_Map_*`). No upgrades.
- Otherwise (0x53E5D6): falloff between 0x53D9E5 (shooting range + upgrades) and +0x808, factor `(+0x80C − 1)·t + 1`, times 0x53D8F5 (ammo damage, max over upgrades' +0x6B0) times +0x850. Weapon fields only, nothing player-specific.
- Later in the function the damage type still tests the shooter's AI flag; only the amount differs between the paths.
- Values: player ammo 200 / 250 / 300 (light / medium / strong), hollow point 230 / 280 / 340, buckshot 230 / 510. NPC table 500 close, 240 medium, 150 minimum (pistols 500 / 250 / 100). Player health 1000, NPC 800.

## ConvictionEnemyUpgrades

- GiveTo entry hook (7-byte prologue `53 56 57 8B 7C 24 10` to a trampoline, or chained onto an existing `E9`). After the original, a guard's gun with no attachments gets N of its supported upgrades, in `Order`. A kind's class is matched by the RTTI name of the class default object (+0x1C0).
- N: FirstMission → LastMission over story 01..11 (and C01..C05), OtherMaps elsewhere, +LateBonus at level time ≥ LateAfter. The fraction is a deterministic roll from (map name, guard give index this level). The index resets when level time goes back (new level or checkpoint load).
- PlayerDamage: the jne at 0x53E5D0 is replaced with a jmp to a stub. A guard's gun takes 0x53E5D6, others 0x53E697.
- Map name: session map id → map list (+0x44), or outside networked sessions the last `UMDS\*.umd` opened.
- Co-op: off when networked unless Coop=1. All inputs are sim state (session map, give order, level time).
- The log lists the first 10 gives to owners that are neither players nor guards, to check the AI test.

## How to verify

1. The log shows `Hooks installed` and `Map: 01_Market (from session|file)`.
2. Guards' guns: `guard #N <gun> (t=..): k of n -> LaserSight, ExtendedMagazine`, with the attachments visible on the gun.
3. A guard with a laser shows a beam; a suppressed guard's shots sound suppressed.
4. Damage: compare health lost per hit with PlayerDamage 0 and 1. Up close it should be about half.
5. Take a guard's gun: it keeps his attachments.

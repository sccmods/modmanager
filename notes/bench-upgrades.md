# Weapon upgrades / attachments (ConvictionBenchUpgrades)

Source: `mods/BenchUpgrades/`. History: a first version that skipped the apply call for every give left field pickups bare and upgraded both guns at a stash (0 -> 2, 0 -> 3 attachments), but respawn and checkpoint loadouts came out bare too. The current version keys on the pickup states instead (below).

## Weapon upgrade fields (ABasicWeapon)

| Offset | Meaning |
|---|---|
| +0x7F4 | byte `m_eWeaponType` (WPT_*), passed to the profile lock query |
| +0xD90 / +0xD94 | supported upgrade classes (`m_SupportedUpgrades` in weapontuning.ini) / count |
| +0xDA0 / +0xDA4 | attached upgrade instances, one slot per supported class (null = not attached) / count |

Upgrade class +0x24 (`piVar[9]`) = its class; +0x1C0 → default object, +0x7DC byte = upgrade type (WUT_*).

## Functions (thiscall, ecx = weapon)

| Address | What |
|---|---|
| **0x53ED77** | ApplyProfileUpgrades(pawn, removeLocked), `ret 8`. Profile = 0x5189E4 after 0x558161 on the pawn; profile vtable +0x88(weaponType, upgradeType) != 0 means locked. Unlocked and not attached → 0x53EC45(index). removeLocked=1 also detaches locked ones (+0x6D0, then level destroy) |
| 0x53EC45 | Spawn the upgrade class at index (level vtable +0xA4) → 0x53EC0A attach (stores in +0xDA0, 0x53D6AD mesh attach, upgrade +0x6CC) |
| 0x53E9EC | Reattach existing instances (0x53D6AD each); returns 1 if there were any |
| 0x53D62F / 0x53D672 | find attached instance by class / free slot for class |
| **0x53F53C** | ABasicWeapon::GiveTo, vtable +0x4E4. For a player pawn: `if (!0x53E9EC()) 0x53ED77(owner, 0)` (call at **0x53F5A4**). So every pickup by the player gets the profile's unlocked upgrades unless it already has some |
| 0x53EA44 | vtable +0x4F0: 0x53DC66 (detach + destroy instances whose +0x46C 0x4A46CF "alive" test fails, clear the slot), then reattach |
| **0x5A9CCA** | Player inventory serialize (this = inventory, pawn +0x11F4; inventory +0x2C pawn, +0x48/+0x4C the two guns). Archive +0x14 == 0: loading. On load each gun is the saved object or a fresh spawn of its class, then 0x53ED77(pawn, 0) (call at **0x5AA226**). Only caller: AEPlayerPawn vtable +0x540 (0x575011), call at **0x575078** |
| 0x779EB7 | Stash rack display weapon: 0x53ED77(…, 1) (direct call 0x779EDC), from UEPLArmoryPage |
| 0x77BD83 | Buy an upgrade at the stash: spawns it on the rack weapon and on a carried gun of the same type |

## Weapon stash

- `UUseWeaponStashState` vtable **0x10A8214**: +0x98 0x762FC5 can-enter ("WeaponStash"), **+0xA4 0x763148 begin**, +0xA8 0x7626FB tick (stick), **+0xAC 0x7627F9 end** (`WEAPON_STASH_END`, ends with `jmp [stash+0x4A0]`), +0xBC 0x762BFC input (SelectUp/Down/Left/Right, SelectItem, Upgrade, Equip → stash +0x4C0, PrevPage/NextPage). State +0x5C = player pawn, +0x120 = AEPLWeaponStash (vtable 0x10B1144).
- Armory pages `UEPLArmoryPage` (0x10A9CE4) slot +0x60 0x77C384 handles pending flags (buy upgrade / refresh rack).

## How the player gets guns (from the first version's log)

- Respawns and ConvictionCheckpoints jumps make a new player pawn and give it its loadout through GiveTo (both guns in the same millisecond). The inventory serialize 0x5A9CCA / 0x575078 never ran during a session with about 12 respawns, so checkpoints don't go through it.
- The loadout follows the stash choice: after taking a Desert Eagle, respawns gave Desert Eagle + UMP45.
- Field pickups (one gun at a time) happen in one of two states:
  - `UPickUpState`, vtable **0x10A951C**. Slots: +0x98 0x76729C can-enter ("Pickup"), **+0xA4 0x76788E begin**, **+0xAC 0x767175 end**, +0x144 0x767C53 anim event (→ swap 0x767AF9 / 0x767A9A, or add 0x577861). State +0x130 = target.
  - `UAutoPickUpState`, vtable **0x10A9164**. Slots: **+0xA4 0x766400 begin** (adds the gun itself via 0x5776F1, or takes its ammo), **+0xAC 0x766244 end**.

## ConvictionBenchUpgrades

- Call 0x53F5A4 → Hook_GiveApply: the gun stays bare only when the receiving pawn is in UPickUpState or UAutoPickUpState and not at a stash. "In the state" means between begin and end, or inside either call. A pickup state that never ends times out after 8 s.
- Every other give gets the retail apply: the map-load loadout, a respawn, a checkpoint load or jump, the stash. A respawn makes a new pawn, so an old pickup state never matches it.
- The begin/end of the stash, pickup and auto-pickup states are hooked through their vtable slots. Each open state is keyed by its pointer and its pawn (state +0x5C).
- Stash begin/end: 0x53ED77(pawn, 0) on both carried guns (`UpgradeCarriedGuns=1`).
- An earlier save record (a `.state` file, KeepAfterLoad and hooks at 0x575078 / 0x5AA226) was dropped.
- Confirmed in game: field gives happen inside the pickup state window (`field pickup ... stays bare`).
- A dropped gun can come back with no instances: in game, an SC3000 with 2 attachments was swapped for a UMP45 and picked up again 1 s later, and GiveTo reached the apply (0x53E9EC found none). Which path empties the slots is not pinned down: only 0x53DC66 and 0x53ED77(removeLocked=1) clear them. Retail hides it by applying the profile on every pickup.
- So guns carried with attachments are remembered for the level (pointer + vtable): carried guns at pickup state begin, and every gun after an apply. A remembered gun on a field pickup gets the retail apply (`picked up again`).

## How to verify

1. The log `scripts\.log\ConvictionBenchUpgrades.log` shows `Hooks installed`.
2. Map load, respawn, checkpoint jump: two `given (spawn / load)` lines, and the guns have their attachments.
3. Take a gun off a guard, or walk over one: `field pickup: ... stays bare`.
4. Open a stash: `stash open: slot N ... attachments 0 -> K`.
5. Drop the upgraded gun and pick it up again: it keeps its attachments (`picked up again`, or no line if the instances survived the drop).

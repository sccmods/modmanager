# Death ragdoll and hit impulse (Conviction_game.exe)

Found while making ConvictionRagdoll (`mods/Ragdoll/`). Static analysis only (Ghidra project "full", helpers in `scripts/ragdoll-re/`). Collision and corpse-removal facts are in [corpse-ragdoll-collision.md](corpse-ragdoll-collision.md).

## Ragdoll modes

| Call | Address | Notes |
|---|---|---|
| actor vt +0x184 GetRagdollMode | AActor 0x7EAED1 | |
| actor vt +0x188 SetRagdollMode(int) | AActor 0x7EC83E (`ret 4`); AEAIPawn / AEAICitizenPawn 0x4BF422 (calls +0x184, then 0x7EC83E) | mode 3 also calls vt +0x174 SetPhysics(10); mode 0 on a dead pawn calls vt +0x3CC; a dead pawn going to a mode other than 2 gets anim model +0xB45 = 0 |
| URagdoll +0x110 SetMode(byte) | 0x84DDFC | byte at ragdoll +0x2C; per body 0x84DC28 |

| Mode | Meaning (0x84DC28 / 0x84DDFC) |
|---|---|
| 0 | off |
| 1 | keyframed (motion type 6), follows the animation; alive |
| 2 | powered: dynamic, motors pull toward the animation pose (strengths 1.0 / 0.01) |
| 3 | limp: dynamic, strengths 0.6 / 0.3, body velocities scaled by 0.3 |
| 4 | dynamic |
| 5 | carried (human shield) |

Motor helpers on the ragdoll: 0x84D8E8 `(chan, float time, float target, body (-1 = all), recurse)`, `ret 0x14`, fades a motor channel; 0x84D843 sets it at once; 0x84F446 is a timed variant. `0x84F487` returns 1 while any fade is pending (used by IsRagdollAtRest).

## Death: animation, then limp

- A death clip asks for the ragdoll through the move model: **CSCMoveModel vt 0x10D831C +0x2C = 0x7FF396** `(request 0..3, …)`, pawn at move model +0x14EC, anim model at +0x80. Request 3:
  - already mode 3: motor fade + sync (below), done;
  - anim model +0xB45 set and mode 1 or 2: SetRagdollMode(3);
  - otherwise: SetRagdollMode(2), +0xB45 = 1, **+0xC7E = 1** (`m_bSetPoweredRagdollOnNextTick`).
- **CSCAnimModel vt 0x10DAB54 +0x4C = 0x83CB7D** `thiscall(model, double time, double dt)`, `ret 0x10`, runs per pawn per frame (pawn at +0xC68, ragdoll in `esi`). With +0xB45 and mode 2 the ragdoll follows the clip, weighted by its progress. When +0xC7E is set and the clip progress `(time - start) / (end - start)` reaches 1.0 (0x83CD66), it runs the limp switch at **0x83CD94**:
  `+0xC7E = 0; pawn->SetRagdollMode(3); ragdoll->0x84D8E8(0, 0.1f, 0.2f, -1, 0); pawn->0x7EC085()` (0x7EC085 re-centres the actor on the ragdoll root).
- Writers of +0xC7E: 0x7FF477 (move model, above) and 0x4E7C71 (UEDamageModifier vt 0xF5EFFC +0xE0 = 0x4E7A93, damage reaction state machine: state 3 goes powered 0.05 s after the hit and sets +0xC7E 0.25 s later; state 4 goes limp 0.8 s after that).
- UB_Bsc_Dying (vt 0x101CD7C): +0x3F0 0x642A1C enter, +0x3F4 0x64286F waits for the clip end, then ragdoll 0x84F4FC (motor strength 1.6 on every body) and 0x4D8C54.
- Dead = pawn `+0x68 & 0x8000` (AEAIPawn vt +0x2D0). `+0x64 & 0x200000` is set on living pawns too (the player has 0x300000), so it is not a death flag.

**ConvictionRagdoll InstantRagdoll** wraps +0x4C. For a dead AEAIPawn / AEAICitizenPawn with a ragdoll that is not in mode 3, it runs the 0x83CD94 sequence at once. When +0xB45 is clear or the mode is not 1/2, it does one powered frame first (mode 2, +0xB45 = 1), as 0x7FF396 does. Takedowns are recognised in OnKilled (+0x624, damage type 2) and left alone unless `Takedowns=1`.

## Hit impulse

- Weapon INI load 0x5425DE: ammo `Damage`, `DamageGI`, `Impulse` go to weapon +0x818 / +0x81C / **+0x820**. Weapon damage 0x53E593 passes +0x820 (buckshot: a distance-based value of at least 10) into the damage info built by 0x59E6F0 / 0x59E696 (0x2C bytes, impulse at +0x1C). For pawn targets that info goes to 0x59E82F (the damage event, 100 bytes) and pawn vt +0x5D4; for other actors it goes to vt +0x2C0.
- **AEPawn vt +0x678 = 0x556EF5** (AEAIPawn too) turns a damage reaction record (damage modifier +0xF4) into a hit record and calls **vt +0x67C = 0x556FAD** (`ret 4`; same in AEAIPawn 0xFFDB2C, AEAICitizenPawn 0xFFE284, AESecurityDevicePawn, player 0xFFF134). No direct calls. The hit record:

  | Offset | Field |
  |---|---|
  | +0 | type: 3 = full ragdoll (event kind 3, or pawn already in mode 3), else 2 |
  | +1 | kind (event +0x14); kind 3 raises the cap to 100000 (blast) |
  | +4 | 0.6 |
  | +8 | location |
  | +0x14 | int impulse |
  | +0x18 | bone |
  | +0x1C | direction |
  | +0x28 | flags (bit 0: force the reaction) |

- 0x556FAD: force = impulse × bone factor (1.5 head/torso … 0.2 limbs, table 0x1009D68) × 270, capped at 20000 (100000 for kind 3). It runs the powered flinch (vt +0x18C, per-bone motor fades 0x84F446) unless the pawn is already limp, and pushes the bodies with 0x851837 (one bone) or 0x851064 (all bones). A limp corpse gets 0.3 × the force. With force 0 and flag bit 0 clear it does nothing.

**ConvictionRagdoll NoHitImpulse** hooks +0x67C on AEAIPawn and AEAICitizenPawn and passes a copy of the record with +0x14 = 0. Kind 3 is kept when `KeepExplosions=1`. Whether kind 3 is always a blast is a guess based on the higher cap. The player is not touched.

## Ragdoll physics feel (Havok 4.6.1)

- Havok build strings: `Havok-4.6.1-r1`. Havok's class reflection tables (hkClassMember rows, 20 bytes: name, class, enum, type, subtype, cArraySize, flags, offset u16 at +18) survive in the exe; `scripts/ragdoll-re/t_hkcls.py <member>` dumps them.
  - hkEntity: simulationIsland +0x94, material +0x58, **motion +0xA0** (embedded).
  - hkMotion: type +8, motionState +0x10, **inertiaAndMassInv +0xD0** (w = 1/mass), **linearVelocity +0xE0**, **angularVelocity +0xF0**.
  - hkMotionState: maxLinearVelocity +0xA4, linearDamping +0xAC, angularDamping +0xB0.
  - So on an hkRigidBody: 1/mass +0x17C (getMass 0x94F820 reads motion +0xDC), velocity +0x180 / +0x190 (m/s, rad/s), damping +0x15C / +0x160. Activation: `(island+0x28 >> 2) & 3` (0x93F880).
- Ragdoll bodies: URagdoll +0xA0 = `{hkRigidBody*, ?}` × count +0xA4; +0x150 = skeleton map (bone parents at `[[+0x150]+0x2C]+4`).
- World: created by 0x824F3D (cinfo ctor 0x94F500, world 0x945F30 stored at +0x164, Havok worker threads "Havok::WorkerThread%i"). **Gravity (0, 0, [0x1282360] = -15.0) m/s²**, about 1.5× real gravity. Game units → Havok: × 0.01.
- Ragdoll update from the anim model tick: 0x85056F → 0x84FE2F(dt) drains the timed push queue at ragdoll +0x140 (0x28 per entry: bone, vector, …, duration +0x1C, remaining +0x20), pushing the bone and 0.7× its parent through ragdoll vt **+0xE0 = 0x84E6CB** `(bone, impulse (game units), point or null)` → motion vt +0x44 applyLinearImpulse / +0x48 applyPointImpulse. So touching bodies from the anim tick is as safe as the game's own pushes.

**ConvictionRagdoll `[Physics]`**: for a dead AI / civilian pawn in mode 3, each frame every active body gets `v *= exp(-LinearDrag·dt)`, `ω *= exp(-AngularDrag·dt)` and `v.z += 15·(1 - FallSpeed/100)·dt`. Weight divides a kept hit impulse.

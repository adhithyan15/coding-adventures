# turn-combat2d

Deterministic pure-integer 2D turn-based / ATB combat engine for `coding-adventures` (Tier 0 Rust brick).

## Features

- **Pure Tier 0 Rust**: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero floating-point math (`f32`/`f64`/`libm`), zero panics/unwraps, and `0 B` heap allocation on the hot path.
- **Fixed-capacity `EncounterState`**: Supports up to `MAX_UNITS = 16` combatants, `MAX_STATUSES_PER_UNIT = 8` status effects per combatant, and `MAX_ELEMENTS = 8` elemental affinities, with `PartialEq`/`Eq` defined strictly over live slots.
- **Deterministic ATB Scheduler**: `advance_to_next_turn` and `next_actor` advance Active Time Battle gauges in bounded steps with deterministic tie-breaking (`atb_gauge`, `spd`, `id`, slot index).
- **Integer Combat Resolution**: `resolve_attack` and `resolve_skill` use `checked_*` and `saturating_*` arithmetic with permille (`0..=10_000`) hit, crit, and elemental multipliers.
- **Bounded Status Effects**: `apply_status` and `tick_statuses` handle stacking, duration refreshing, DoT/HoT ticks, and dead-slot compaction.
- **Canonical `GTC1` Snapshot Codec**: `encode_encounter`, `decode_encounter`, `from_snapshot`, and `encounter_digest` provide canonical little-endian binary serialization with trailing SHA-256 integrity verification and atomic destination preservation on decode error.

## Usage

```rust
use turn_combat2d::{
    Combatant, Element, EncounterState, SkillSpec, StatusKind, Team,
    encode_encounter, from_snapshot, encounter_digest,
};

let mut state = EncounterState::new(0x1234_5678_9ABC_DEF0);
let hero = Combatant::new(1, Team::Allies, Element::Physical, 120, 30, 25, 10, 15)?;
let slime = Combatant::new(2, Team::Enemies, Element::Fire, 80, 10, 14, 5, 10)?;
let hero_idx = state.add_combatant(hero)?;
let slime_idx = state.add_combatant(slime)?;

let actor = state.advance_to_next_turn()?;
let outcome = state.resolve_attack(actor, if actor == hero_idx { slime_idx } else { hero_idx })?;
assert!(outcome.target_hp_after <= 120);

let mut buf = [0u8; turn_combat2d::MAX_SNAPSHOT_BYTES];
let len = encode_encounter(&state, &mut buf)?;
let restored = from_snapshot(&buf[..len])?;
assert_eq!(state, restored);
assert_eq!(encounter_digest(&state), encounter_digest(&restored));
# Ok::<(), turn_combat2d::CombatError>(())
```

//! # turn-combat2d
//!
//! Deterministic pure-integer 2D turn-based / Active Time Battle (ATB) combat
//! engine for `coding-adventures` (Tier 0 Rust brick).
//!
//! ## Design Guarantees
//!
//! - **Pure Tier 0 Rust**: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//!   zero floating-point operations (`f32`/`f64`/`libm`), zero panics, and
//!   `0 B` heap allocation on the hot path.
//! - **Fixed-Capacity State**: [`EncounterState`] stores up to [`MAX_UNITS`]
//!   (16) combatants, each with up to [`MAX_STATUSES_PER_UNIT`] (8) active
//!   status effects and [`MAX_ELEMENTS`] (8) elemental resistance multipliers.
//! - **No Dead-Slot Drift**: [`Combatant`] and [`EncounterState`] implement
//!   [`PartialEq`] and [`Eq`] strictly over live units (`0..unit_count`) and
//!   live statuses (`0..status_count`), ignoring inactive backing slots.
//! - **Canonical `GTC1` Snapshot Codec**: [`encode_encounter`],
//!   [`decode_encounter`], [`from_snapshot`], and [`encounter_digest`]
//!   serialize and verify encounter state in canonical little-endian binary
//!   format with a trailing SHA-256 checksum and atomic destination preservation
//!   on decode error.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::sha256;

/// Generated capability witness module (pure computation).
pub mod capabilities;

/// Maximum number of combatants in a single [`EncounterState`].
pub const MAX_UNITS: usize = 16;

/// Maximum number of concurrent status effects on a single [`Combatant`].
pub const MAX_STATUSES_PER_UNIT: usize = 8;

/// Number of elemental affinities supported by the combat engine.
pub const MAX_ELEMENTS: usize = 8;

/// Maximum permille value (`10_000` = `10.0x` multiplier).
pub const MAX_PERMILLE: u32 = 10_000;

/// Neutral permille value (`1_000` = `1.0x` multiplier / 100%).
pub const NEUTRAL_PERMILLE: u16 = 1_000;

/// ATB gauge threshold required for a combatant to become ready to act.
pub const ATB_THRESHOLD: u32 = 1_000;

/// Upper bound on ATB ticks in [`EncounterState::advance_to_next_turn`].
pub const MAX_ATB_STEPS: u32 = 10_000;

/// Canonical binary snapshot magic header (`GTC1`).
pub const SNAPSHOT_MAGIC: [u8; 4] = *b"GTC1";

/// Canonical binary snapshot format version.
pub const SNAPSHOT_VERSION: u8 = 1;

/// Length of the trailing SHA-256 checksum in bytes.
pub const SNAPSHOT_CHECKSUM_LEN: usize = 32;

/// Minimum valid `GTC1` snapshot length in bytes (0 units: 18-byte header + 32-byte SHA-256).
pub const MIN_SNAPSHOT_BYTES: usize = 18 + SNAPSHOT_CHECKSUM_LEN;

/// Maximum valid `GTC1` snapshot length in bytes (16 units with 8 statuses each + 32-byte SHA-256).
pub const MAX_SNAPSHOT_BYTES: usize =
    18 + MAX_UNITS * (55 + MAX_STATUSES_PER_UNIT * 8) + SNAPSHOT_CHECKSUM_LEN;

/// Errors returned by `turn-combat2d` operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatError {
    /// Attempted to exceed [`MAX_UNITS`] in an encounter.
    UnitLimitExceeded,
    /// Attempted to exceed [`MAX_STATUSES_PER_UNIT`] on a combatant.
    StatusLimitExceeded,
    /// Unit index is out of bounds for the current encounter.
    InvalidUnitIndex,
    /// Element discriminant is outside `0..MAX_ELEMENTS`.
    InvalidElement,
    /// Team discriminant is invalid.
    InvalidTeam,
    /// A combatant, skill, or status parameter violates domain invariants.
    InvalidStat,
    /// Operation requires an alive combatant, but the target or actor has 0 HP.
    UnitDefeated,
    /// Caster lacks sufficient MP to execute the requested skill.
    InsufficientMp,
    /// No alive, non-stunned combatant can reach [`ATB_THRESHOLD`] within [`MAX_ATB_STEPS`].
    NoReadyActor,
    /// Caller-supplied output buffer is smaller than the encoded snapshot.
    BufferTooSmall,
    /// Snapshot header does not start with [`SNAPSHOT_MAGIC`] (`GTC1`).
    InvalidSnapshotMagic,
    /// Snapshot length is outside `[MIN_SNAPSHOT_BYTES, MAX_SNAPSHOT_BYTES]` or truncated.
    InvalidSnapshotLength,
    /// Trailing SHA-256 checksum does not match the snapshot payload.
    ChecksumMismatch,
    /// Snapshot payload contains invalid field encodings or trailing garbage.
    CorruptSnapshotData,
    /// Checked integer arithmetic detected an overflow.
    ArithmeticOverflow,
}

impl fmt::Display for CombatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::UnitLimitExceeded => "unit limit exceeded (max 16)",
            Self::StatusLimitExceeded => "status limit exceeded (max 8 per unit)",
            Self::InvalidUnitIndex => "invalid unit index",
            Self::InvalidElement => "invalid element id",
            Self::InvalidTeam => "invalid team id",
            Self::InvalidStat => "invalid stat or permille parameter",
            Self::UnitDefeated => "combatant is defeated (0 HP)",
            Self::InsufficientMp => "insufficient MP",
            Self::NoReadyActor => "no ready actor within bounded ATB steps",
            Self::BufferTooSmall => "output buffer too small for snapshot",
            Self::InvalidSnapshotMagic => "invalid GTC1 snapshot magic",
            Self::InvalidSnapshotLength => "invalid snapshot length",
            Self::ChecksumMismatch => "snapshot SHA-256 checksum mismatch",
            Self::CorruptSnapshotData => "corrupt snapshot payload",
            Self::ArithmeticOverflow => "checked arithmetic overflow",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for CombatError {}

/// Validate that a unit count is within `0..=MAX_UNITS`.
pub const fn validate_unit_count(n: usize) -> Result<bool, CombatError> {
    if n <= MAX_UNITS {
        Ok(true)
    } else {
        Err(CombatError::UnitLimitExceeded)
    }
}

/// Validate that a status count is within `0..=MAX_STATUSES_PER_UNIT`.
pub const fn validate_status_count(n: usize) -> Result<bool, CombatError> {
    if n <= MAX_STATUSES_PER_UNIT {
        Ok(true)
    } else {
        Err(CombatError::StatusLimitExceeded)
    }
}

/// Validate that a raw element id is within `0..MAX_ELEMENTS`.
pub const fn validate_element(e: u8) -> Result<bool, CombatError> {
    if (e as usize) < MAX_ELEMENTS {
        Ok(true)
    } else {
        Err(CombatError::InvalidElement)
    }
}

/// Validate that a permille value is within `0..=MAX_PERMILLE`.
pub const fn validate_permille(p: u32) -> Result<bool, CombatError> {
    if p <= MAX_PERMILLE {
        Ok(true)
    } else {
        Err(CombatError::InvalidStat)
    }
}

/// Validate that `max_hp >= 1` and `hp <= max_hp`.
pub const fn validate_hp(hp: u32, max_hp: u32) -> Result<bool, CombatError> {
    if max_hp >= 1 && hp <= max_hp {
        Ok(true)
    } else {
        Err(CombatError::InvalidStat)
    }
}

/// Validate that a snapshot byte length is within `[MIN_SNAPSHOT_BYTES, MAX_SNAPSHOT_BYTES]`.
pub const fn validate_snapshot_len(n: usize) -> Result<bool, CombatError> {
    if n >= MIN_SNAPSHOT_BYTES && n <= MAX_SNAPSHOT_BYTES {
        Ok(true)
    } else {
        Err(CombatError::InvalidSnapshotLength)
    }
}

/// Combatant faction.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Team {
    /// Player / allied party.
    Allies = 0,
    /// Hostile / enemy party.
    Enemies = 1,
}

impl Team {
    /// Convert a raw byte into a [`Team`].
    pub const fn from_u8(raw: u8) -> Result<Self, CombatError> {
        match raw {
            0 => Ok(Self::Allies),
            1 => Ok(Self::Enemies),
            _ => Err(CombatError::InvalidTeam),
        }
    }

    /// Return the canonical byte representation.
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Elemental affinity for combatants and skills (`0..MAX_ELEMENTS`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element {
    /// Non-elemental physical damage.
    Physical = 0,
    /// Fire element.
    Fire = 1,
    /// Ice element.
    Ice = 2,
    /// Lightning element.
    Lightning = 3,
    /// Earth element.
    Earth = 4,
    /// Wind element.
    Wind = 5,
    /// Light element.
    Light = 6,
    /// Dark element.
    Dark = 7,
}

impl Element {
    /// Convert a raw byte into an [`Element`].
    pub const fn from_u8(raw: u8) -> Result<Self, CombatError> {
        match raw {
            0 => Ok(Self::Physical),
            1 => Ok(Self::Fire),
            2 => Ok(Self::Ice),
            3 => Ok(Self::Lightning),
            4 => Ok(Self::Earth),
            5 => Ok(Self::Wind),
            6 => Ok(Self::Light),
            7 => Ok(Self::Dark),
            _ => Err(CombatError::InvalidElement),
        }
    }

    /// Return the canonical byte / array index (`0..MAX_ELEMENTS`).
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// Bounded status effect categories.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    /// Deals `potency * stacks` damage at tick time.
    Poison = 0,
    /// Deals `potency * stacks` fire-flavored damage at tick time.
    Burn = 1,
    /// Restores `potency * stacks` HP at tick time.
    Regen = 2,
    /// Increases effective speed by 50%.
    Haste = 3,
    /// Decreases effective speed by 50% (clamped to >= 1 if base speed > 0).
    Slow = 4,
    /// Adds `potency` to effective defense.
    Shield = 5,
    /// Prevents the unit from gaining ATB or acting while active.
    Stun = 6,
    /// Increases effective attack by 25% per stack (capped at 4 stacks = +100%).
    AtkUp = 7,
}

impl StatusKind {
    /// Convert a raw byte into a [`StatusKind`].
    pub const fn from_u8(raw: u8) -> Result<Self, CombatError> {
        match raw {
            0 => Ok(Self::Poison),
            1 => Ok(Self::Burn),
            2 => Ok(Self::Regen),
            3 => Ok(Self::Haste),
            4 => Ok(Self::Slow),
            5 => Ok(Self::Shield),
            6 => Ok(Self::Stun),
            7 => Ok(Self::AtkUp),
            _ => Err(CombatError::CorruptSnapshotData),
        }
    }

    /// Return the canonical byte representation.
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// A single active status effect instance on a [`Combatant`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusInstance {
    /// Status category.
    pub kind: StatusKind,
    /// Stack count (`>= 1`).
    pub stacks: u8,
    /// Remaining turns before expiry (`>= 1` while live).
    pub remaining_turns: u16,
    /// Effect potency (damage, healing, or flat defense bonus).
    pub potency: u32,
}

impl StatusInstance {
    const EMPTY: Self = Self {
        kind: StatusKind::Poison,
        stacks: 0,
        remaining_turns: 0,
        potency: 0,
    };
}

/// A single combatant slot in an [`EncounterState`].
#[derive(Debug, Clone, Copy)]
pub struct Combatant {
    /// Unique deterministic identifier (used for tie-breaking).
    pub id: u32,
    /// Faction membership.
    pub team: Team,
    /// Innate elemental affinity.
    pub element: Element,
    /// Current hit points.
    pub hp: u32,
    /// Maximum hit points (`>= 1`).
    pub max_hp: u32,
    /// Current mana points.
    pub mp: u32,
    /// Maximum mana points.
    pub max_mp: u32,
    /// Base attack power.
    pub atk: u32,
    /// Base defense rating.
    pub def: u32,
    /// Base speed rating (ATB gain per step).
    pub spd: u32,
    /// Current ATB gauge progress.
    pub atb_gauge: u32,
    /// Per-element incoming damage multipliers in permille (`0..=10_000`, `1_000` = 1.0x).
    pub element_resists: [u16; MAX_ELEMENTS],
    statuses: [StatusInstance; MAX_STATUSES_PER_UNIT],
    status_count: u8,
}

impl PartialEq for Combatant {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.team == other.team
            && self.element == other.element
            && self.hp == other.hp
            && self.max_hp == other.max_hp
            && self.mp == other.mp
            && self.max_mp == other.max_mp
            && self.atk == other.atk
            && self.def == other.def
            && self.spd == other.spd
            && self.atb_gauge == other.atb_gauge
            && self.element_resists == other.element_resists
            && self.status_count == other.status_count
            && self.statuses() == other.statuses()
    }
}

impl Eq for Combatant {}

impl Combatant {
    const EMPTY: Self = Self {
        id: 0,
        team: Team::Allies,
        element: Element::Physical,
        hp: 0,
        max_hp: 1,
        mp: 0,
        max_mp: 0,
        atk: 0,
        def: 0,
        spd: 0,
        atb_gauge: 0,
        element_resists: [NEUTRAL_PERMILLE; MAX_ELEMENTS],
        statuses: [StatusInstance::EMPTY; MAX_STATUSES_PER_UNIT],
        status_count: 0,
    };

    /// Construct a new [`Combatant`] with full HP/MP and neutral (`1_000`) elemental multipliers.
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        id: u32,
        team: Team,
        element: Element,
        max_hp: u32,
        max_mp: u32,
        atk: u32,
        def: u32,
        spd: u32,
    ) -> Result<Self, CombatError> {
        if max_hp == 0 {
            return Err(CombatError::InvalidStat);
        }
        Ok(Self {
            id,
            team,
            element,
            hp: max_hp,
            max_hp,
            mp: max_mp,
            max_mp,
            atk,
            def,
            spd,
            atb_gauge: 0,
            element_resists: [NEUTRAL_PERMILLE; MAX_ELEMENTS],
            statuses: [StatusInstance::EMPTY; MAX_STATUSES_PER_UNIT],
            status_count: 0,
        })
    }

    /// Returns `true` if the combatant has `hp > 0`.
    pub const fn is_alive(&self) -> bool {
        self.hp > 0
    }

    /// Returns the slice of active status effects (`0..status_count`).
    pub fn statuses(&self) -> &[StatusInstance] {
        let len = (self.status_count as usize).min(MAX_STATUSES_PER_UNIT);
        &self.statuses[..len]
    }

    /// Returns the number of active status effects.
    pub const fn status_count(&self) -> usize {
        self.status_count as usize
    }

    /// Returns `true` if the combatant currently has an active status of `kind`.
    pub fn has_status(&self, kind: StatusKind) -> bool {
        self.statuses().iter().any(|s| s.kind == kind)
    }

    /// Set the incoming damage multiplier for `element` in permille (`0..=10_000`).
    pub fn set_element_resist(
        &mut self,
        element: Element,
        permille: u16,
    ) -> Result<(), CombatError> {
        validate_permille(permille as u32)?;
        if let Some(slot) = self.element_resists.get_mut(element.index()) {
            *slot = permille;
            Ok(())
        } else {
            Err(CombatError::InvalidElement)
        }
    }

    /// Effective speed accounting for `Haste` (+50%) and `Slow` (-50%).
    pub fn effective_spd(&self) -> u32 {
        let mut spd = self.spd as u64;
        if self.has_status(StatusKind::Haste) {
            spd = spd.saturating_mul(3) / 2;
        }
        if self.has_status(StatusKind::Slow) {
            spd /= 2;
            if self.spd > 0 && spd == 0 {
                spd = 1;
            }
        }
        if spd > u32::MAX as u64 {
            u32::MAX
        } else {
            spd as u32
        }
    }

    /// Effective attack accounting for `AtkUp` (+25% per stack, capped at 4 stacks = +100%).
    pub fn effective_atk(&self) -> u32 {
        let mut atk = self.atk as u64;
        for st in self.statuses() {
            if st.kind == StatusKind::AtkUp {
                let capped_stacks = (st.stacks as u64).min(4);
                let mult = 4u64.saturating_add(capped_stacks);
                atk = atk.saturating_mul(mult) / 4;
            }
        }
        if atk > u32::MAX as u64 {
            u32::MAX
        } else {
            atk as u32
        }
    }

    /// Effective defense accounting for `Shield` (+potency).
    pub fn effective_def(&self) -> u32 {
        let mut def = self.def;
        for st in self.statuses() {
            if st.kind == StatusKind::Shield {
                def = def.saturating_add(st.potency);
            }
        }
        def
    }
}

/// Skill parameters for [`EncounterState::resolve_skill`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillSpec {
    /// MP consumed when the skill is cast.
    pub mp_cost: u32,
    /// Power multiplier in permille (`0..=10_000`, `1_000` = 1.0x ATK).
    pub power_permille: u32,
    /// Hit chance in permille (`0..=10_000`, `>= 1_000` = guaranteed hit).
    pub hit_permille: u16,
    /// Critical hit chance in permille (`0..=10_000`, `>= 1_000` = guaranteed crit).
    pub crit_permille: u16,
    /// Elemental affinity of the skill.
    pub element: Element,
    /// If `true`, restores HP instead of dealing damage.
    pub is_heal: bool,
}

impl SkillSpec {
    /// Construct and validate a [`SkillSpec`].
    pub const fn new(
        mp_cost: u32,
        power_permille: u32,
        hit_permille: u16,
        crit_permille: u16,
        element: Element,
        is_heal: bool,
    ) -> Result<Self, CombatError> {
        if power_permille > MAX_PERMILLE
            || (hit_permille as u32) > MAX_PERMILLE
            || (crit_permille as u32) > MAX_PERMILLE
        {
            return Err(CombatError::InvalidStat);
        }
        Ok(Self {
            mp_cost,
            power_permille,
            hit_permille,
            crit_permille,
            element,
            is_heal,
        })
    }
}

/// Outcome of resolving an attack or skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionOutcome {
    /// Whether the action connected.
    pub hit: bool,
    /// Whether the action scored a critical hit (1.5x).
    pub crit: bool,
    /// Final damage dealt or HP restored.
    pub amount: u32,
    /// Target's HP after resolution.
    pub target_hp_after: u32,
    /// Whether the target's HP reached `0`.
    pub target_defeated: bool,
}

/// Summary of ticking all status effects on a single combatant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusTickReport {
    /// Total DoT damage taken during this tick.
    pub damage_taken: u32,
    /// Total HoT healing applied during this tick.
    pub healing_done: u32,
    /// Number of status effects that expired and were removed.
    pub expired_count: u8,
    /// Whether the unit was defeated by DoT damage.
    pub defeated: bool,
}

/// Fixed-capacity deterministic turn-based / ATB encounter state.
#[derive(Debug, Clone, Copy)]
pub struct EncounterState {
    units: [Combatant; MAX_UNITS],
    unit_count: u8,
    turn_count: u32,
    rng_state: u64,
}

impl PartialEq for EncounterState {
    fn eq(&self, other: &Self) -> bool {
        self.unit_count == other.unit_count
            && self.turn_count == other.turn_count
            && self.rng_state == other.rng_state
            && self.units() == other.units()
    }
}

impl Eq for EncounterState {}

impl EncounterState {
    /// Create an empty [`EncounterState`] seeded with `rng_seed`.
    pub const fn new(rng_seed: u64) -> Self {
        Self {
            units: [Combatant::EMPTY; MAX_UNITS],
            unit_count: 0,
            turn_count: 0,
            rng_state: rng_seed,
        }
    }

    /// Add a [`Combatant`] to the encounter and return its slot index.
    pub fn add_combatant(&mut self, unit: Combatant) -> Result<usize, CombatError> {
        let idx = self.unit_count as usize;
        if idx >= MAX_UNITS {
            return Err(CombatError::UnitLimitExceeded);
        }
        validate_hp(unit.hp, unit.max_hp)?;
        if unit.mp > unit.max_mp {
            return Err(CombatError::InvalidStat);
        }
        for &r in &unit.element_resists {
            validate_permille(r as u32)?;
        }
        validate_status_count(unit.status_count())?;
        if let Some(slot) = self.units.get_mut(idx) {
            *slot = unit;
            self.unit_count = self.unit_count.saturating_add(1);
            Ok(idx)
        } else {
            Err(CombatError::UnitLimitExceeded)
        }
    }

    /// Return the number of live combatant slots (`0..=MAX_UNITS`).
    pub const fn unit_count(&self) -> usize {
        self.unit_count as usize
    }

    /// Return the slice of live combatants (`0..unit_count`).
    pub fn units(&self) -> &[Combatant] {
        let len = (self.unit_count as usize).min(MAX_UNITS);
        &self.units[..len]
    }

    /// Borrow a combatant by slot index.
    pub fn unit(&self, idx: usize) -> Result<&Combatant, CombatError> {
        if idx >= self.unit_count() {
            return Err(CombatError::InvalidUnitIndex);
        }
        self.units.get(idx).ok_or(CombatError::InvalidUnitIndex)
    }

    /// Mutably borrow a combatant by slot index.
    pub fn unit_mut(&mut self, idx: usize) -> Result<&mut Combatant, CombatError> {
        if idx >= self.unit_count() {
            return Err(CombatError::InvalidUnitIndex);
        }
        self.units.get_mut(idx).ok_or(CombatError::InvalidUnitIndex)
    }

    /// Return the number of resolved turns.
    pub const fn turn_count(&self) -> u32 {
        self.turn_count
    }

    /// Return the current deterministic PRNG state.
    pub const fn rng_state(&self) -> u64 {
        self.rng_state
    }

    /// Select the next ready actor (`atb_gauge >= ATB_THRESHOLD`, alive, not stunned).
    ///
    /// Ties are broken deterministically by:
    /// 1. Highest `atb_gauge`
    /// 2. Highest `effective_spd()`
    /// 3. Lowest `Combatant::id`
    /// 4. Lowest slot index
    pub fn next_actor(&self) -> Option<usize> {
        let mut best: Option<(usize, u32, u32, u32)> = None;
        for (idx, u) in self.units().iter().enumerate() {
            if !u.is_alive() || u.has_status(StatusKind::Stun) || u.atb_gauge < ATB_THRESHOLD {
                continue;
            }
            let spd = u.effective_spd();
            let take = match best {
                None => true,
                Some((best_idx, best_atb, best_spd, best_id)) => {
                    if u.atb_gauge != best_atb {
                        u.atb_gauge > best_atb
                    } else if spd != best_spd {
                        spd > best_spd
                    } else if u.id != best_id {
                        u.id < best_id
                    } else {
                        idx < best_idx
                    }
                }
            };
            if take {
                best = Some((idx, u.atb_gauge, spd, u.id));
            }
        }
        best.map(|(idx, _, _, _)| idx)
    }

    /// Advance ATB gauges in bounded steps until a combatant is ready to act.
    ///
    /// Returns [`CombatError::NoReadyActor`] if no alive, non-stunned unit reaches
    /// [`ATB_THRESHOLD`] within [`MAX_ATB_STEPS`].
    pub fn advance_to_next_turn(&mut self) -> Result<usize, CombatError> {
        for _step in 0..MAX_ATB_STEPS {
            if let Some(idx) = self.next_actor() {
                return Ok(idx);
            }
            let count = self.unit_count();
            let mut any_progressed = false;
            for idx in 0..count {
                if let Some(u) = self.units.get_mut(idx) {
                    if u.is_alive() && !u.has_status(StatusKind::Stun) {
                        let spd = u.effective_spd();
                        if spd > 0 {
                            u.atb_gauge = u.atb_gauge.saturating_add(spd);
                            any_progressed = true;
                        }
                    }
                }
            }
            if !any_progressed {
                return Err(CombatError::NoReadyActor);
            }
        }
        Err(CombatError::NoReadyActor)
    }

    /// Resolve a basic physical attack (`1_000` power, `950` hit, `100` crit, `0` MP).
    pub fn resolve_attack(
        &mut self,
        attacker_idx: usize,
        target_idx: usize,
    ) -> Result<ActionOutcome, CombatError> {
        let basic = SkillSpec {
            mp_cost: 0,
            power_permille: 1_000,
            hit_permille: 950,
            crit_permille: 100,
            element: Element::Physical,
            is_heal: false,
        };
        self.resolve_skill(attacker_idx, target_idx, &basic)
    }

    /// Resolve a skill cast from `caster_idx` onto `target_idx`.
    ///
    /// Uses pure-integer widening (`u128`) and saturating/checked arithmetic so
    /// extreme `u32::MAX` stats never overflow or divide by zero.
    pub fn resolve_skill(
        &mut self,
        caster_idx: usize,
        target_idx: usize,
        skill: &SkillSpec,
    ) -> Result<ActionOutcome, CombatError> {
        validate_permille(skill.power_permille)?;
        validate_permille(skill.hit_permille as u32)?;
        validate_permille(skill.crit_permille as u32)?;

        let count = self.unit_count();
        if caster_idx >= count || target_idx >= count {
            return Err(CombatError::InvalidUnitIndex);
        }

        let (caster_alive, caster_mp, caster_atk) = {
            let caster = self.unit(caster_idx)?;
            (caster.is_alive(), caster.mp, caster.effective_atk())
        };
        if !caster_alive {
            return Err(CombatError::UnitDefeated);
        }
        if caster_mp < skill.mp_cost {
            return Err(CombatError::InsufficientMp);
        }

        let (target_alive, target_hp, target_max_hp, target_def, elem_mult) = {
            let target = self.unit(target_idx)?;
            let mult = target
                .element_resists
                .get(skill.element.index())
                .copied()
                .ok_or(CombatError::InvalidElement)?;
            (
                target.is_alive(),
                target.hp,
                target.max_hp,
                target.effective_def(),
                mult,
            )
        };
        if !target_alive {
            return Err(CombatError::UnitDefeated);
        }

        // Deduct MP and consume ATB gauge from caster.
        if let Some(caster) = self.units.get_mut(caster_idx) {
            caster.mp = caster
                .mp
                .checked_sub(skill.mp_cost)
                .ok_or(CombatError::InsufficientMp)?;
            caster.atb_gauge = caster.atb_gauge.saturating_sub(ATB_THRESHOLD);
        }
        self.turn_count = self.turn_count.saturating_add(1);

        let hit_roll = self.roll_permille_1000();
        let hit = if skill.hit_permille == 0 {
            false
        } else if skill.hit_permille >= 1_000 {
            true
        } else {
            hit_roll < skill.hit_permille
        };

        if !hit {
            return Ok(ActionOutcome {
                hit: false,
                crit: false,
                amount: 0,
                target_hp_after: target_hp,
                target_defeated: false,
            });
        }

        let crit_roll = self.roll_permille_1000();
        let crit = if skill.crit_permille == 0 {
            false
        } else if skill.crit_permille >= 1_000 {
            true
        } else {
            crit_roll < skill.crit_permille
        };

        let raw: u128 =
            (caster_atk as u128).saturating_mul(skill.power_permille as u128) / 1_000u128;
        let crit_adjusted: u128 = if crit {
            raw.saturating_mul(1_500u128) / 1_000u128
        } else {
            raw
        };

        let amount_u128: u128 = if skill.is_heal {
            crit_adjusted
        } else {
            let denom: u128 = 100u128.saturating_add(target_def as u128);
            let mitigated = crit_adjusted.saturating_mul(100u128) / denom;
            let elem_scaled = mitigated.saturating_mul(elem_mult as u128) / 1_000u128;
            if elem_mult > 0 && caster_atk > 0 && skill.power_permille > 0 && elem_scaled == 0 {
                1
            } else {
                elem_scaled
            }
        };

        let amount = if amount_u128 > u32::MAX as u128 {
            u32::MAX
        } else {
            amount_u128 as u32
        };

        let new_hp = if skill.is_heal {
            target_hp.saturating_add(amount).min(target_max_hp)
        } else {
            target_hp.saturating_sub(amount)
        };

        if let Some(target) = self.units.get_mut(target_idx) {
            target.hp = new_hp;
        }

        Ok(ActionOutcome {
            hit: true,
            crit,
            amount,
            target_hp_after: new_hp,
            target_defeated: new_hp == 0,
        })
    }

    /// Apply or stack/refresh a status effect on `target_idx`.
    pub fn apply_status(
        &mut self,
        target_idx: usize,
        kind: StatusKind,
        potency: u32,
        duration_turns: u16,
    ) -> Result<(), CombatError> {
        if duration_turns == 0 {
            return Err(CombatError::InvalidStat);
        }
        let unit = self.unit_mut(target_idx)?;
        if !unit.is_alive() {
            return Err(CombatError::UnitDefeated);
        }
        let count = unit.status_count as usize;
        for i in 0..count {
            if let Some(existing) = unit.statuses.get_mut(i) {
                if existing.kind == kind {
                    existing.stacks = existing.stacks.saturating_add(1);
                    if duration_turns > existing.remaining_turns {
                        existing.remaining_turns = duration_turns;
                    }
                    if potency > existing.potency {
                        existing.potency = potency;
                    }
                    return Ok(());
                }
            }
        }
        if count >= MAX_STATUSES_PER_UNIT {
            return Err(CombatError::StatusLimitExceeded);
        }
        if let Some(slot) = unit.statuses.get_mut(count) {
            *slot = StatusInstance {
                kind,
                stacks: 1,
                remaining_turns: duration_turns,
                potency,
            };
            unit.status_count = unit.status_count.saturating_add(1);
            Ok(())
        } else {
            Err(CombatError::StatusLimitExceeded)
        }
    }

    /// Tick all active status effects on `unit_idx`, applying DoT/HoT and compacting expired slots.
    pub fn tick_statuses(&mut self, unit_idx: usize) -> Result<StatusTickReport, CombatError> {
        let unit = self.unit_mut(unit_idx)?;
        if !unit.is_alive() {
            return Err(CombatError::UnitDefeated);
        }

        let mut damage_taken: u32 = 0;
        let mut healing_done: u32 = 0;
        let mut expired_count: u8 = 0;

        let count = (unit.status_count as usize).min(MAX_STATUSES_PER_UNIT);
        for i in 0..count {
            if let Some(st) = unit.statuses.get_mut(i) {
                let total_potency = st.potency.saturating_mul(st.stacks as u32);
                match st.kind {
                    StatusKind::Poison | StatusKind::Burn => {
                        let applied = unit.hp.min(total_potency);
                        unit.hp = unit.hp.saturating_sub(total_potency);
                        damage_taken = damage_taken.saturating_add(applied);
                    }
                    StatusKind::Regen => {
                        if unit.hp > 0 {
                            let before = unit.hp;
                            unit.hp = unit.hp.saturating_add(total_potency).min(unit.max_hp);
                            healing_done =
                                healing_done.saturating_add(unit.hp.saturating_sub(before));
                        }
                    }
                    StatusKind::Haste
                    | StatusKind::Slow
                    | StatusKind::Shield
                    | StatusKind::Stun
                    | StatusKind::AtkUp => {}
                }
                st.remaining_turns = st.remaining_turns.saturating_sub(1);
            }
        }

        // Compact expired statuses so dead slots never linger in the live slice.
        let mut write_idx: usize = 0;
        for read_idx in 0..count {
            if let Some(st) = unit.statuses.get(read_idx).copied() {
                if st.remaining_turns > 0 {
                    if let Some(dst) = unit.statuses.get_mut(write_idx) {
                        *dst = st;
                    }
                    write_idx = write_idx.saturating_add(1);
                } else {
                    expired_count = expired_count.saturating_add(1);
                }
            }
        }
        for clear_idx in write_idx..MAX_STATUSES_PER_UNIT {
            if let Some(dst) = unit.statuses.get_mut(clear_idx) {
                *dst = StatusInstance::EMPTY;
            }
        }
        unit.status_count = write_idx as u8;

        Ok(StatusTickReport {
            damage_taken,
            healing_done,
            expired_count,
            defeated: !unit.is_alive(),
        })
    }

    /// Returns `Some(winning_team)` if only one team has alive combatants, or `None` otherwise.
    pub fn is_encounter_over(&self) -> Option<Team> {
        let mut allies_alive = false;
        let mut enemies_alive = false;
        for u in self.units() {
            if u.is_alive() {
                match u.team {
                    Team::Allies => allies_alive = true,
                    Team::Enemies => enemies_alive = true,
                }
            }
        }
        match (allies_alive, enemies_alive) {
            (true, false) => Some(Team::Allies),
            (false, true) => Some(Team::Enemies),
            _ => None,
        }
    }

    fn roll_permille_1000(&mut self) -> u16 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z % 1_000) as u16
    }
}

struct ByteWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> ByteWriter<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn write_bytes(&mut self, data: &[u8]) -> Result<(), CombatError> {
        let end = self
            .pos
            .checked_add(data.len())
            .ok_or(CombatError::ArithmeticOverflow)?;
        let dst = self
            .buf
            .get_mut(self.pos..end)
            .ok_or(CombatError::BufferTooSmall)?;
        dst.copy_from_slice(data);
        self.pos = end;
        Ok(())
    }

    fn write_u8(&mut self, v: u8) -> Result<(), CombatError> {
        self.write_bytes(&[v])
    }

    fn write_u16(&mut self, v: u16) -> Result<(), CombatError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u32(&mut self, v: u32) -> Result<(), CombatError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u64(&mut self, v: u64) -> Result<(), CombatError> {
        self.write_bytes(&v.to_le_bytes())
    }
}

struct ByteReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn read_u8(&mut self) -> Result<u8, CombatError> {
        let v = self
            .buf
            .get(self.pos)
            .copied()
            .ok_or(CombatError::InvalidSnapshotLength)?;
        self.pos = self.pos.saturating_add(1);
        Ok(v)
    }

    fn read_u16(&mut self) -> Result<u16, CombatError> {
        let end = self
            .pos
            .checked_add(2)
            .ok_or(CombatError::InvalidSnapshotLength)?;
        let slice = self
            .buf
            .get(self.pos..end)
            .ok_or(CombatError::InvalidSnapshotLength)?;
        self.pos = end;
        let b0 = slice
            .first()
            .copied()
            .ok_or(CombatError::InvalidSnapshotLength)?;
        let b1 = slice
            .get(1)
            .copied()
            .ok_or(CombatError::InvalidSnapshotLength)?;
        Ok(u16::from_le_bytes([b0, b1]))
    }

    fn read_u32(&mut self) -> Result<u32, CombatError> {
        let end = self
            .pos
            .checked_add(4)
            .ok_or(CombatError::InvalidSnapshotLength)?;
        let slice = self
            .buf
            .get(self.pos..end)
            .ok_or(CombatError::InvalidSnapshotLength)?;
        self.pos = end;
        let b0 = slice
            .first()
            .copied()
            .ok_or(CombatError::InvalidSnapshotLength)?;
        let b1 = slice
            .get(1)
            .copied()
            .ok_or(CombatError::InvalidSnapshotLength)?;
        let b2 = slice
            .get(2)
            .copied()
            .ok_or(CombatError::InvalidSnapshotLength)?;
        let b3 = slice
            .get(3)
            .copied()
            .ok_or(CombatError::InvalidSnapshotLength)?;
        Ok(u32::from_le_bytes([b0, b1, b2, b3]))
    }

    fn read_u64(&mut self) -> Result<u64, CombatError> {
        let end = self
            .pos
            .checked_add(8)
            .ok_or(CombatError::InvalidSnapshotLength)?;
        let slice = self
            .buf
            .get(self.pos..end)
            .ok_or(CombatError::InvalidSnapshotLength)?;
        self.pos = end;
        let mut arr = [0u8; 8];
        for (dst, &src) in arr.iter_mut().zip(slice.iter()) {
            *dst = src;
        }
        Ok(u64::from_le_bytes(arr))
    }
}

/// Encode `state` into canonical little-endian `GTC1` binary format with a trailing SHA-256 checksum.
///
/// Performs `0 B` heap allocation by writing directly into `out`.
pub fn encode_encounter(state: &EncounterState, out: &mut [u8]) -> Result<usize, CombatError> {
    validate_unit_count(state.unit_count())?;
    let mut w = ByteWriter::new(out);
    w.write_bytes(&SNAPSHOT_MAGIC)?;
    w.write_u8(SNAPSHOT_VERSION)?;
    w.write_u32(state.turn_count)?;
    w.write_u64(state.rng_state)?;
    w.write_u8(state.unit_count)?;

    for u in state.units() {
        validate_hp(u.hp, u.max_hp)?;
        if u.mp > u.max_mp {
            return Err(CombatError::InvalidStat);
        }
        validate_status_count(u.status_count())?;

        w.write_u32(u.id)?;
        w.write_u8(u.team.as_u8())?;
        w.write_u8(u.element.index() as u8)?;
        w.write_u32(u.hp)?;
        w.write_u32(u.max_hp)?;
        w.write_u32(u.mp)?;
        w.write_u32(u.max_mp)?;
        w.write_u32(u.atk)?;
        w.write_u32(u.def)?;
        w.write_u32(u.spd)?;
        w.write_u32(u.atb_gauge)?;
        for &r in &u.element_resists {
            validate_permille(r as u32)?;
            w.write_u16(r)?;
        }
        w.write_u8(u.status_count)?;
        for st in u.statuses() {
            w.write_u8(st.kind.as_u8())?;
            w.write_u8(st.stacks)?;
            w.write_u16(st.remaining_turns)?;
            w.write_u32(st.potency)?;
        }
    }

    let payload_len = w.pos;
    let total_len = payload_len
        .checked_add(SNAPSHOT_CHECKSUM_LEN)
        .ok_or(CombatError::ArithmeticOverflow)?;
    let digest = {
        let payload = w
            .buf
            .get(..payload_len)
            .ok_or(CombatError::BufferTooSmall)?;
        sha256(payload)
    };
    w.write_bytes(&digest)?;
    Ok(total_len)
}

/// Decode a canonical `GTC1` snapshot into `out`, preserving `out` atomically on any error.
pub fn decode_encounter(bytes: &[u8], out: &mut EncounterState) -> Result<(), CombatError> {
    validate_snapshot_len(bytes.len())?;

    let magic = bytes.get(0..4).ok_or(CombatError::InvalidSnapshotLength)?;
    if magic != SNAPSHOT_MAGIC {
        return Err(CombatError::InvalidSnapshotMagic);
    }

    let payload_len = bytes
        .len()
        .checked_sub(SNAPSHOT_CHECKSUM_LEN)
        .ok_or(CombatError::InvalidSnapshotLength)?;
    let payload = bytes
        .get(..payload_len)
        .ok_or(CombatError::InvalidSnapshotLength)?;
    let checksum = bytes
        .get(payload_len..)
        .ok_or(CombatError::InvalidSnapshotLength)?;

    let expected = sha256(payload);
    let mut diff: u8 = 0;
    for (&a, &b) in expected.iter().zip(checksum.iter()) {
        diff |= a ^ b;
    }
    if diff != 0 {
        return Err(CombatError::ChecksumMismatch);
    }

    let mut r = ByteReader::new(payload);
    // Skip magic (already verified).
    r.pos = 4;
    let version = r.read_u8()?;
    if version != SNAPSHOT_VERSION {
        return Err(CombatError::CorruptSnapshotData);
    }
    let turn_count = r.read_u32()?;
    let rng_state = r.read_u64()?;
    let unit_count = r.read_u8()?;
    validate_unit_count(unit_count as usize)?;

    let mut parsed = EncounterState::new(rng_state);
    parsed.turn_count = turn_count;

    for _ in 0..(unit_count as usize) {
        let id = r.read_u32()?;
        let team = Team::from_u8(r.read_u8()?)?;
        let element = Element::from_u8(r.read_u8()?)?;
        let hp = r.read_u32()?;
        let max_hp = r.read_u32()?;
        validate_hp(hp, max_hp)?;
        let mp = r.read_u32()?;
        let max_mp = r.read_u32()?;
        if mp > max_mp {
            return Err(CombatError::InvalidStat);
        }
        let atk = r.read_u32()?;
        let def = r.read_u32()?;
        let spd = r.read_u32()?;
        let atb_gauge = r.read_u32()?;

        let mut unit = Combatant::new(id, team, element, max_hp, max_mp, atk, def, spd)?;
        unit.hp = hp;
        unit.mp = mp;
        unit.atb_gauge = atb_gauge;

        for elem_idx in 0..MAX_ELEMENTS {
            let permille = r.read_u16()?;
            validate_permille(permille as u32)?;
            if let Some(slot) = unit.element_resists.get_mut(elem_idx) {
                *slot = permille;
            }
        }

        let status_count = r.read_u8()?;
        validate_status_count(status_count as usize)?;
        for s_idx in 0..(status_count as usize) {
            let kind = StatusKind::from_u8(r.read_u8()?)?;
            let stacks = r.read_u8()?;
            let remaining_turns = r.read_u16()?;
            let potency = r.read_u32()?;
            if stacks == 0 || remaining_turns == 0 {
                return Err(CombatError::CorruptSnapshotData);
            }
            if let Some(slot) = unit.statuses.get_mut(s_idx) {
                *slot = StatusInstance {
                    kind,
                    stacks,
                    remaining_turns,
                    potency,
                };
            }
        }
        unit.status_count = status_count;
        parsed.add_combatant(unit)?;
    }

    if r.pos != payload.len() {
        return Err(CombatError::CorruptSnapshotData);
    }

    *out = parsed;
    Ok(())
}

/// Construct a fresh [`EncounterState`] from a canonical `GTC1` snapshot.
pub fn from_snapshot(bytes: &[u8]) -> Result<EncounterState, CombatError> {
    let mut state = EncounterState::new(0);
    decode_encounter(bytes, &mut state)?;
    Ok(state)
}

/// Compute the deterministic SHA-256 digest of an [`EncounterState`] over its canonical `GTC1` encoding.
///
/// Performs `0 B` heap allocation using a bounded stack buffer.
pub fn encounter_digest(state: &EncounterState) -> [u8; 32] {
    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
    match encode_encounter(state, &mut buf) {
        Ok(len) => match buf.get(..len) {
            Some(slice) => sha256(slice),
            None => [0u8; 32],
        },
        Err(_) => [0u8; 32],
    }
}

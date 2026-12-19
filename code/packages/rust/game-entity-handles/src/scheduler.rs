//! Fixed-capacity, deterministic, canonical-order tick scheduler (`GBL-053`).
//!
//! Systems are registered with `(system_id, stage, priority, interval_ticks, phase_ticks)`
//! and kept strictly sorted by `(stage, priority, system_id)` with zero hash-map
//! iteration nondeterminism. [`TickScheduler::plan_tick`] is completely pure and
//! performs zero heap allocations.

use crate::{
    validate_system_capacity, validate_system_due, validate_system_interval, EntityError,
    MAX_SYSTEMS,
};

/// Registration descriptor for a deterministic simulation system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemSpec {
    /// Unique system identifier (`u32`).
    pub system_id: u32,
    /// Coarse execution stage (`u16`, ascending).
    pub stage: u16,
    /// Intra-stage priority (`i16`, ascending).
    pub priority: i16,
    /// Execution cadence in ticks (`>= 1`; `0` is rejected with [`EntityError::InvalidInterval`]).
    pub interval_ticks: u32,
    /// Starting tick offset before cadence begins (`0..=u32::MAX`).
    pub phase_ticks: u32,
}

impl SystemSpec {
    /// Creates a validated system descriptor, rejecting `interval_ticks == 0`.
    pub const fn new(
        system_id: u32,
        stage: u16,
        priority: i16,
        interval_ticks: u32,
        phase_ticks: u32,
    ) -> Result<Self, EntityError> {
        if interval_ticks == 0 {
            return Err(EntityError::InvalidInterval);
        }
        Ok(Self {
            system_id,
            stage,
            priority,
            interval_ticks,
            phase_ticks,
        })
    }

    const fn canonical_key(self) -> (u16, i16, u32) {
        (self.stage, self.priority, self.system_id)
    }
}

/// Pure, bounded, deterministic tick-order system scheduler (`<= MAX_SYSTEMS`).
///
/// Pre-allocates its internal array once at construction time so `register`
/// (up to `capacity`) and `plan_tick` perform **zero** heap allocations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickScheduler {
    capacity: usize,
    systems: Vec<SystemSpec>,
}

impl Default for TickScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl TickScheduler {
    /// Creates a scheduler pre-allocated to [`MAX_SYSTEMS`] (`256`).
    pub fn new() -> Self {
        Self {
            capacity: MAX_SYSTEMS,
            systems: Vec::with_capacity(MAX_SYSTEMS),
        }
    }

    /// Creates a scheduler with fixed `capacity <= MAX_SYSTEMS` (`256`).
    pub fn with_capacity(capacity: usize) -> Result<Self, EntityError> {
        validate_system_capacity(capacity)?;
        Ok(Self {
            capacity,
            systems: Vec::with_capacity(capacity),
        })
    }

    /// Registers a system descriptor in canonical `(stage, priority, system_id)` order.
    ///
    /// Atomic: validates `interval_ticks >= 1`, remaining capacity, and `system_id`
    /// uniqueness before modifying the schedule.
    pub fn register(&mut self, spec: SystemSpec) -> Result<(), EntityError> {
        let _ = validate_system_interval(spec.interval_ticks)?;
        if self.systems.len() >= self.capacity {
            return Err(EntityError::CapacityExceeded);
        }
        if self.systems.iter().any(|s| s.system_id == spec.system_id) {
            return Err(EntityError::DuplicateSystemId);
        }

        let key = spec.canonical_key();
        let insert_idx = self
            .systems
            .partition_point(|existing| existing.canonical_key() <= key);
        self.systems.insert(insert_idx, spec);
        Ok(())
    }

    /// Convenience wrapper constructing and registering a [`SystemSpec`].
    pub fn register_system(
        &mut self,
        system_id: u32,
        stage: u16,
        priority: i16,
        interval_ticks: u32,
        phase_ticks: u32,
    ) -> Result<(), EntityError> {
        let spec = SystemSpec::new(system_id, stage, priority, interval_ticks, phase_ticks)?;
        self.register(spec)
    }

    /// Removes a previously registered system by `system_id` with zero allocations.
    pub fn unregister(&mut self, system_id: u32) -> Result<SystemSpec, EntityError> {
        let Some(pos) = self.systems.iter().position(|s| s.system_id == system_id) else {
            return Err(EntityError::InvalidHandle);
        };
        Ok(self.systems.remove(pos))
    }

    /// Clears all registered systems in place with zero heap allocations.
    pub fn clear(&mut self) {
        self.systems.clear();
    }

    /// Plans which registered systems are due on `tick` into `out_ids` in
    /// strict canonical `(stage, priority, system_id)` order.
    ///
    /// Atomic & zero-alloc: verifies the exact due count before writing any byte
    /// into `out_ids`. If `out_ids.len()` is smaller than the number of due
    /// systems, returns [`EntityError::BufferTooSmall`] and leaves `out_ids`
    /// untouched.
    pub fn plan_tick(&self, tick: u64, out_ids: &mut [u32]) -> Result<usize, EntityError> {
        let mut due_count = 0_usize;
        for spec in &self.systems {
            if validate_system_due(tick, spec.interval_ticks, spec.phase_ticks)? {
                due_count += 1;
            }
        }

        if due_count > out_ids.len() {
            return Err(EntityError::BufferTooSmall);
        }

        let mut out_iter = out_ids.iter_mut();
        for spec in &self.systems {
            if validate_system_due(tick, spec.interval_ticks, spec.phase_ticks)? {
                if let Some(slot) = out_iter.next() {
                    *slot = spec.system_id;
                }
            }
        }

        Ok(due_count)
    }

    /// Returns the registered systems in canonical `(stage, priority, system_id)` order.
    pub fn systems(&self) -> &[SystemSpec] {
        &self.systems
    }

    /// Returns the number of registered systems.
    pub fn len(&self) -> usize {
        self.systems.len()
    }

    /// Returns `true` when no systems are registered.
    pub fn is_empty(&self) -> bool {
        self.systems.is_empty()
    }

    /// Returns the fixed maximum system capacity of this scheduler.
    pub const fn capacity(&self) -> usize {
        self.capacity
    }
}

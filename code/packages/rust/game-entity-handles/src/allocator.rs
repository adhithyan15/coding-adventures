//! Bounded, ABA-safe generational entity handle allocator (`GBL-053`).
//!
//! ## Memory Layout & ABA Prevention
//!
//! Each slot `0..capacity` tracks:
//! - `generations[slot]: u32` — starts at [`INITIAL_GENERATION`] (`1`) and
//!   increments monotonically on every [`EntityAllocator::despawn`] or live
//!   [`EntityAllocator::clear_reset`].
//! - `alive[slot]: bool` — whether the slot currently owns a live entity.
//! - `retired[slot]: bool` — permanently `true` once `generation == u32::MAX`
//!   is despawned or reset (`CWE-190` / `CWE-416`). Retired slots never re-enter
//!   the free list, making generation wrap-around and ABA handle aliasing
//!   mathematically impossible.
//!
//! ## Free-List Policy
//!
//! [`EntityAllocator`] uses a **deterministic LIFO stack** (`free_list`)
//! pre-allocated at construction time (`Vec::with_capacity(capacity)`). At
//! construction and after [`EntityAllocator::clear_reset`], non-retired slots
//! are pushed in reverse order `(capacity - 1)..=0` so sequential spawns pop
//! `0, 1, 2, ...`, and despawned slots are reused immediately on the next
//! `spawn()` with a strictly higher generation.

use crate::{
    validate_entity_capacity, validate_entity_generation, EntityError, INITIAL_GENERATION,
};

/// Compact, copyable generational entity handle (`8` bytes).
///
/// Encodes a bounded `slot: u32` (`0..capacity`) paired with a non-zero
/// `generation: u32` (`1..=u32::MAX`). Generation `0` is reserved as an
/// invalid wire sentinel and rejected by [`EntityId::new`] and
/// [`EntityId::from_u64`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    slot: u32,
    generation: u32,
}

impl EntityId {
    /// Wire sentinel value (`0`) guaranteed to be rejected by [`EntityId::from_u64`].
    pub const INVALID_RAW: u64 = 0;

    /// Constructs a handle from raw `(slot, generation)`, rejecting `generation == 0`.
    pub const fn new(slot: u32, generation: u32) -> Result<Self, EntityError> {
        if generation == 0 {
            return Err(EntityError::InvalidGeneration);
        }
        Ok(Self { slot, generation })
    }

    /// Returns the zero-based slot index of this entity handle.
    pub const fn slot(self) -> u32 {
        self.slot
    }

    /// Returns the non-zero generation counter of this entity handle.
    pub const fn generation(self) -> u32 {
        self.generation
    }

    /// Encodes the handle into a stable `u64` wire representation:
    /// upper 32 bits = `generation`, lower 32 bits = `slot`.
    pub const fn to_u64(self) -> u64 {
        ((self.generation as u64) << 32) | (self.slot as u64)
    }

    /// Decodes a `u64` wire handle, rejecting any value with `generation == 0`.
    pub const fn from_u64(raw: u64) -> Result<Self, EntityError> {
        let generation = (raw >> 32) as u32;
        let slot = raw as u32;
        if generation == 0 {
            return Err(EntityError::InvalidHandle);
        }
        Ok(Self { slot, generation })
    }
}

impl core::fmt::Display for EntityId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Entity({}:{})", self.slot, self.generation)
    }
}

/// Pre-allocated, zero-hot-loop-allocation generational entity allocator.
///
/// Capacity is strictly bounded by [`crate::MAX_ENTITIES`] (`65_536`).
/// All buffers (`generations`, `alive`, `retired`, `free_list`) are allocated
/// once in [`EntityAllocator::new`] and never reallocate during `spawn`,
/// `despawn`, `resolve`, `is_alive`, `clear_reset`, or `iter_alive`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityAllocator {
    capacity: usize,
    generations: Vec<u32>,
    alive: Vec<bool>,
    retired: Vec<bool>,
    free_list: Vec<u32>,
    live_count: usize,
    retired_count: usize,
}

impl EntityAllocator {
    /// Creates a new allocator with fixed `capacity <= MAX_ENTITIES` and
    /// initial slot generations set to [`INITIAL_GENERATION`] (`1`).
    pub fn new(capacity: usize) -> Result<Self, EntityError> {
        Self::new_with_initial_generation(capacity, INITIAL_GENERATION)
    }

    /// Creates a new allocator with fixed `capacity <= MAX_ENTITIES` and
    /// every slot initialized to `initial_generation` (`>= 1`).
    ///
    /// Useful both for domain-specific epoch starts and deterministic tests
    /// of `u32::MAX` generation exhaustion without billions of despawn cycles.
    pub fn new_with_initial_generation(
        capacity: usize,
        initial_generation: u32,
    ) -> Result<Self, EntityError> {
        validate_entity_capacity(capacity)?;
        validate_entity_generation(initial_generation)?;

        let mut free_list = Vec::with_capacity(capacity);
        for slot in (0..capacity).rev() {
            free_list.push(slot as u32);
        }

        Ok(Self {
            capacity,
            generations: vec![initial_generation; capacity],
            alive: vec![false; capacity],
            retired: vec![false; capacity],
            free_list,
            live_count: 0,
            retired_count: 0,
        })
    }

    /// Allocates a fresh live [`EntityId`] from the deterministic LIFO free list.
    ///
    /// Performs **zero** heap allocations. Returns [`EntityError::AllocatorFull`]
    /// if all non-retired slots are currently alive or every slot has retired.
    pub fn spawn(&mut self) -> Result<EntityId, EntityError> {
        let Some(&slot) = self.free_list.last() else {
            return Err(EntityError::AllocatorFull);
        };
        let idx = slot as usize;
        let Some(&generation) = self.generations.get(idx) else {
            return Err(EntityError::SlotOutOfBounds);
        };
        let Some(alive_flag) = self.alive.get_mut(idx) else {
            return Err(EntityError::SlotOutOfBounds);
        };

        let _ = self.free_list.pop();
        *alive_flag = true;
        self.live_count += 1;
        Ok(EntityId { slot, generation })
    }

    /// Despawns a live entity handle and advances or retires its slot.
    ///
    /// Performs **zero** heap allocations.
    /// - Rejects out-of-bounds slots with [`EntityError::SlotOutOfBounds`].
    /// - Rejects dead, retired, or wrong-generation handles with
    ///   [`EntityError::StaleHandle`].
    /// - On `generation < u32::MAX`, increments the slot's generation and
    ///   pushes the slot onto the LIFO free list.
    /// - On `generation == u32::MAX`, saturates the generation and permanently
    ///   retires the slot (`retired_count` increases by 1) so ABA wrap-around
    ///   can never occur.
    pub fn despawn(&mut self, id: EntityId) -> Result<(), EntityError> {
        let idx = id.slot() as usize;
        let (Some(&is_alive), Some(&current_gen)) =
            (self.alive.get(idx), self.generations.get(idx))
        else {
            return Err(EntityError::SlotOutOfBounds);
        };

        if !is_alive || current_gen != id.generation() {
            return Err(EntityError::StaleHandle);
        }

        if let Some(alive_flag) = self.alive.get_mut(idx) {
            *alive_flag = false;
        }
        self.live_count -= 1;

        match current_gen.checked_add(1) {
            Some(next_gen) => {
                if let Some(gen_slot) = self.generations.get_mut(idx) {
                    *gen_slot = next_gen;
                }
                self.free_list.push(id.slot());
            }
            None => {
                if let Some(retired_flag) = self.retired.get_mut(idx) {
                    *retired_flag = true;
                }
                self.retired_count += 1;
            }
        }

        Ok(())
    }

    /// Resolves `id` to its validated slot index if it is currently live.
    ///
    /// Performs **zero** heap allocations.
    pub fn resolve(&self, id: EntityId) -> Result<u32, EntityError> {
        let idx = id.slot() as usize;
        let (Some(&is_alive), Some(&current_gen)) =
            (self.alive.get(idx), self.generations.get(idx))
        else {
            return Err(EntityError::SlotOutOfBounds);
        };

        if !is_alive || current_gen != id.generation() {
            return Err(EntityError::StaleHandle);
        }

        Ok(id.slot())
    }

    /// Returns `true` iff `id` refers to a currently live entity at its current generation.
    pub fn is_alive(&self, id: EntityId) -> bool {
        self.resolve(id).is_ok()
    }

    /// Invalidates all live entities in place with **zero** heap allocations.
    ///
    /// Every live slot has its generation incremented (or is permanently retired
    /// if its generation was already `u32::MAX`), and the deterministic LIFO free
    /// list is rebuilt in place from all non-retired slots. Handles issued
    /// before `clear_reset()` can never alias entities spawned afterwards.
    pub fn clear_reset(&mut self) {
        for ((alive, generation), retired) in self
            .alive
            .iter_mut()
            .zip(self.generations.iter_mut())
            .zip(self.retired.iter_mut())
        {
            if *alive {
                *alive = false;
                match generation.checked_add(1) {
                    Some(next_gen) => *generation = next_gen,
                    None => {
                        *retired = true;
                        self.retired_count += 1;
                    }
                }
            }
        }

        self.live_count = 0;
        self.free_list.clear();
        for (slot_idx, &is_retired) in self.retired.iter().enumerate().rev() {
            if !is_retired {
                self.free_list.push(slot_idx as u32);
            }
        }
    }

    /// Returns the number of currently live entities.
    pub const fn len(&self) -> usize {
        self.live_count
    }

    /// Returns `true` when zero entities are currently live.
    pub const fn is_empty(&self) -> bool {
        self.live_count == 0
    }

    /// Returns the fixed maximum slot capacity of this allocator.
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns the number of slots permanently retired after reaching `u32::MAX`.
    pub const fn retired_count(&self) -> usize {
        self.retired_count
    }

    /// Returns the number of slots currently available in the free list.
    pub fn available_count(&self) -> usize {
        self.free_list.len()
    }

    /// Returns the current generation stored in `slot`, or [`EntityError::SlotOutOfBounds`].
    pub fn generation_of(&self, slot: u32) -> Result<u32, EntityError> {
        self.generations
            .get(slot as usize)
            .copied()
            .ok_or(EntityError::SlotOutOfBounds)
    }

    /// Returns whether `slot` has been permanently retired, or [`EntityError::SlotOutOfBounds`].
    pub fn is_retired(&self, slot: u32) -> Result<bool, EntityError> {
        self.retired
            .get(slot as usize)
            .copied()
            .ok_or(EntityError::SlotOutOfBounds)
    }

    /// Iterates over all currently live entities in deterministic ascending slot order.
    ///
    /// Performs **zero** heap allocations.
    pub fn iter_alive(&self) -> AliveIter<'_> {
        AliveIter {
            alive: &self.alive,
            generations: &self.generations,
            cursor: 0,
        }
    }
}

/// Deterministic ascending-slot-order iterator over live entities in [`EntityAllocator`].
#[derive(Clone, Debug)]
pub struct AliveIter<'a> {
    alive: &'a [bool],
    generations: &'a [u32],
    cursor: usize,
}

impl Iterator for AliveIter<'_> {
    type Item = EntityId;

    fn next(&mut self) -> Option<Self::Item> {
        while let (Some(&is_alive), Some(&generation)) = (
            self.alive.get(self.cursor),
            self.generations.get(self.cursor),
        ) {
            let slot = self.cursor as u32;
            self.cursor += 1;
            if is_alive {
                return Some(EntityId { slot, generation });
            }
        }
        None
    }
}

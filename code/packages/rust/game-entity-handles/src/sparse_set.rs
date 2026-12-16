//! Fixed-capacity, O(1), zero-hot-loop-allocation dense sparse-set component store (`GBL-053`).
//!
//! ## Invariants
//!
//! ```text
//!   sparse[slot] == Some(dense_idx)  <==>  dense[dense_idx].0.slot() == slot
//!   sparse[slot] == None             <==>  no entry in dense has slot == slot
//! ```
//!
//! Every dense slot stores `(EntityId, T)` so generation mismatches are always
//! caught in O(1) even if a caller attempts a read, update, or removal using a
//! stale or forged handle (`CWE-416`).

use crate::{validate_entity_capacity, EntityAllocator, EntityError, EntityId};

/// Pre-allocated dense sparse-set component store keyed by [`EntityId`].
///
/// Capacity is capped at [`crate::MAX_ENTITIES`] (`65_536`). After
/// [`SparseSet::with_capacity`], all single-entity operations (`insert`, `get`,
/// `get_mut`, `try_get`, `try_get_mut`, `remove`, `contains`, `clear`,
/// `prune_stale`, `iter`, `iter_mut`) perform **zero** heap allocations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SparseSet<T> {
    sparse: Vec<Option<usize>>,
    dense: Vec<(EntityId, T)>,
}

impl<T> SparseSet<T> {
    /// Creates a pre-allocated sparse set for entity slots `0..capacity`.
    ///
    /// Rejects `capacity > MAX_ENTITIES` with [`EntityError::CapacityExceeded`].
    pub fn with_capacity(capacity: usize) -> Result<Self, EntityError> {
        validate_entity_capacity(capacity)?;
        Ok(Self {
            sparse: vec![None; capacity],
            dense: Vec::with_capacity(capacity),
        })
    }

    /// Returns the fixed slot capacity of this store.
    pub fn capacity(&self) -> usize {
        self.sparse.len()
    }

    /// Returns the number of stored components.
    pub fn len(&self) -> usize {
        self.dense.len()
    }

    /// Returns `true` when no components are stored.
    pub fn is_empty(&self) -> bool {
        self.dense.is_empty()
    }

    /// Returns `true` iff an entry matching both `id.slot()` and `id.generation()` exists.
    pub fn contains(&self, id: EntityId) -> bool {
        self.get(id).is_some()
    }

    /// Returns a shared reference to the component for `id`, or `None` if
    /// `id` is absent, out of bounds, or has a mismatched generation.
    pub fn get(&self, id: EntityId) -> Option<&T> {
        let dense_idx = self.sparse.get(id.slot() as usize).copied().flatten()?;
        let (stored_id, value) = self.dense.get(dense_idx)?;
        if *stored_id == id {
            Some(value)
        } else {
            None
        }
    }

    /// Returns a mutable reference to the component for `id`, or `None` if
    /// `id` is absent, out of bounds, or has a mismatched generation.
    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut T> {
        let dense_idx = self.sparse.get(id.slot() as usize).copied().flatten()?;
        let (stored_id, value) = self.dense.get_mut(dense_idx)?;
        if *stored_id == id {
            Some(value)
        } else {
            None
        }
    }

    /// Checked lookup returning explicit [`EntityError::SlotOutOfBounds`] or
    /// [`EntityError::StaleHandle`] on failure.
    pub fn try_get(&self, id: EntityId) -> Result<&T, EntityError> {
        let Some(&entry) = self.sparse.get(id.slot() as usize) else {
            return Err(EntityError::SlotOutOfBounds);
        };
        let Some(dense_idx) = entry else {
            return Err(EntityError::StaleHandle);
        };
        let Some((stored_id, value)) = self.dense.get(dense_idx) else {
            return Err(EntityError::StaleHandle);
        };
        if *stored_id == id {
            Ok(value)
        } else {
            Err(EntityError::StaleHandle)
        }
    }

    /// Checked mutable lookup returning explicit [`EntityError::SlotOutOfBounds`]
    /// or [`EntityError::StaleHandle`] on failure.
    pub fn try_get_mut(&mut self, id: EntityId) -> Result<&mut T, EntityError> {
        let Some(&entry) = self.sparse.get(id.slot() as usize) else {
            return Err(EntityError::SlotOutOfBounds);
        };
        let Some(dense_idx) = entry else {
            return Err(EntityError::StaleHandle);
        };
        let Some((stored_id, value)) = self.dense.get_mut(dense_idx) else {
            return Err(EntityError::StaleHandle);
        };
        if *stored_id == id {
            Ok(value)
        } else {
            Err(EntityError::StaleHandle)
        }
    }

    /// Inserts or updates a component for `id` in O(1) with **zero** heap allocations.
    ///
    /// - Rejects `id.slot() >= capacity` with [`EntityError::SlotOutOfBounds`].
    /// - If the slot holds a component from the exact same `id`, replaces the
    ///   value and returns `Ok(Some(previous))`.
    /// - If the slot holds a component from a *strictly newer* generation
    ///   (`id.generation() < stored.generation()`), rejects the stale write
    ///   with [`EntityError::StaleHandle`] without mutating state.
    /// - If the slot holds an orphaned component from an *older* generation
    ///   (`id.generation() > stored.generation()`), replaces the orphaned entry
    ///   in place and returns `Ok(None)`.
    pub fn insert(&mut self, id: EntityId, value: T) -> Result<Option<T>, EntityError> {
        let slot = id.slot() as usize;
        let Some(&entry) = self.sparse.get(slot) else {
            return Err(EntityError::SlotOutOfBounds);
        };

        if let Some(dense_idx) = entry {
            let Some((stored_id, stored_val)) = self.dense.get_mut(dense_idx) else {
                return Err(EntityError::SlotOutOfBounds);
            };
            if *stored_id == id {
                let prev = core::mem::replace(stored_val, value);
                return Ok(Some(prev));
            }
            if id.generation() < stored_id.generation() {
                return Err(EntityError::StaleHandle);
            }
            *stored_id = id;
            *stored_val = value;
            return Ok(None);
        }

        if self.dense.len() >= self.sparse.len() {
            return Err(EntityError::CapacityExceeded);
        }

        let dense_idx = self.dense.len();
        self.dense.push((id, value));
        if let Some(sparse_slot) = self.sparse.get_mut(slot) {
            *sparse_slot = Some(dense_idx);
        }
        Ok(None)
    }

    /// Validates that `id` is currently alive in `allocator` before inserting.
    ///
    /// Prevents orphaned inserts for handles that were already despawned or
    /// invalidated by `clear_reset()`.
    pub fn insert_alive(
        &mut self,
        allocator: &EntityAllocator,
        id: EntityId,
        value: T,
    ) -> Result<Option<T>, EntityError> {
        allocator.resolve(id)?;
        self.insert(id, value)
    }

    /// Atomically validates and inserts a batch of `(EntityId, T)` entries.
    ///
    /// If any item has an out-of-bounds slot, conflicts with a newer generation
    /// already in the store, or has conflicting generations for the same slot
    /// within the batch, returns `Err` and leaves the sparse set **completely
    /// unchanged**.
    pub fn insert_batch(&mut self, items: &[(EntityId, T)]) -> Result<(), EntityError>
    where
        T: Clone,
    {
        for (idx, (id, _)) in items.iter().enumerate() {
            let slot = id.slot() as usize;
            let Some(&entry) = self.sparse.get(slot) else {
                return Err(EntityError::SlotOutOfBounds);
            };
            if let Some(dense_idx) = entry {
                if let Some((stored_id, _)) = self.dense.get(dense_idx) {
                    if id.generation() < stored_id.generation() {
                        return Err(EntityError::StaleHandle);
                    }
                }
            }
            // Reject conflicting generations on the same slot inside a batch
            // before mutating any state.
            if items.len() <= 512 {
                for (prev_id, _) in items.iter().take(idx) {
                    if prev_id.slot() == id.slot() && *prev_id != *id {
                        return Err(EntityError::StaleHandle);
                    }
                }
            }
        }

        if items.len() > 512 {
            let mut seen: Vec<(u32, u32)> = items
                .iter()
                .map(|(id, _)| (id.slot(), id.generation()))
                .collect();
            seen.sort_unstable();
            for pair in seen.windows(2) {
                if pair[0].0 == pair[1].0 && pair[0].1 != pair[1].1 {
                    return Err(EntityError::StaleHandle);
                }
            }
        }

        for (id, value) in items {
            let _ = self.insert(*id, value.clone())?;
        }
        Ok(())
    }

    /// Removes the component for `id` in O(1) using swap-remove, keeping the
    /// dense array contiguous with **zero** heap allocations.
    ///
    /// Rejects out-of-bounds slots with [`EntityError::SlotOutOfBounds`] and
    /// absent or stale-generation handles with [`EntityError::StaleHandle`].
    pub fn remove(&mut self, id: EntityId) -> Result<T, EntityError> {
        let slot = id.slot() as usize;
        let Some(&entry) = self.sparse.get(slot) else {
            return Err(EntityError::SlotOutOfBounds);
        };
        let Some(dense_idx) = entry else {
            return Err(EntityError::StaleHandle);
        };
        let Some((stored_id, _)) = self.dense.get(dense_idx) else {
            return Err(EntityError::StaleHandle);
        };
        if *stored_id != id {
            return Err(EntityError::StaleHandle);
        }

        let (_, removed_value) = self.dense.swap_remove(dense_idx);
        if let Some(sparse_slot) = self.sparse.get_mut(slot) {
            *sparse_slot = None;
        }
        if let Some((moved_id, _)) = self.dense.get(dense_idx) {
            let moved_slot = moved_id.slot() as usize;
            if let Some(moved_sparse) = self.sparse.get_mut(moved_slot) {
                *moved_sparse = Some(dense_idx);
            }
        }

        Ok(removed_value)
    }

    /// Clears all stored components in place with **zero** heap allocations.
    pub fn clear(&mut self) {
        for (id, _) in self.dense.drain(..) {
            if let Some(sparse_slot) = self.sparse.get_mut(id.slot() as usize) {
                *sparse_slot = None;
            }
        }
    }

    /// Removes any dense entries whose [`EntityId`] is no longer alive in `allocator`.
    ///
    /// Performs **zero** heap allocations and returns the number of pruned components.
    pub fn prune_stale(&mut self, allocator: &EntityAllocator) -> usize {
        let mut pruned = 0;
        let mut idx = 0;
        while let Some((id, _)) = self.dense.get(idx).map(|(id, _)| (*id, ())) {
            if allocator.is_alive(id) {
                idx += 1;
            } else {
                let slot = id.slot() as usize;
                let _ = self.dense.swap_remove(idx);
                if let Some(sparse_slot) = self.sparse.get_mut(slot) {
                    *sparse_slot = None;
                }
                if let Some((moved_id, _)) = self.dense.get(idx) {
                    let moved_slot = moved_id.slot() as usize;
                    if let Some(moved_sparse) = self.sparse.get_mut(moved_slot) {
                        *moved_sparse = Some(idx);
                    }
                }
                pruned += 1;
            }
        }
        pruned
    }

    /// Returns the contiguous dense `(EntityId, T)` slice in deterministic order.
    pub fn as_slice(&self) -> &[(EntityId, T)] {
        &self.dense
    }

    /// Iterates deterministically over dense `(EntityId, &T)` pairs.
    pub fn iter(&self) -> core::slice::Iter<'_, (EntityId, T)> {
        self.dense.iter()
    }

    /// Iterates deterministically over mutable dense `(EntityId, &mut T)` pairs.
    pub fn iter_mut(&mut self) -> core::slice::IterMut<'_, (EntityId, T)> {
        self.dense.iter_mut()
    }

    /// Checks all structural bijection invariants between `sparse` and `dense`.
    pub fn verify_invariants(&self) -> bool {
        let mut mapped_count = 0_usize;
        for (slot_idx, &entry) in self.sparse.iter().enumerate() {
            if let Some(dense_idx) = entry {
                let Some((id, _)) = self.dense.get(dense_idx) else {
                    return false;
                };
                if id.slot() as usize != slot_idx {
                    return false;
                }
                mapped_count += 1;
            }
        }
        if mapped_count != self.dense.len() {
            return false;
        }
        for (dense_idx, (id, _)) in self.dense.iter().enumerate() {
            let Some(Some(mapped)) = self.sparse.get(id.slot() as usize) else {
                return false;
            };
            if *mapped != dense_idx {
                return false;
            }
        }
        true
    }
}

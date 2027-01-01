//! Exact-extent reuse for exclusively owned, synchronous executor buffers.

use compute_ir::BufferId;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferPoolLimits {
    /// Maximum requested payload bytes owned by live, cached and transient backing.
    pub max_allocated_bytes: usize,
    pub max_retained_bytes: usize,
    /// Bound metadata separately, including zero-length live buffers.
    pub max_live_buffers: usize,
    pub max_retained_buffers: usize,
}

impl BufferPoolLimits {
    pub fn validate(self) -> Result<Self, String> {
        if self.max_allocated_bytes == 0
            || self.max_live_buffers == 0
            || self.max_retained_bytes > self.max_allocated_bytes
        {
            return Err("invalid buffer-pool limits".into());
        }
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BufferPoolStats {
    pub live_bytes: usize,
    pub retained_bytes: usize,
    pub allocated_bytes: usize,
    pub peak_live_bytes: usize,
    pub peak_retained_bytes: usize,
    /// Includes overlapping ownership when an already-live buffer is replaced.
    pub peak_allocated_bytes: usize,
    pub live_buffers: usize,
    pub retained_buffers: usize,
    pub peak_live_buffers: usize,
    pub peak_retained_buffers: usize,
    /// Capacity reported by owned backing objects, independent of requested-byte admission.
    pub allocated_backing_bytes: usize,
    pub peak_allocated_backing_bytes: usize,
    pub physical_allocations: u64,
    pub reuses: u64,
    pub evictions: u64,
    pub refusals: u64,
    pub zeroed_reuse_bytes: u64,
}

struct Allocation<T> {
    value: T,
    requested: usize,
    backing: usize,
}

struct Pool<T> {
    limits: BufferPoolLimits,
    // Most recently retained entries are reused first. Evict the oldest when space is needed.
    retained: VecDeque<Allocation<T>>,
    stats: BufferPoolStats,
}

/// Shared ownership and accounting for backing objects. The owner must only
/// free or replace a buffer after all earlier work using it has finished.
pub struct BufferStorage<T>(Storage<T>);

enum Storage<T> {
    Direct(HashMap<BufferId, T>),
    Pooled {
        live: HashMap<BufferId, Allocation<T>>,
        pool: Pool<T>,
    },
}

impl<T> BufferStorage<T> {
    pub fn new() -> Self {
        Self(Storage::Direct(HashMap::new()))
    }

    pub fn pooled(limits: BufferPoolLimits) -> Result<Self, String> {
        Ok(Self(Storage::Pooled {
            live: HashMap::new(),
            pool: Pool {
                limits: limits.validate()?,
                retained: VecDeque::new(),
                stats: BufferPoolStats::default(),
            },
        }))
    }

    pub fn stats(&self) -> Option<BufferPoolStats> {
        match &self.0 {
            Storage::Direct(_) => None,
            Storage::Pooled { pool, .. } => Some(pool.stats),
        }
    }

    pub fn is_pooled(&self) -> bool {
        matches!(self.0, Storage::Pooled { .. })
    }

    /// The allocator returns exclusive zeroed backing of the requested extent,
    /// together with its reported capacity. The reset callback must restore
    /// zero throughout that same extent without resizing or replacing the
    /// backing. Callbacks must not reenter this store.
    /// A refused resize leaves the old ID and bytes intact. Trimming already
    /// unused cached objects before a native allocation failure is permitted.
    pub fn allocate(
        &mut self,
        id: BufferId,
        requested: usize,
        make: impl FnOnce(usize) -> Result<(T, usize), String>,
        zero: impl FnOnce(&mut T),
    ) -> Result<(), String> {
        let (live, pool) = match &mut self.0 {
            Storage::Direct(live) => {
                let (value, _) = make(requested)?;
                live.insert(id, value);
                return Ok(());
            }
            Storage::Pooled { live, pool } => (live, pool),
        };
        let occupied = live.len();
        let prior = live.get_mut(&id);
        if let Some(prior) = prior {
            if prior.requested == requested {
                zero(&mut prior.value);
                pool.note_reuse(requested);
                return Ok(());
            }
        } else if occupied >= pool.limits.max_live_buffers {
            return pool.refuse("buffer-pool live count limit");
        }
        if pool
            .stats
            .live_bytes
            .checked_add(requested)
            .is_none_or(|total| total > pool.limits.max_allocated_bytes)
        {
            return pool.refuse("buffer-pool allocated byte limit");
        }
        if !live.contains_key(&id) {
            if let Err(error) = live.try_reserve(1) {
                return pool.refuse(error.to_string());
            }
        }

        let new = if let Some(at) = pool
            .retained
            .iter()
            .rposition(|entry| entry.requested == requested)
        {
            // A caller may recover from a failed reset. Keep the still-hidden
            // backing and its accounting together until reset succeeds.
            zero(&mut pool.retained[at].value);
            let cached = pool.retained.remove(at).expect("cached extent exists");
            pool.stats.retained_bytes -= requested;
            pool.stats.retained_buffers -= 1;
            pool.note_reuse(requested);
            cached
        } else {
            while pool.stats.allocated_bytes > pool.limits.max_allocated_bytes - requested {
                pool.evict_oldest();
            }
            let (value, backing) = match make(requested) {
                Ok(made) => made,
                Err(error) => return pool.refuse(error),
            };
            let Some(backing_total) = pool.stats.allocated_backing_bytes.checked_add(backing)
            else {
                return pool.refuse("buffer-pool backing byte count overflow");
            };
            pool.stats.physical_allocations = pool.stats.physical_allocations.saturating_add(1);
            pool.stats.allocated_bytes += requested;
            pool.stats.allocated_backing_bytes = backing_total;
            pool.stats.peak_allocated_bytes = pool
                .stats
                .peak_allocated_bytes
                .max(pool.stats.allocated_bytes);
            pool.stats.peak_allocated_backing_bytes =
                pool.stats.peak_allocated_backing_bytes.max(backing_total);
            Allocation {
                value,
                requested,
                backing,
            }
        };

        let previous = live.insert(id, new);
        if let Some(old) = &previous {
            pool.stats.live_bytes -= old.requested;
        } else {
            pool.stats.live_buffers += 1;
        }
        pool.stats.live_bytes += requested;
        pool.stats.peak_live_bytes = pool.stats.peak_live_bytes.max(pool.stats.live_bytes);
        pool.stats.peak_live_buffers = pool.stats.peak_live_buffers.max(pool.stats.live_buffers);
        if let Some(old) = previous {
            pool.retain_or_drop(old);
        }
        Ok(())
    }

    pub fn free(&mut self, id: BufferId) {
        match &mut self.0 {
            Storage::Direct(live) => {
                live.remove(&id);
            }
            Storage::Pooled { live, pool } => {
                if let Some(old) = live.remove(&id) {
                    pool.stats.live_bytes -= old.requested;
                    pool.stats.live_buffers -= 1;
                    pool.retain_or_drop(old);
                }
            }
        }
    }

    pub fn clear_retained(&mut self) {
        if let Storage::Pooled { pool, .. } = &mut self.0 {
            while !pool.retained.is_empty() {
                pool.evict_oldest();
            }
        }
    }

    pub fn get(&self, id: BufferId) -> Option<&T> {
        match &self.0 {
            Storage::Direct(live) => live.get(&id),
            Storage::Pooled { live, .. } => live.get(&id).map(|entry| &entry.value),
        }
    }

    /// Mutate the live payload. The caller must preserve the backing object,
    /// its exact visible extent and its reported backing capacity.
    pub fn get_mut(&mut self, id: BufferId) -> Option<&mut T> {
        match &mut self.0 {
            Storage::Direct(live) => live.get_mut(&id),
            Storage::Pooled { live, .. } => live.get_mut(&id).map(|entry| &mut entry.value),
        }
    }

    pub fn contains(&self, id: BufferId) -> bool {
        self.get(id).is_some()
    }

    pub fn len(&self) -> usize {
        match &self.0 {
            Storage::Direct(live) => live.len(),
            Storage::Pooled { live, .. } => live.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T> Default for BufferStorage<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Pool<T> {
    fn refuse(&mut self, reason: impl Into<String>) -> Result<(), String> {
        self.stats.refusals = self.stats.refusals.saturating_add(1);
        Err(reason.into())
    }

    fn note_reuse(&mut self, requested: usize) {
        self.stats.reuses = self.stats.reuses.saturating_add(1);
        self.stats.zeroed_reuse_bytes = self
            .stats
            .zeroed_reuse_bytes
            .saturating_add(requested as u64);
    }

    fn retain_or_drop(&mut self, entry: Allocation<T>) {
        // The removed live value remains a local until retained. Discharge it
        // before an eviction can call a destructor and unwind past this local.
        self.uncharge(&entry);
        if entry.requested == 0
            || entry.requested > self.limits.max_retained_bytes
            || self.limits.max_retained_buffers == 0
        {
            return;
        }
        while self.stats.retained_bytes > self.limits.max_retained_bytes - entry.requested
            || self.retained.len() == self.limits.max_retained_buffers
        {
            self.evict_oldest();
        }
        if self.retained.try_reserve(1).is_err() {
            return;
        }
        self.stats.allocated_bytes += entry.requested;
        self.stats.allocated_backing_bytes += entry.backing;
        self.stats.retained_bytes += entry.requested;
        self.stats.retained_buffers += 1;
        self.stats.peak_retained_bytes = self
            .stats
            .peak_retained_bytes
            .max(self.stats.retained_bytes);
        self.stats.peak_retained_buffers = self
            .stats
            .peak_retained_buffers
            .max(self.stats.retained_buffers);
        self.retained.push_back(entry);
    }

    fn evict_oldest(&mut self) {
        let entry = self
            .retained
            .pop_front()
            .expect("eviction requires retained backing");
        self.stats.retained_bytes -= entry.requested;
        self.stats.retained_buffers -= 1;
        self.stats.evictions = self.stats.evictions.saturating_add(1);
        self.uncharge(&entry);
    }

    fn uncharge(&mut self, entry: &Allocation<T>) {
        self.stats.allocated_bytes -= entry.requested;
        self.stats.allocated_backing_bytes -= entry.backing;
    }
}

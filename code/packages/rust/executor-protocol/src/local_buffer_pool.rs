//! Allocation-only ownership with queryable release receipts. An MX03 free
//! reply is a delivery event. This pool instead records the disposition beside
//! the allocation so a caller can recover a lost delivery without freeing a
//! recycled numeric ID.

use std::fmt;
use std::sync::{Arc, Weak};

const MAX_SLOTS: usize = 1024;
const MAX_PAYLOAD_BYTES: usize = 64 << 20;

/// Identity of one allocation in one pool. Copies can query the same receipt.
#[derive(Clone, Debug)]
pub struct LocalBufferTicket {
    pool: Weak<()>,
    slot: usize,
    generation: u64,
}

/// Owner's disposition of a release attempt, independent of its delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalRelease {
    /// The resource has reached terminal release.
    Released,
    /// No release effect occurred, and no release remains in flight.
    Refused,
    /// The effect has yet to be determined. The allocation remains charged.
    Unresolved,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalBufferError {
    InvalidLimits,
    InvalidLength,
    Capacity,
    StaleTicket,
    WrongState,
    InvalidRange,
    InvalidBackingLength,
    Allocation(String),
}

impl fmt::Display for LocalBufferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allocation(reason) => write!(f, "local buffer allocation failed: {reason}"),
            other => write!(f, "local buffer pool: {other:?}"),
        }
    }
}

impl std::error::Error for LocalBufferError {}

/// Exclusively owned backing storage supplied by a trusted local allocator.
///
/// Bytes must have the admitted length whenever they are live or release was
/// definitively refused. Methods run synchronously without panicking or
/// reentering the pool. The object owns native completion identity if needed.
/// Its destructor must synchronously reclaim all remaining owned resources and
/// return without unwinding, including when the pool is dropped during
/// unresolved settlement. A release that has already completed in the backend
/// leaves only the remaining wrapper resources for the destructor to reclaim.
pub trait LocalAllocation {
    fn bytes(&self) -> &[u8];
    fn bytes_mut(&mut self) -> &mut [u8];

    /// Begin a release. Return `Released` when the backend has completed it
    /// or when the destructor can synchronously complete it. The pool drops
    /// the allocation before returning the terminal receipt and returning
    /// its quota. The default delegates synchronous release to the destructor.
    fn release(&mut self) -> LocalRelease {
        LocalRelease::Released
    }

    /// Check an earlier unresolved release. This must never submit a new one.
    fn settle_release(&mut self) -> LocalRelease {
        LocalRelease::Unresolved
    }
}

struct CpuAllocation(Vec<u8>);

impl LocalAllocation for CpuAllocation {
    fn bytes(&self) -> &[u8] {
        &self.0
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.0
    }
}

struct Resident {
    allocation: Box<dyn LocalAllocation>,
    bytes: usize,
    release: Option<LocalRelease>,
}

enum Record {
    Vacant,
    Resident(Resident),
    Released,
}

struct Slot {
    generation: u64,
    record: Record,
}

type Allocator = dyn FnMut(usize) -> Result<Box<dyn LocalAllocation>, String>;

/// In-process owner of an allocation-only byte namespace. Its charge is shared
/// by every ticket in this pool and covers only its managed payloads.
pub struct LocalBufferPool {
    identity: Arc<()>,
    slots: Vec<Slot>,
    charged: usize,
    limit: usize,
    allocator: Box<Allocator>,
}

impl LocalBufferPool {
    /// Create a pool backed by fallibly allocated, zero-initialized host bytes.
    pub fn cpu(slots: usize, limit: usize) -> Result<Self, LocalBufferError> {
        Self::with_allocator(slots, limit, |size| {
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(size)
                .map_err(|err| err.to_string())?;
            bytes.resize(size, 0);
            Ok(Box::new(CpuAllocation(bytes)))
        })
    }

    /// Create a dedicated pool backed by a trusted native allocation factory.
    /// The factory runs synchronously without panicking or reentering the pool.
    /// It transfers exclusive ownership on success and leaves no allocation
    /// outstanding on failure. The pool grants no access to the
    /// factory or the owned backing objects.
    pub fn with_allocator(
        slots: usize,
        limit: usize,
        allocator: impl FnMut(usize) -> Result<Box<dyn LocalAllocation>, String> + 'static,
    ) -> Result<Self, LocalBufferError> {
        if !(1..=MAX_SLOTS).contains(&slots) || !(1..=MAX_PAYLOAD_BYTES).contains(&limit) {
            return Err(LocalBufferError::InvalidLimits);
        }
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(slots)
            .map_err(|err| LocalBufferError::Allocation(err.to_string()))?;
        entries.resize_with(slots, || Slot {
            generation: 0,
            record: Record::Vacant,
        });
        Ok(Self {
            identity: Arc::new(()),
            slots: entries,
            charged: 0,
            limit,
            allocator: Box::new(allocator),
        })
    }

    pub fn charged_bytes(&self) -> usize {
        self.charged
    }

    /// Admit before allocating. Released receipts and exhausted generations
    /// cannot be overwritten to make room for another allocation.
    pub fn allocate(&mut self, bytes: usize) -> Result<LocalBufferTicket, LocalBufferError> {
        if bytes == 0 {
            return Err(LocalBufferError::InvalidLength);
        }
        if bytes > self.limit - self.charged {
            return Err(LocalBufferError::Capacity);
        }
        let (index, generation) = self
            .slots
            .iter()
            .enumerate()
            .find_map(|(index, slot)| match slot.record {
                Record::Vacant => slot.generation.checked_add(1).map(|next| (index, next)),
                _ => None,
            })
            .ok_or(LocalBufferError::Capacity)?;

        let allocation = (self.allocator)(bytes).map_err(LocalBufferError::Allocation)?;
        if allocation.bytes().len() != bytes {
            return Err(LocalBufferError::InvalidBackingLength);
        }
        self.slots[index] = Slot {
            generation,
            record: Record::Resident(Resident {
                allocation,
                bytes,
                release: None,
            }),
        };
        self.charged += bytes;
        Ok(LocalBufferTicket {
            pool: Arc::downgrade(&self.identity),
            slot: index,
            generation,
        })
    }

    /// Read a recorded disposition. `None` means release has never started.
    pub fn release_status(
        &self,
        ticket: &LocalBufferTicket,
    ) -> Result<Option<LocalRelease>, LocalBufferError> {
        Ok(match &self.slots[self.slot(ticket)?].record {
            Record::Resident(resident) => resident.release,
            Record::Released => Some(LocalRelease::Released),
            Record::Vacant => unreachable!("vacant ticket rejected"),
        })
    }

    /// Start release once, or return its previously recorded disposition.
    pub fn release(
        &mut self,
        ticket: &LocalBufferTicket,
    ) -> Result<LocalRelease, LocalBufferError> {
        match self.release_status(ticket)? {
            Some(previous) => Ok(previous),
            None => self.apply_release(ticket, |allocation| allocation.release()),
        }
    }

    /// A definitive refusal authorizes a new attempt. An uncertain attempt
    /// must instead be settled by its original owner.
    pub fn retry_refused(
        &mut self,
        ticket: &LocalBufferTicket,
    ) -> Result<LocalRelease, LocalBufferError> {
        if self.release_status(ticket)? != Some(LocalRelease::Refused) {
            return Err(LocalBufferError::WrongState);
        }
        self.apply_release(ticket, |allocation| allocation.release())
    }

    /// Ask the same allocation for its existing disposition. Terminal outcomes
    /// and known refusals can also be read without invoking the backend.
    pub fn settle_release(
        &mut self,
        ticket: &LocalBufferTicket,
    ) -> Result<LocalRelease, LocalBufferError> {
        match self.release_status(ticket)? {
            Some(LocalRelease::Unresolved) => {
                self.apply_release(ticket, |allocation| allocation.settle_release())
            }
            Some(previous) => Ok(previous),
            None => Err(LocalBufferError::WrongState),
        }
    }

    /// Forget a terminal receipt and permit slot reuse with a new generation.
    pub fn acknowledge_released(
        &mut self,
        ticket: &LocalBufferTicket,
    ) -> Result<(), LocalBufferError> {
        let index = self.slot(ticket)?;
        if !matches!(self.slots[index].record, Record::Released) {
            return Err(LocalBufferError::WrongState);
        }
        self.slots[index].record = Record::Vacant;
        Ok(())
    }

    pub fn read(
        &self,
        ticket: &LocalBufferTicket,
        offset: usize,
        destination: &mut [u8],
    ) -> Result<(), LocalBufferError> {
        destination.copy_from_slice(self.view(ticket, offset, destination.len())?);
        Ok(())
    }

    pub fn write(
        &mut self,
        ticket: &LocalBufferTicket,
        offset: usize,
        source: &[u8],
    ) -> Result<(), LocalBufferError> {
        self.view_mut(ticket, offset, source.len())?
            .copy_from_slice(source);
        Ok(())
    }

    /// Borrow the admitted backing bytes directly without a copy.
    ///
    /// The pool stays borrowed while the returned view is in use. Release
    /// needs an exclusive borrow so it cannot reclaim these bytes first.
    ///
    /// ```compile_fail
    /// use executor_protocol::LocalBufferPool;
    ///
    /// let mut pool = LocalBufferPool::cpu(1, 8).unwrap();
    /// let ticket = pool.allocate(8).unwrap();
    /// let bytes = pool.view(&ticket, 0, 8).unwrap();
    /// pool.release(&ticket).unwrap();
    /// assert_eq!(bytes.len(), 8);
    /// ```
    pub fn view(
        &self,
        ticket: &LocalBufferTicket,
        offset: usize,
        length: usize,
    ) -> Result<&[u8], LocalBufferError> {
        let resident = Self::byte_access(&self.slots[self.slot(ticket)?].record)?;
        let range = checked_range(resident.bytes, offset, length)?;
        resident
            .allocation
            .bytes()
            .get(range)
            .ok_or(LocalBufferError::InvalidBackingLength)
    }

    /// Borrow one writable range of the owned backing for synchronous use.
    ///
    /// An exclusive borrow prevents other views or release while an edit is
    /// in progress. Native adapters must keep pending device access separate.
    pub fn view_mut(
        &mut self,
        ticket: &LocalBufferTicket,
        offset: usize,
        length: usize,
    ) -> Result<&mut [u8], LocalBufferError> {
        let index = self.slot(ticket)?;
        let bytes = Self::byte_access(&self.slots[index].record)?.bytes;
        let range = checked_range(bytes, offset, length)?;
        let Record::Resident(resident) = &mut self.slots[index].record else {
            unreachable!("nonresident byte access rejected");
        };
        resident
            .allocation
            .bytes_mut()
            .get_mut(range)
            .ok_or(LocalBufferError::InvalidBackingLength)
    }

    fn slot(&self, ticket: &LocalBufferTicket) -> Result<usize, LocalBufferError> {
        let Some(slot) = self.slots.get(ticket.slot) else {
            return Err(LocalBufferError::StaleTicket);
        };
        if !Weak::ptr_eq(&ticket.pool, &Arc::downgrade(&self.identity))
            || ticket.generation != slot.generation
            || matches!(slot.record, Record::Vacant)
        {
            return Err(LocalBufferError::StaleTicket);
        }
        Ok(ticket.slot)
    }

    fn byte_access(record: &Record) -> Result<&Resident, LocalBufferError> {
        match record {
            Record::Resident(resident) if resident.release != Some(LocalRelease::Unresolved) => {
                Ok(resident)
            }
            _ => Err(LocalBufferError::WrongState),
        }
    }

    fn apply_release(
        &mut self,
        ticket: &LocalBufferTicket,
        action: impl FnOnce(&mut dyn LocalAllocation) -> LocalRelease,
    ) -> Result<LocalRelease, LocalBufferError> {
        let index = self.slot(ticket)?;
        let record = &mut self.slots[index].record;
        let Record::Resident(resident) = record else {
            return Err(LocalBufferError::WrongState);
        };
        let result = action(resident.allocation.as_mut());
        if result == LocalRelease::Released {
            let bytes = resident.bytes;
            // Assignment drops the exclusive allocation before publishing the
            // receipt or uncharging it. Only this transition returns quota.
            *record = Record::Released;
            self.charged -= bytes;
        } else {
            resident.release = Some(result);
        }
        Ok(result)
    }
}

fn checked_range(
    capacity: usize,
    offset: usize,
    length: usize,
) -> Result<std::ops::Range<usize>, LocalBufferError> {
    let end = offset
        .checked_add(length)
        .filter(|end| *end <= capacity)
        .ok_or(LocalBufferError::InvalidRange)?;
    Ok(offset..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhausted_generation_retires_slot_without_wrapping() {
        let mut pool = LocalBufferPool::cpu(2, 2).unwrap();
        pool.slots[0].generation = u64::MAX - 1;
        let last = pool.allocate(1).unwrap();
        assert_eq!(last.generation, u64::MAX);
        pool.release(&last).unwrap();
        pool.acknowledge_released(&last).unwrap();
        let next = pool.allocate(1).unwrap();
        assert_eq!((next.slot, next.generation), (1, 1));
        assert_eq!(pool.release(&last), Err(LocalBufferError::StaleTicket));
        assert!(matches!(pool.allocate(1), Err(LocalBufferError::Capacity)));
    }
}

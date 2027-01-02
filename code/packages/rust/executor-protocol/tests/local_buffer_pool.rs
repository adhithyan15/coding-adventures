use executor_protocol::{LocalAllocation, LocalBufferError, LocalBufferPool, LocalRelease};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Default)]
struct Device {
    allocation_fails: Cell<bool>,
    wrong_size: Cell<bool>,
    completes_without_receipt: Cell<bool>,
    release: Cell<Option<LocalRelease>>,
    settle: Cell<Option<LocalRelease>>,
    allocated: Cell<usize>,
    started: Cell<usize>,
    polled: Cell<usize>,
    destroyed: Cell<usize>,
}

struct Allocation {
    device: Rc<Device>,
    bytes: Vec<u8>,
}

impl LocalAllocation for Allocation {
    fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    fn release(&mut self) -> LocalRelease {
        self.device.started.set(self.device.started.get() + 1);
        if self.device.completes_without_receipt.get() {
            self.bytes = Vec::new();
            return LocalRelease::Unresolved;
        }
        self.device.release.get().unwrap_or(LocalRelease::Released)
    }

    fn settle_release(&mut self) -> LocalRelease {
        self.device.polled.set(self.device.polled.get() + 1);
        self.device.settle.get().unwrap_or(LocalRelease::Unresolved)
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        self.device.destroyed.set(self.device.destroyed.get() + 1);
    }
}

fn controlled_pool(device: &Rc<Device>, slots: usize, cap: usize) -> LocalBufferPool {
    let device = Rc::clone(device);
    LocalBufferPool::with_allocator(slots, cap, move |bytes| {
        if device.allocation_fails.get() {
            return Err("known allocation refusal".to_owned());
        }
        device.allocated.set(device.allocated.get() + 1);
        let size = if device.wrong_size.get() {
            bytes - 1
        } else {
            bytes
        };
        Ok(Box::new(Allocation {
            device: Rc::clone(&device),
            bytes: vec![0; size],
        }))
    })
    .unwrap()
}

#[test]
fn lost_success_receipt_replays_without_another_effect_and_tombstone_bounds_metadata() {
    let device = Rc::new(Device::default());
    let mut pool = controlled_pool(&device, 1, 8);
    let ticket = pool.allocate(8).unwrap();
    let lost_copy = ticket.clone();
    assert_eq!(pool.release_status(&ticket), Ok(None));

    let _lost_delivery = pool.release(&ticket);
    assert_eq!(
        pool.release_status(&lost_copy),
        Ok(Some(LocalRelease::Released))
    );
    assert_eq!(pool.release(&lost_copy), Ok(LocalRelease::Released));
    assert_eq!(pool.charged_bytes(), 0);
    assert_eq!(device.started.get(), 1);
    assert_eq!(device.destroyed.get(), 1);
    assert!(matches!(pool.allocate(8), Err(LocalBufferError::Capacity)));

    pool.acknowledge_released(&ticket).unwrap();
    let successor = pool.allocate(8).unwrap();
    pool.write(&successor, 0, &[17, 81]).unwrap();
    assert_eq!(pool.release(&lost_copy), Err(LocalBufferError::StaleTicket));
    let mut bytes = [0; 2];
    pool.read(&successor, 0, &mut bytes).unwrap();
    assert_eq!(bytes, [17, 81]);
    assert_eq!(device.started.get(), 1);
}

#[test]
fn definitive_refusal_is_replayed_until_an_explicit_retry() {
    let device = Rc::new(Device::default());
    device.release.set(Some(LocalRelease::Refused));
    let mut pool = controlled_pool(&device, 2, 8);
    let ticket = pool.allocate(8).unwrap();
    assert_eq!(pool.release(&ticket), Ok(LocalRelease::Refused));
    assert_eq!(
        pool.release_status(&ticket),
        Ok(Some(LocalRelease::Refused))
    );
    assert_eq!(pool.settle_release(&ticket), Ok(LocalRelease::Refused));
    assert_eq!(pool.release(&ticket), Ok(LocalRelease::Refused));
    assert_eq!(pool.charged_bytes(), 8);
    assert!(matches!(pool.allocate(1), Err(LocalBufferError::Capacity)));
    assert_eq!(
        pool.acknowledge_released(&ticket),
        Err(LocalBufferError::WrongState)
    );
    assert_eq!(device.started.get(), 1);
    assert_eq!(device.polled.get(), 0);

    pool.write(&ticket, 0, &[55]).unwrap();
    device.release.set(Some(LocalRelease::Released));
    assert_eq!(pool.retry_refused(&ticket), Ok(LocalRelease::Released));
    assert_eq!(pool.charged_bytes(), 0);
    assert_eq!(device.started.get(), 2);
    assert_eq!(device.destroyed.get(), 1);
}

#[test]
fn unresolved_release_pins_neighbor_shared_quota_and_blocks_repeated_effects() {
    let device = Rc::new(Device::default());
    let mut pool = controlled_pool(&device, 3, 8);
    let ticket = pool.allocate(6).unwrap();
    let neighbor = pool.allocate(2).unwrap();
    pool.write(&neighbor, 0, &[19, 7]).unwrap();

    device.completes_without_receipt.set(true);
    assert_eq!(pool.release(&ticket), Ok(LocalRelease::Unresolved));
    assert_eq!(
        pool.release_status(&ticket),
        Ok(Some(LocalRelease::Unresolved))
    );
    assert_eq!(pool.release(&ticket), Ok(LocalRelease::Unresolved));
    assert_eq!(pool.settle_release(&ticket), Ok(LocalRelease::Unresolved));
    assert_eq!(
        pool.retry_refused(&ticket),
        Err(LocalBufferError::WrongState)
    );
    assert_eq!(
        pool.acknowledge_released(&ticket),
        Err(LocalBufferError::WrongState)
    );

    let mut out = [61; 2];
    assert_eq!(
        pool.read(&ticket, 0, &mut out),
        Err(LocalBufferError::WrongState)
    );
    assert_eq!(out, [61; 2]);
    assert_eq!(
        pool.write(&ticket, 0, &[0]),
        Err(LocalBufferError::WrongState)
    );
    assert_eq!(pool.charged_bytes(), 8);
    assert!(matches!(pool.allocate(1), Err(LocalBufferError::Capacity)));
    assert_eq!(device.started.get(), 1);
    assert_eq!(device.polled.get(), 1);
    assert_eq!(device.destroyed.get(), 0);

    device.settle.set(Some(LocalRelease::Released));
    assert_eq!(pool.settle_release(&ticket), Ok(LocalRelease::Released));
    assert_eq!(pool.charged_bytes(), 2);
    assert_eq!(device.started.get(), 1);
    assert_eq!(device.polled.get(), 2);
    assert_eq!(device.destroyed.get(), 1);
    pool.read(&neighbor, 0, &mut out).unwrap();
    assert_eq!(out, [19, 7]);
    assert!(pool.allocate(6).is_ok());
}

#[test]
fn settlement_can_prove_a_pre_effect_refusal_before_retry() {
    let device = Rc::new(Device::default());
    device.release.set(Some(LocalRelease::Unresolved));
    let mut pool = controlled_pool(&device, 1, 4);
    let ticket = pool.allocate(4).unwrap();
    assert_eq!(
        pool.settle_release(&ticket),
        Err(LocalBufferError::WrongState)
    );
    assert_eq!(
        pool.retry_refused(&ticket),
        Err(LocalBufferError::WrongState)
    );
    assert_eq!(pool.release(&ticket), Ok(LocalRelease::Unresolved));

    device.settle.set(Some(LocalRelease::Refused));
    assert_eq!(pool.settle_release(&ticket), Ok(LocalRelease::Refused));
    assert_eq!(pool.charged_bytes(), 4);
    assert_eq!(device.started.get(), 1);
    assert_eq!(device.destroyed.get(), 0);

    device.release.set(Some(LocalRelease::Released));
    assert_eq!(pool.retry_refused(&ticket), Ok(LocalRelease::Released));
    assert_eq!(device.started.get(), 2);
    assert_eq!(device.destroyed.get(), 1);
}

#[test]
fn cpu_range_quota_and_tickets_are_checked_without_changing_caller_bytes() {
    assert!(matches!(
        LocalBufferPool::cpu(0, 1),
        Err(LocalBufferError::InvalidLimits)
    ));
    assert!(matches!(
        LocalBufferPool::cpu(1025, 1),
        Err(LocalBufferError::InvalidLimits)
    ));
    assert!(matches!(
        LocalBufferPool::cpu(1, 0),
        Err(LocalBufferError::InvalidLimits)
    ));
    assert!(matches!(
        LocalBufferPool::cpu(1, (64 << 20) + 1),
        Err(LocalBufferError::InvalidLimits)
    ));
    let mut pool = LocalBufferPool::cpu(1024, 64 << 20).unwrap();
    let mut unrelated = LocalBufferPool::cpu(1, 4).unwrap();
    assert!(matches!(
        pool.allocate(0),
        Err(LocalBufferError::InvalidLength)
    ));
    assert!(matches!(
        pool.allocate(usize::MAX),
        Err(LocalBufferError::Capacity)
    ));
    let ticket = pool.allocate(4).unwrap();
    let foreign = unrelated.allocate(4).unwrap();
    assert_eq!(pool.release(&foreign), Err(LocalBufferError::StaleTicket));
    let mut out = [11; 4];
    assert_eq!(
        pool.read(&ticket, usize::MAX, &mut out),
        Err(LocalBufferError::InvalidRange)
    );
    assert_eq!(out, [11; 4]);
    pool.read(&ticket, 0, &mut out).unwrap();
    assert_eq!(out, [0; 4]);
    pool.write(&ticket, 1, &[42, 17, 33]).unwrap();
    assert_eq!(
        pool.write(&ticket, 2, &[9, 9, 9]),
        Err(LocalBufferError::InvalidRange)
    );
    pool.read(&ticket, 0, &mut out).unwrap();
    assert_eq!(out, [0, 42, 17, 33]);
    pool.read(&ticket, 4, &mut []).unwrap();
    assert_eq!(pool.release(&ticket), Ok(LocalRelease::Released));
    assert_eq!(
        pool.read(&ticket, 0, &mut out),
        Err(LocalBufferError::WrongState)
    );
}

#[test]
fn failed_allocation_and_wrong_length_leave_quota_and_slot_available() {
    let device = Rc::new(Device::default());
    let mut pool = controlled_pool(&device, 1, 4);
    device.allocation_fails.set(true);
    assert!(matches!(
        pool.allocate(4),
        Err(LocalBufferError::Allocation(_))
    ));
    assert_eq!(pool.charged_bytes(), 0);
    device.allocation_fails.set(false);
    device.wrong_size.set(true);
    assert!(matches!(
        pool.allocate(4),
        Err(LocalBufferError::InvalidBackingLength)
    ));
    assert_eq!(pool.charged_bytes(), 0);
    assert_eq!(device.destroyed.get(), 1);
    device.wrong_size.set(false);
    assert!(pool.allocate(4).is_ok());
    assert_eq!(pool.charged_bytes(), 4);
}

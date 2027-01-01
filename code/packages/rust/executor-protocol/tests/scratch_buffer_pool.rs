use compute_ir::BufferId;
use executor_protocol::buffer_pool::{BufferPoolLimits, BufferStorage};
use std::collections::BTreeMap;

const LIMITS: BufferPoolLimits = BufferPoolLimits {
    max_allocated_bytes: 97,
    max_retained_bytes: 37,
    max_live_buffers: 6,
    max_retained_buffers: 4,
};

fn allocate(storage: &mut BufferStorage<Vec<u8>>, id: u64, size: usize) -> Result<(), String> {
    storage.allocate(
        BufferId(id),
        size,
        |n| Ok((vec![0; n], n + 64)),
        |x| x.fill(0),
    )
}

#[test]
fn generated_operations_match_visible_bytes_and_requested_cap() {
    let mut model = BTreeMap::<u64, Vec<u8>>::new();
    let mut pool = BufferStorage::pooled(LIMITS).unwrap();
    let mut random = 19u64;
    for event in 0..4096 {
        random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
        let id = (random >> 32) % 11;
        let size = ((random >> 20) % 32) as usize;
        let value = ((random >> 27) as u8) | 1;
        let sum = model.values().map(Vec::len).sum::<usize>();
        match random % 9 {
            0..=4 => {
                let prior = model.get(&id);
                let admits = prior.is_some_and(|old| old.len() == size)
                    || ((prior.is_some() || model.len() < LIMITS.max_live_buffers)
                        && sum + size <= LIMITS.max_allocated_bytes);
                assert_eq!(
                    allocate(&mut pool, id, size).is_ok(),
                    admits,
                    "event {event}"
                );
                if admits {
                    model.insert(id, vec![0; size]);
                }
            }
            5 => {
                if let Some(actual) = pool.get_mut(BufferId(id)) {
                    actual.fill(value);
                    model.get_mut(&id).unwrap().fill(value);
                } else {
                    assert!(!model.contains_key(&id));
                }
            }
            6 | 7 => {
                pool.free(BufferId(id));
                model.remove(&id);
            }
            _ => pool.clear_retained(),
        }
        let state = pool.stats().unwrap();
        assert_eq!(
            state.live_bytes,
            model.values().map(Vec::len).sum::<usize>()
        );
        assert_eq!(state.live_buffers, model.len());
        assert_eq!(
            state.allocated_bytes,
            state.live_bytes + state.retained_bytes
        );
        assert_eq!(
            state.allocated_backing_bytes,
            state.allocated_bytes + 64 * (state.live_buffers + state.retained_buffers),
        );
        assert!(state.peak_allocated_bytes <= LIMITS.max_allocated_bytes);
        assert!(state.peak_retained_bytes <= LIMITS.max_retained_bytes);
        assert!(state.peak_retained_buffers <= LIMITS.max_retained_buffers);
        assert!((0..11).all(|id| pool.get(BufferId(id)) == model.get(&id)));
    }
    let state = pool.stats().unwrap();
    assert!(state.reuses > 0 && state.refusals > 0 && state.evictions > 0);
}

#[test]
fn refuses_overflow_and_allocator_failure_without_altering_live_id() {
    let mut pool = BufferStorage::pooled(LIMITS).unwrap();
    allocate(&mut pool, 1, 24).unwrap();
    pool.get_mut(BufferId(1)).unwrap().fill(0xa5);
    for bytes in [usize::MAX, 74] {
        assert!(pool
            .allocate(BufferId(1), bytes, |_| panic!("preflight was late"), |_| {})
            .is_err());
        assert_eq!(pool.get(BufferId(1)).unwrap(), &[0xa5; 24]);
    }
    let failure = pool.allocate(
        BufferId(1),
        13,
        |_| Err("injected allocation error".into()),
        |_| {},
    );
    assert_eq!(failure.unwrap_err(), "injected allocation error");
    assert_eq!(pool.get(BufferId(1)).unwrap(), &[0xa5; 24]);
    assert_eq!(pool.stats().unwrap().refusals, 3);
    allocate(&mut pool, 1, 13).unwrap();
    let state = pool.stats().unwrap();
    assert_eq!(
        (
            state.live_bytes,
            state.retained_bytes,
            state.peak_allocated_bytes
        ),
        (13, 24, 37)
    );
    allocate(&mut pool, 2, 24).unwrap();
    assert_eq!(pool.get(BufferId(2)).unwrap(), &[0; 24]);
    pool.get_mut(BufferId(2)).unwrap().fill(0xff);
    allocate(&mut pool, 2, 24).unwrap();
    assert_eq!(pool.get(BufferId(2)).unwrap(), &[0; 24]);
    assert_eq!(pool.stats().unwrap().physical_allocations, 2);
}

#[test]
fn zero_length_metadata_and_default_behavior_have_distinct_bounds() {
    let mut direct = BufferStorage::new();
    allocate(&mut direct, 1, 101).unwrap();
    assert_eq!(direct.get(BufferId(1)).unwrap().len(), 101);
    assert!(direct.stats().is_none());
    assert!(BufferStorage::<Vec<u8>>::pooled(BufferPoolLimits {
        max_retained_bytes: LIMITS.max_allocated_bytes + 1,
        ..LIMITS
    })
    .is_err());
    let mut pool = BufferStorage::pooled(LIMITS).unwrap();
    for id in 0..LIMITS.max_live_buffers as u64 {
        allocate(&mut pool, id, 0).unwrap();
    }
    assert!(allocate(&mut pool, LIMITS.max_live_buffers as u64, 0).is_err());
    for id in 0..LIMITS.max_live_buffers as u64 {
        pool.free(BufferId(id));
    }
    let state = pool.stats().unwrap();
    assert_eq!(state.live_buffers, 0);
    assert_eq!(state.retained_buffers, 0);
    assert_eq!(state.allocated_backing_bytes, 0);
}

#[test]
fn interrupted_reset_keeps_hidden_backing_charged_until_exact_retry() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    let mut storage = BufferStorage::pooled(LIMITS).unwrap();
    allocate(&mut storage, 1, 8).unwrap();
    storage.get_mut(BufferId(1)).unwrap().fill(0xff);
    storage.free(BufferId(1));
    let before = storage.stats().unwrap();

    let interrupted = catch_unwind(AssertUnwindSafe(|| {
        let _ = storage.allocate(
            BufferId(2),
            8,
            |_| panic!("reused backing must avoid allocation"),
            |bytes| {
                bytes[0] = 0;
                panic!("injected partial hidden reset");
            },
        );
    }));
    assert!(interrupted.is_err());
    assert!(storage.get(BufferId(2)).is_none());
    assert_eq!(storage.stats().unwrap(), before);
    allocate(&mut storage, 2, 8).unwrap();
    assert_eq!(storage.get(BufferId(2)).unwrap(), &[0; 8]);
    assert_eq!(storage.stats().unwrap().physical_allocations, 1);
}

#[test]
fn interrupted_old_backing_drop_keeps_replacement_accounting() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    struct Backing(bool);
    impl Drop for Backing {
        fn drop(&mut self) {
            assert!(!self.0, "injected old backing release failure");
        }
    }

    let mut storage = BufferStorage::pooled(LIMITS).unwrap();
    storage
        .allocate(BufferId(1), 24, |_| Ok((Backing(true), 32)), |_| {})
        .unwrap();
    storage.free(BufferId(1));
    storage
        .allocate(BufferId(2), 20, |_| Ok((Backing(false), 24)), |_| {})
        .unwrap();

    // Replacement publishes the new 9-byte allocation before dropping a
    // retained old value. That drop also interrupts retention of the previous
    // 20-byte value, which unwinding will dispose of.
    let interrupted = catch_unwind(AssertUnwindSafe(|| {
        let _ = storage.allocate(BufferId(2), 9, |_| Ok((Backing(false), 16)), |_| {});
    }));
    assert!(interrupted.is_err());
    let stats = storage.stats().unwrap();
    assert_eq!((stats.live_buffers, stats.retained_buffers), (1, 0));
    assert_eq!(
        (
            stats.live_bytes,
            stats.retained_bytes,
            stats.allocated_bytes
        ),
        (9, 0, 9)
    );
    assert_eq!(stats.allocated_backing_bytes, 16);
    assert!(storage.get(BufferId(2)).is_some());
    storage.free(BufferId(2));
    storage.clear_retained();
    assert_eq!(storage.stats().unwrap().allocated_bytes, 0);
}

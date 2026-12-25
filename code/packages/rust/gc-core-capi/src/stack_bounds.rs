//! Validate the captured stack range before a live-stack collection.

use gc_native_contracts::{StackBoundsError, StackBoundsSource};

// Cap the work of a single whole-stack scan.
const MAX_STACK_SCAN: usize = 256 * 1024 * 1024;

/// Run the consumer only when the bounds include a live SP and describe a
/// complete span small enough to scan. On error the consumer is never called.
pub(crate) fn with_stack<T>(
    source: &impl StackBoundsSource,
    sp: usize,
    consume: impl FnOnce(usize) -> T,
) -> Result<T, StackBoundsError> {
    let bounds = source.current_thread_stack()?.into_range();
    scan_base(bounds, sp).map(consume)
}

fn scan_base(bounds: core::ops::Range<usize>, sp: usize) -> Result<usize, StackBoundsError> {
    if sp < bounds.start
        || sp >= bounds.end
        || bounds.end - sp > MAX_STACK_SCAN
        || !sp.is_multiple_of(core::mem::size_of::<usize>())
    {
        return Err(StackBoundsError::InvalidRange);
    }
    Ok(bounds.end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::size_of_val;
    use gc_core::FlatHeap;
    use gc_core_capi_testkit::{FailNth, SeamId};
    use gc_native_contracts::StackBounds;

    struct SyntheticStack<'a>(&'a [usize]);

    // SAFETY: the slice owns the entire readable span and lives through the
    // synchronous consumer. Test SPs are derived from this same slice.
    unsafe impl StackBoundsSource for SyntheticStack<'_> {
        fn current_thread_stack(&self) -> Result<StackBounds, StackBoundsError> {
            let low = self.0.as_ptr() as usize;
            StackBounds::new(low, low + size_of_val(self.0))
        }
    }

    struct FailStack<S> {
        source: S,
        fault: FailNth,
    }

    // SAFETY: success goes through the original source as-is. A fault produces
    // no range.
    unsafe impl<S: StackBoundsSource> StackBoundsSource for FailStack<S> {
        fn current_thread_stack(&self) -> Result<StackBounds, StackBoundsError> {
            self.fault
                .call(SeamId::StackBounds, StackBoundsError::Unavailable, || {
                    self.source.current_thread_stack()
                })
        }
    }

    #[test]
    fn unavailable_os_bounds_defer_collection_then_allow_recovery() {
        let mut heap = FlatHeap::new();
        let live = heap.alloc(16, 0) as usize;
        let dead = heap.alloc(16, 0) as usize;
        let stack = [live];
        let bounds = FailStack {
            source: SyntheticStack(&stack),
            fault: FailNth::new(SeamId::StackBounds, 1.try_into().unwrap()),
        };
        let sp = stack.as_ptr() as usize;
        let collect = |heap: &mut FlatHeap| {
            with_stack(&bounds, sp, |base| {
                // SAFETY: the fake supplies the range of the live stack slice.
                unsafe { heap.collect_mixed(&[], &[(sp as *const u8, base - sp)]) }.unwrap().freed
            })
        };
        assert_eq!(collect(&mut heap), Err(StackBoundsError::Unavailable));
        assert_eq!(heap.collection_count(), 0);
        assert_eq!(heap.payload_size_at_base(live), Some(16));
        assert_eq!(heap.payload_size_at_base(dead), Some(16));

        // Retry from the caller's next collection point. The fake now delegates.
        let freed = collect(&mut heap);
        assert_eq!(freed, Ok(1));
        assert_eq!(heap.payload_size_at_base(live), Some(16));
        assert_eq!(heap.payload_size_at_base(dead), None);
        // Negative control for sweeping on an empty root set after a fault.
        assert_eq!(heap.collect(&[]).unwrap().freed, 1);
    }

    #[test]
    fn stack_bounds_match_the_integer_interval_model() {
        for low in 1..16 {
            for high in low + 1..32 {
                for sp in 0..40 {
                    let aligned = sp & (core::mem::size_of::<usize>() - 1) == 0;
                    assert_eq!(
                        scan_base(low..high, sp).ok(),
                        (aligned && low <= sp && sp < high).then_some(high)
                    );
                }
            }
        }

        let mut seed = 0xfe0126b57d3a478c_u64;
        for _ in 0..10_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let high = usize::MAX - (seed as usize & 0xff);
            let low = high - 2 * MAX_STACK_SCAN;
            let sp = high.saturating_sub(seed as usize % (4 * MAX_STACK_SCAN));
            let gap = high as i128 - sp as i128;
            let aligned = sp & (core::mem::size_of::<usize>() - 1) == 0;
            let fits = aligned && low <= sp && gap > 0 && gap <= MAX_STACK_SCAN as i128;
            assert_eq!(scan_base(low..high, sp).ok(), fits.then_some(high));
        }
    }
}

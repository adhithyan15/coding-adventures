//! Inputs chosen to break things.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use event_hub::{Delivery, Hub, HubError, HubLimits, HubTag, Overflow, SubscriptionOptions};

coding_adventures_test_bootstrap::install_counting_allocator!();

fn limits(max_subscribers: u16, max_capacity: u16) -> HubLimits {
    HubLimits {
        max_subscribers,
        max_capacity,
    }
}

fn options(capacity: u16, overflow: Overflow) -> SubscriptionOptions {
    SubscriptionOptions { capacity, overflow }
}

#[test]
fn zero_and_too_large_capacities_are_refused() {
    let mut hub: Hub<u8> = Hub::new(HubTag(1), limits(2, 4));
    for capacity in [0, 5, u16::MAX] {
        assert_eq!(
            hub.subscribe(options(capacity, Overflow::DropOldest)),
            Err(HubError::InvalidCapacity)
        );
    }
    let mut none: Hub<u8> = Hub::new(HubTag(1), limits(0, 4));
    assert_eq!(
        none.subscribe(options(1, Overflow::DropOldest)),
        Err(HubError::TooManySubscribers)
    );
    assert_eq!(none.publish(1), 1, "publishing to nobody still counts");
}

#[test]
fn the_maximum_number_of_subscribers() {
    let mut hub: Hub<u32> = Hub::new(HubTag(1), limits(u16::MAX, 1));
    let o = options(1, Overflow::DropNewest);
    let ids: Vec<_> = (0..u16::MAX).map(|_| hub.subscribe(o).unwrap()).collect();
    assert_eq!(hub.subscribe(o), Err(HubError::TooManySubscribers));
    hub.publish(7);
    for &id in [&ids[0], &ids[usize::from(u16::MAX) - 1]] {
        assert_eq!(
            hub.poll(id).unwrap(),
            Some(Delivery::Event { seq: 1, event: 7 })
        );
    }
}

/// Publishing a million plain integers allocates nothing: the rings were sized when
/// the subscriptions were made, and they do not grow.
#[test]
fn publishing_allocates_nothing() {
    let mut hub: Hub<u64> = Hub::new(HubTag(1), limits(4, 16));
    let ids: Vec<_> = [Overflow::DropOldest, Overflow::DropNewest]
        .iter()
        .map(|&o| hub.subscribe(options(16, o)).unwrap())
        .collect();
    let (_, stats) = measure(|| {
        for n in 0..1_000_000 {
            hub.publish(n);
        }
    });
    assert_eq!(stats.expect("counting").allocations, 0);
    assert_eq!(
        hub.poll(ids[0]).unwrap(),
        Some(Delivery::Lagged { missed: 999_984 })
    );
    assert_eq!(
        hub.poll(ids[1]).unwrap(),
        Some(Delivery::Event { seq: 1, event: 0 })
    );
}

/// A ring whose size does not fit in the address space cannot be allocated.
/// The call fails, nothing is half done, and the hub stays usable.
#[cfg(target_pointer_width = "64")]
#[test]
fn an_impossible_ring_is_an_error_not_an_abort() {
    type Huge = [u8; 1 << 47];
    let mut hub: Hub<Huge> = Hub::new(HubTag(1), limits(1, u16::MAX));
    let o = options(u16::MAX, Overflow::DropOldest);
    for _ in 0..3 {
        // Each try fails the same way: no slot was used up.
        assert_eq!(hub.subscribe(o), Err(HubError::Allocation));
    }
    assert_eq!(hub.last_seq(), 0);
}

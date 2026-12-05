//! Independent Boolean-array checks for `vos-pool-any`.

use vos_pool_any::AnyPool;
use vos_pool_contract::{Alloc, Free, Pool};

#[cfg(feature = "ghost")]
const BITS: [u8; 8] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];

#[cfg(feature = "ghost")]
fn reference_alloc(mask: u8, choice: u8) -> (Alloc, u8) {
    let mut free = [false; 8];
    for (index, bit) in BITS.iter().enumerate() {
        free[index] = mask & bit != 0;
    }

    let selected = if choice < 8 && free[choice as usize] {
        Some(choice)
    } else {
        (0..8u8).find(|&id| free[id as usize])
    };

    match selected {
        Some(id) => (Alloc::Id(id), mask & !BITS[id as usize]),
        None => (Alloc::Empty, mask),
    }
}

#[cfg(feature = "ghost")]
fn reference_free(mask: u8, id: u8) -> (Free, u8) {
    if id >= 8 {
        return (Free::OutOfRange, mask);
    }
    let bit = BITS[id as usize];
    if mask & bit != 0 {
        (Free::Unchanged, mask)
    } else {
        (Free::Freed, mask | bit)
    }
}

#[test]
fn trait_shape_and_default_oracle_are_usable_without_ghost() {
    assert_eq!(AnyPool::B, 8);
    let mut state = AnyPool::init();
    for expected in 0..8u8 {
        let (actual, next) = AnyPool::alloc(state);
        assert_eq!(actual, Alloc::Id(expected));
        state = next;
    }
    assert_eq!(AnyPool::alloc(state), (Alloc::Empty, state));

    let (freed, with_zero_free) = AnyPool::free(state, 0);
    assert_eq!(freed, Free::Freed);
    assert_eq!(
        AnyPool::free(with_zero_free, 0),
        (Free::Unchanged, with_zero_free)
    );
    assert_eq!(
        AnyPool::free(with_zero_free, 255),
        (Free::OutOfRange, with_zero_free)
    );

    let (allocated, empty_again) = AnyPool::alloc(with_zero_free);
    assert_eq!(allocated, Alloc::Id(0));
    assert_eq!(AnyPool::alloc(empty_again), (Alloc::Empty, empty_again));
}

#[cfg(feature = "ghost")]
#[test]
fn every_mask_and_oracle_pair_matches_an_independent_reference() {
    use vos_pool_any::ghost::{AbsW, Image};
    use vos_pool_any::{
        vos_ghost_alloc_img, vos_ghost_alloc_out, vos_ghost_alpha_w, vos_ghost_free_img,
        vos_ghost_free_out,
    };

    assert_eq!(vos_pool_any::vos_ghost_cfg_b().v, 8);
    assert_eq!(
        vos_pool_any::vos_ghost_init(),
        Image {
            mask: 0xff,
            lastchoice: 0
        }
    );

    for raw_mask in 0u16..=255 {
        let mask = raw_mask as u8;
        for raw_choice in 0u16..=255 {
            let choice = raw_choice as u8;
            let image = Image {
                mask,
                lastchoice: choice,
            };
            let (expected_out, expected_mask) = reference_alloc(mask, choice);
            assert_eq!(
                vos_ghost_alloc_out(image),
                expected_out,
                "mask={mask:#04x}, choice={choice}"
            );
            let after = vos_ghost_alloc_img(image);
            assert_eq!(
                after,
                Image {
                    mask: expected_mask,
                    lastchoice: choice
                }
            );
            assert_eq!(vos_ghost_alpha_w(image), AbsW { w: mask });

            if let Alloc::Id(id) = expected_out {
                let returned = vos_ghost_free_out(after, id);
                assert_eq!(returned, Free::Freed);
                let restored = vos_ghost_free_img(after, id);
                assert_eq!(restored, image);
                assert_eq!(restored.mask, mask);
                assert_eq!(restored.lastchoice, choice);
            } else {
                assert_eq!(after, image);
            }
        }
    }
}

#[cfg(feature = "ghost")]
#[test]
fn free_matches_the_reference_for_every_mask_and_byte_id() {
    use vos_pool_any::ghost::{vos_ghost_free_img, vos_ghost_free_out, Image};

    for raw_mask in 0u16..=255 {
        let mask = raw_mask as u8;
        for raw_id in 0u16..=255 {
            let id = raw_id as u8;
            // Include oracle values at both pool edges, outside the pool, at the
            // target id, and at the invalid-byte boundary.
            for choice in [0, id, 7, 8, 255] {
                let image = Image {
                    mask,
                    lastchoice: choice,
                };
                let (expected_out, expected_mask) = reference_free(mask, id);
                assert_eq!(vos_ghost_free_out(image, id), expected_out);
                assert_eq!(
                    vos_ghost_free_img(image, id),
                    Image {
                        mask: expected_mask,
                        lastchoice: choice
                    },
                    "mask={mask:#04x}, id={id}, choice={choice}"
                );
            }
        }
    }
}

//! Plain reference-model tests for the public pool trait.
//!
//! The state field is private, so `matches_reference` observes a copy by
//! draining it through public `alloc` calls. Test setup uses only public
//! operations and checks every intermediate state against `[bool; 8]`; a bad
//! setup transition therefore cannot silently weaken the later exhaustive test.

use vos_pool_bitmap::{Bitmap, BitmapPool};
use vos_pool_contract::{Alloc, Free, Pool};

type P = BitmapPool;

const BITS: [u8; 8] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];

fn lowest_free(reference: &[bool; 8]) -> Option<u8> {
    (0..8u8).find(|&id| reference[id as usize])
}

/// Compare the entire public behavior of a state with an independent set model.
fn matches_reference(state: Bitmap, reference: &[bool; 8]) {
    let mut probe = state;
    let mut remaining = *reference;

    for _ in 0..8 {
        let expected = lowest_free(&remaining);
        let (actual, next) = P::alloc(probe);
        match expected {
            Some(id) => {
                assert_eq!(actual, Alloc::Id(id));
                remaining[id as usize] = false;
            }
            None => assert_eq!(actual, Alloc::Empty),
        }
        probe = next;
    }

    assert_eq!(lowest_free(&remaining), None);
    assert_eq!(P::alloc(probe), (Alloc::Empty, probe));
}

/// Build an arbitrary test state through the interface, checking each setup step.
fn state_from_mask(mask: u8) -> (Bitmap, [bool; 8]) {
    let mut state = P::init();
    let mut reference = [true; 8];
    matches_reference(state, &reference);

    // Empty the initial pool through its actual public allocator.
    for _ in 0..8 {
        let id = lowest_free(&reference).expect("the initial reference is nonempty");
        let (result, next) = P::alloc(state);
        assert_eq!(result, Alloc::Id(id));
        reference[id as usize] = false;
        state = next;
        matches_reference(state, &reference);
    }

    // Recreate the requested mask with valid frees, again checking every step.
    for id in 0..8u8 {
        if mask & BITS[id as usize] != 0 {
            let (result, next) = P::free(state, id);
            assert_eq!(result, Free::Freed);
            reference[id as usize] = true;
            state = next;
            matches_reference(state, &reference);
        }
    }

    (state, reference)
}

#[test]
fn shape_is_eight_and_init_makes_every_id_free() {
    assert_eq!(P::B, 8);
    let state = P::init();
    matches_reference(state, &[true; 8]);
}

#[test]
fn alloc_matches_the_independent_model_for_all_256_states() {
    for raw_mask in 0u16..=255 {
        let (state, mut reference) = state_from_mask(raw_mask as u8);
        let expected = lowest_free(&reference);
        let (actual, next) = P::alloc(state);

        match expected {
            Some(id) => {
                assert_eq!(actual, Alloc::Id(id));
                reference[id as usize] = false;
            }
            None => assert_eq!(actual, Alloc::Empty),
        }
        matches_reference(next, &reference);
    }
}

#[test]
fn free_matches_the_independent_model_for_every_mask_and_byte_id() {
    for raw_mask in 0u16..=255 {
        let mask = raw_mask as u8;
        for raw_id in 0u16..=255 {
            let id = raw_id as u8;
            let (state, mut reference) = state_from_mask(mask);

            let expected = if id >= P::B {
                Free::OutOfRange
            } else if reference[id as usize] {
                Free::Unchanged
            } else {
                reference[id as usize] = true;
                Free::Freed
            };

            let (actual, next) = P::free(state, id);
            assert_eq!(actual, expected, "mask={mask:#04x}, id={id}");
            matches_reference(next, &reference);
        }
    }
}

#[test]
fn allocating_then_freeing_the_lowest_id_restores_each_nonempty_mask() {
    for raw_mask in 1u16..=255 {
        let (state, mut reference) = state_from_mask(raw_mask as u8);
        let id = lowest_free(&reference).expect("nonzero mask has a free id");
        let (allocated, after_alloc) = P::alloc(state);
        assert_eq!(allocated, Alloc::Id(id));
        reference[id as usize] = false;
        matches_reference(after_alloc, &reference);

        let (freed, restored) = P::free(after_alloc, id);
        assert_eq!(freed, Free::Freed);
        reference[id as usize] = true;
        matches_reference(restored, &reference);
        assert_eq!(restored, state);
    }
}

#[cfg(feature = "ghost")]
#[test]
fn evidence_wrappers_forward_and_preserve_the_bitmap_image() {
    use vos_pool_bitmap::ghost::{AbsW, CfgB, Image};
    use vos_pool_bitmap::*;

    assert_eq!(vos_ghost_cfg_b(), CfgB { v: 8 });
    assert_eq!(vos_ghost_init(), Image { free_mask: 0xff });

    for raw_mask in 0u16..=255 {
        let mask = raw_mask as u8;
        let image = Image { free_mask: mask };
        assert_eq!(vos_ghost_alpha_w(image), AbsW { w: mask });

        let expected = if mask & 0x01 != 0 {
            Some(0)
        } else if mask & 0x02 != 0 {
            Some(1)
        } else if mask & 0x04 != 0 {
            Some(2)
        } else if mask & 0x08 != 0 {
            Some(3)
        } else if mask & 0x10 != 0 {
            Some(4)
        } else if mask & 0x20 != 0 {
            Some(5)
        } else if mask & 0x40 != 0 {
            Some(6)
        } else if mask & 0x80 != 0 {
            Some(7)
        } else {
            None
        };

        match expected {
            Some(id) => {
                assert_eq!(vos_ghost_alloc_out(image), Alloc::Id(id));
                assert_eq!(
                    vos_ghost_alloc_img(image).free_mask,
                    mask & !BITS[id as usize]
                );
            }
            None => {
                assert_eq!(vos_ghost_alloc_out(image), Alloc::Empty);
                assert_eq!(vos_ghost_alloc_img(image), image);
            }
        }

        for raw_id in 0u16..=255 {
            let id = raw_id as u8;
            let expected = if id >= 8 {
                Free::OutOfRange
            } else if mask & BITS[id as usize] != 0 {
                Free::Unchanged
            } else {
                Free::Freed
            };
            let expected_mask = if expected == Free::Freed {
                mask | BITS[id as usize]
            } else {
                mask
            };
            assert_eq!(vos_ghost_free_out(image, id), expected);
            assert_eq!(vos_ghost_free_img(image, id).free_mask, expected_mask);
        }
    }
}

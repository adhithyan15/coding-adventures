//! # `vos-pool-bitmap`: a fixed-id pool in one byte
//!
//! A set bit means its identifier is free. `init` starts with every id free;
//! `alloc` chooses and clears the lowest set bit; `free` sets one valid bit.
//! The byte stores only membership, so each abstract free set has one concrete
//! state.
//!
//! ```text
//!   bit:       7 6 5 4 3 2 1 0
//!   id:        7 6 5 4 3 2 1 0
//!   free mask: 1 0 1 1 0 0 1 1
//! ```
//!
//! The implementation is pinned to B = 8 by `vos-pool-contract`. It does not
//! inspect the resources named by ids. Its operations are by-value, total,
//! heap-free and written with fixed byte masks, so their behavior and cost do
//! not depend on an unchecked shift or a runtime bit-scan helper.
//!
//! The public state keeps its field private. The evidence-only `ghost` face
//! mirrors that field and forwards each production operation through one UFCS
//! call. Its `alpha_w` projection exposes the mask for the Warrant decoder; the
//! `ghost` feature is absent from an ordinary build.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use vos_pool_contract::{Alloc, Free, Pool};

/// The pool's one-byte bitmap. Bit `i` is set exactly when id `i` is free.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    free_mask: u8,
}

/// Marker type that implements the fixed `B = 8` pool interface.
pub struct BitmapPool;

// The contract shape is fixed. Keep this compile-time check next to its impl.
const _: () = assert!(BitmapPool::B == 8);

/// Add one known-valid id to the free set, preserving every other bit.
const fn free_bit(state: Bitmap, bit: u8) -> (Free, Bitmap) {
    if state.free_mask & bit != 0 {
        (Free::Unchanged, state)
    } else {
        (
            Free::Freed,
            Bitmap {
                free_mask: state.free_mask | bit,
            },
        )
    }
}

impl Pool for BitmapPool {
    type State = Bitmap;

    const B: u8 = 8;

    /// Every identifier starts in the free set: `1111_1111`.
    fn init() -> Bitmap {
        Bitmap { free_mask: 0xff }
    }

    /// Return the lowest free id and clear exactly its bit.
    fn alloc(state: Bitmap) -> (Alloc, Bitmap) {
        let mask = state.free_mask;

        if mask & 0x01 != 0 {
            return (
                Alloc::Id(0),
                Bitmap {
                    free_mask: mask & !0x01,
                },
            );
        }
        if mask & 0x02 != 0 {
            return (
                Alloc::Id(1),
                Bitmap {
                    free_mask: mask & !0x02,
                },
            );
        }
        if mask & 0x04 != 0 {
            return (
                Alloc::Id(2),
                Bitmap {
                    free_mask: mask & !0x04,
                },
            );
        }
        if mask & 0x08 != 0 {
            return (
                Alloc::Id(3),
                Bitmap {
                    free_mask: mask & !0x08,
                },
            );
        }
        if mask & 0x10 != 0 {
            return (
                Alloc::Id(4),
                Bitmap {
                    free_mask: mask & !0x10,
                },
            );
        }
        if mask & 0x20 != 0 {
            return (
                Alloc::Id(5),
                Bitmap {
                    free_mask: mask & !0x20,
                },
            );
        }
        if mask & 0x40 != 0 {
            return (
                Alloc::Id(6),
                Bitmap {
                    free_mask: mask & !0x40,
                },
            );
        }
        if mask & 0x80 != 0 {
            return (
                Alloc::Id(7),
                Bitmap {
                    free_mask: mask & !0x80,
                },
            );
        }

        (Alloc::Empty, state)
    }

    /// Return one valid id to the free set; all invalid bytes are no-ops.
    fn free(state: Bitmap, id: u8) -> (Free, Bitmap) {
        match id {
            0 => free_bit(state, 0x01),
            1 => free_bit(state, 0x02),
            2 => free_bit(state, 0x04),
            3 => free_bit(state, 0x08),
            4 => free_bit(state, 0x10),
            5 => free_bit(state, 0x20),
            6 => free_bit(state, 0x40),
            7 => free_bit(state, 0x80),
            _ => (Free::OutOfRange, state),
        }
    }
}

/// Evidence-only state image and forwarding face (VOS02 SH13, SH17, SH18).
#[cfg(feature = "ghost")]
pub mod ghost {
    use super::{Bitmap, BitmapPool};
    use vos_pool_contract::{Alloc, Free, Pool};

    /// Public-field mirror of the production state for the generated harness.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct Image {
        pub free_mask: u8,
    }

    /// One-word interim abstraction consumed by the Warrant `dec` model.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct AbsW {
        pub w: u8,
    }

    /// One-word record for the trait's fixed shape constant.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct CfgB {
        pub v: u8,
    }

    /// `init`, represented as the evidence state image.
    pub fn vos_ghost_init() -> Image {
        let Bitmap { free_mask } = <BitmapPool as Pool>::init();
        Image { free_mask }
    }

    /// `alloc`, first projection: its enum result.
    pub fn vos_ghost_alloc_out(state: Image) -> Alloc {
        let (out, Bitmap { free_mask: _ }) = <BitmapPool as Pool>::alloc(Bitmap {
            free_mask: state.free_mask,
        });
        out
    }

    /// `alloc`, second projection: its successor image.
    pub fn vos_ghost_alloc_img(state: Image) -> Image {
        let (_, Bitmap { free_mask }) = <BitmapPool as Pool>::alloc(Bitmap {
            free_mask: state.free_mask,
        });
        Image { free_mask }
    }

    /// `free`, first projection: its enum result.
    pub fn vos_ghost_free_out(state: Image, id: u8) -> Free {
        let (out, Bitmap { free_mask: _ }) = <BitmapPool as Pool>::free(
            Bitmap {
                free_mask: state.free_mask,
            },
            id,
        );
        out
    }

    /// `free`, second projection: its successor image.
    pub fn vos_ghost_free_img(state: Image, id: u8) -> Image {
        let (_, Bitmap { free_mask }) = <BitmapPool as Pool>::free(
            Bitmap {
                free_mask: state.free_mask,
            },
            id,
        );
        Image { free_mask }
    }

    /// Read the image's byte for Warrant's Boolean-field decoder.
    pub fn vos_ghost_alpha_w(state: Image) -> AbsW {
        let Image { free_mask } = state;
        AbsW { w: free_mask }
    }

    /// Read the fixed contract configuration from the production trait.
    pub fn vos_ghost_cfg_b() -> CfgB {
        CfgB {
            v: <BitmapPool as Pool>::B,
        }
    }
}

#[cfg(feature = "ghost")]
pub use ghost::{
    vos_ghost_alloc_img, vos_ghost_alloc_out, vos_ghost_alpha_w, vos_ghost_cfg_b,
    vos_ghost_free_img, vos_ghost_free_out, vos_ghost_init,
};

//! # `vos-pool-any`: every safe pool allocation choice, for evidence only
//!
//! The state is a free-id bitmap plus a private full-byte oracle register.
//! Allocation uses the oracle when it names a free id, otherwise it falls
//! back to the lowest free id. Both operations preserve the raw register.
//! This crate exists to exercise the safety contract over every allowed
//! choice; it is not a shippable allocator.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use vos_pool_contract::{Alloc, Free, Pool};

/// One-byte free-id bitmap and full-byte allocation oracle.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// Bit `i` is set exactly when identifier `i` is free.
    mask: u8,
    /// Raw oracle byte, never normalized by an operation.
    lastchoice: u8,
}

/// Marker implementing the evidence-only any tier of the fixed pool contract.
pub struct AnyPool;

const _: () = assert!(AnyPool::B == 8);

const fn bit_for(id: u8) -> Option<u8> {
    match id {
        0 => Some(0x01),
        1 => Some(0x02),
        2 => Some(0x04),
        3 => Some(0x08),
        4 => Some(0x10),
        5 => Some(0x20),
        6 => Some(0x40),
        7 => Some(0x80),
        _ => None,
    }
}

fn lowest_available(mask: u8) -> Option<(u8, u8)> {
    if mask & 0x01 != 0 {
        return Some((0, 0x01));
    }
    if mask & 0x02 != 0 {
        return Some((1, 0x02));
    }
    if mask & 0x04 != 0 {
        return Some((2, 0x04));
    }
    if mask & 0x08 != 0 {
        return Some((3, 0x08));
    }
    if mask & 0x10 != 0 {
        return Some((4, 0x10));
    }
    if mask & 0x20 != 0 {
        return Some((5, 0x20));
    }
    if mask & 0x40 != 0 {
        return Some((6, 0x40));
    }
    if mask & 0x80 != 0 {
        return Some((7, 0x80));
    }
    None
}

fn free_bit(state: State, bit: u8) -> (Free, State) {
    if state.mask & bit != 0 {
        (Free::Unchanged, state)
    } else {
        (
            Free::Freed,
            State {
                mask: state.mask | bit,
                ..state
            },
        )
    }
}

impl Pool for AnyPool {
    type State = State;

    const B: u8 = 8;

    /// Start with all eight ids free and the raw oracle at zero.
    fn init() -> State {
        State {
            mask: 0xff,
            lastchoice: 0,
        }
    }

    /// Use a free oracle choice or fall back to the lowest free id.
    fn alloc(state: State) -> (Alloc, State) {
        if state.mask == 0 {
            return (Alloc::Empty, state);
        }

        let selected = match bit_for(state.lastchoice) {
            Some(bit) if state.mask & bit != 0 => Some((state.lastchoice, bit)),
            _ => lowest_available(state.mask),
        };
        match selected {
            Some((id, bit)) => (
                Alloc::Id(id),
                State {
                    mask: state.mask & !bit,
                    ..state
                },
            ),
            None => (Alloc::Empty, state),
        }
    }

    /// Return one valid id to the free set, preserving the raw oracle byte.
    fn free(state: State, id: u8) -> (Free, State) {
        match bit_for(id) {
            Some(bit) => free_bit(state, bit),
            None => (Free::OutOfRange, state),
        }
    }
}

/// Evidence-only image and wrappers (VOS02 SH13, SH17, SH18).
#[cfg(feature = "ghost")]
pub mod ghost {
    use super::{AnyPool, State};
    use vos_pool_contract::{Alloc, Free, Pool};

    /// Public-field mirror of the exact implementation state shape.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct Image {
        pub mask: u8,
        pub lastchoice: u8,
    }

    /// One-byte abstraction consumed by the Warrant decoder.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct AbsW {
        pub w: u8,
    }

    /// One-byte record for the contract's fixed shape constant.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct CfgB {
        pub v: u8,
    }

    /// `init`, represented as the exact public image.
    pub fn vos_ghost_init() -> Image {
        let State { mask, lastchoice } = <AnyPool as Pool>::init();
        Image { mask, lastchoice }
    }

    /// Allocation's result projection.
    pub fn vos_ghost_alloc_out(state: Image) -> Alloc {
        let (
            out,
            State {
                mask: _,
                lastchoice: _,
            },
        ) = <AnyPool as Pool>::alloc(State {
            mask: state.mask,
            lastchoice: state.lastchoice,
        });
        out
    }

    /// Allocation's successor projection, forwarding the oracle byte unchanged.
    pub fn vos_ghost_alloc_img(state: Image) -> Image {
        let (_, State { mask, lastchoice }) = <AnyPool as Pool>::alloc(State {
            mask: state.mask,
            lastchoice: state.lastchoice,
        });
        Image { mask, lastchoice }
    }

    /// Free's result projection.
    pub fn vos_ghost_free_out(state: Image, id: u8) -> Free {
        let (
            out,
            State {
                mask: _,
                lastchoice: _,
            },
        ) = <AnyPool as Pool>::free(
            State {
                mask: state.mask,
                lastchoice: state.lastchoice,
            },
            id,
        );
        out
    }

    /// Free's successor projection, forwarding the oracle byte unchanged.
    pub fn vos_ghost_free_img(state: Image, id: u8) -> Image {
        let (_, State { mask, lastchoice }) = <AnyPool as Pool>::free(
            State {
                mask: state.mask,
                lastchoice: state.lastchoice,
            },
            id,
        );
        Image { mask, lastchoice }
    }

    /// Abstraction drops the oracle and keeps the bitmap.
    pub fn vos_ghost_alpha_w(state: Image) -> AbsW {
        let Image {
            mask,
            lastchoice: _,
        } = state;
        AbsW { w: mask }
    }

    /// Read the shape constant from the contract implementation.
    pub fn vos_ghost_cfg_b() -> CfgB {
        CfgB {
            v: <AnyPool as Pool>::B,
        }
    }
}

#[cfg(feature = "ghost")]
pub use ghost::{
    vos_ghost_alloc_img, vos_ghost_alloc_out, vos_ghost_alpha_w, vos_ghost_cfg_b,
    vos_ghost_free_img, vos_ghost_free_out, vos_ghost_init,
};

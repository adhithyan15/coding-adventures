//! # `vos-uart-poll`: direct-FIFO UART console driver
//!
//! The poll-mode implementation of [`vos_uart_contract::Uart`]: each FIFO is
//! a full flag plus the whole byte, kept in the X1 alphabet by
//! construction. Operations are by-value, total, heap-free and branch on
//! flags only, so their behavior and cost do not depend on unchecked shifts
//! or runtime helpers.
//!
//! The implementation is pinned to depth-1 FIFOs by `vos-uart-contract`. It
//! does not invent, drop, or reorder bytes: a full FIFO refuses `put` with
//! `TxFull`, a full RX queue reports `RxOverrun` with the sticky flag, and
//! out-of-alphabet bytes are `OutOfRange` with no state change.
//!
//! The public state keeps its fields private. The evidence-only `ghost` face
//! mirrors those fields and forwards each production operation through one
//! UFCS call. Its `alpha_w` projection exposes the state for the Warrant
//! decoder; the `ghost` feature is absent from an ordinary build.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use vos_uart_contract::{GetReply, PutReply, RxReply, Uart, UartCmd};

/// The driver's FIFOs: one TX slot and one RX slot plus the sticky overrun.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PollState {
    tx_full: bool,
    tx_byte: u8,
    rx_full: bool,
    rx_byte: u8,
    overrun: bool,
}

/// Marker type that implements the reduced UART driver interface.
pub struct UartPoll;

impl Uart for UartPoll {
    type State = PollState;

    fn init() -> Self::State {
        PollState {
            tx_full: false,
            tx_byte: 0,
            rx_full: false,
            rx_byte: 0,
            overrun: false,
        }
    }

    fn put(state: Self::State, byte: u8) -> (PutReply, Self::State) {
        if byte >= 4 {
            (PutReply::OutOfRange, state)
        } else if state.tx_full {
            (PutReply::TxFull, state)
        } else {
            (
                PutReply::Accepted,
                PollState {
                    tx_full: true,
                    tx_byte: byte,
                    ..state
                },
            )
        }
    }

    fn on_tx_ready(state: Self::State) -> (UartCmd, Self::State) {
        if !state.tx_full {
            (UartCmd::NoEmit, state)
        } else {
            (
                UartCmd::Emit(state.tx_byte),
                PollState {
                    tx_full: false,
                    tx_byte: 0,
                    ..state
                },
            )
        }
    }

    fn on_rx(state: Self::State, byte: u8) -> (RxReply, Self::State) {
        if byte >= 4 {
            (RxReply::RxOutOfRange, state)
        } else if state.rx_full {
            (
                RxReply::RxOverrun,
                PollState {
                    overrun: true,
                    ..state
                },
            )
        } else {
            (
                RxReply::RxAccepted,
                PollState {
                    rx_full: true,
                    rx_byte: byte,
                    ..state
                },
            )
        }
    }

    fn get(state: Self::State) -> (GetReply, Self::State) {
        if !state.rx_full {
            (GetReply::RxEmpty, state)
        } else {
            (
                GetReply::Got(state.rx_byte),
                PollState {
                    rx_full: false,
                    rx_byte: 0,
                    ..state
                },
            )
        }
    }
}

/// Evidence-only mirror of the private driver state.
///
/// The ghost face exists so the generated evidence harness can build states,
/// project them, and reach every production transition through one UFCS call
/// per operation. It is compiled only with the `ghost` feature, which never
/// ships in a `class image` profile.
#[cfg(feature = "ghost")]
pub mod ghost {
    use super::{PollState, UartPoll};
    use vos_uart_contract::Uart as _;

    /// Public mirror of [`PollState`].
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct Image {
        pub txf: bool,
        pub txv: u8,
        pub rxf: bool,
        pub rxv: u8,
        pub overrun: bool,
    }

    /// Public mirror of the abstraction wrapper.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct AbsW {
        pub txf: bool,
        pub txv: u8,
        pub rxf: bool,
        pub rxv: u8,
        pub overrun: bool,
    }

    fn of(state: PollState) -> Image {
        Image {
            txf: state.tx_full,
            txv: state.tx_byte,
            rxf: state.rx_full,
            rxv: state.rx_byte,
            overrun: state.overrun,
        }
    }

    fn to(state: Image) -> PollState {
        PollState {
            tx_full: state.txf,
            tx_byte: state.txv,
            rx_full: state.rxf,
            rx_byte: state.rxv,
            overrun: state.overrun,
        }
    }

    /// Build the image the abstract state denotes.
    pub fn vos_ghost_build(txf: bool, txv: u8, rxf: bool, rxv: u8, overrun: bool) -> Image {
        Image {
            txf,
            txv,
            rxf,
            rxv,
            overrun,
        }
    }

    /// Project the image to its abstraction wrapper.
    pub fn vos_ghost_alpha_w(s: Image) -> AbsW {
        AbsW {
            txf: s.txf,
            txv: s.txv,
            rxf: s.rxf,
            rxv: s.rxv,
            overrun: s.overrun,
        }
    }

    /// The empty driver state as an image.
    pub fn vos_ghost_init() -> Image {
        of(UartPoll::init())
    }

    /// Queue one byte for transmit.
    pub fn vos_ghost_put(s: Image, b: u8) -> (vos_uart_contract::PutReply, Image) {
        let (r, n) = UartPoll::put(to(s), b);
        (r, of(n))
    }

    /// Drain one byte to the wire as a command.
    pub fn vos_ghost_on_tx_ready(s: Image) -> (vos_uart_contract::UartCmd, Image) {
        let (r, n) = UartPoll::on_tx_ready(to(s));
        (r, of(n))
    }

    /// Accept one byte from the wire.
    pub fn vos_ghost_on_rx(s: Image, b: u8) -> (vos_uart_contract::RxReply, Image) {
        let (r, n) = UartPoll::on_rx(to(s), b);
        (r, of(n))
    }

    /// Take the oldest received byte.
    pub fn vos_ghost_get(s: Image) -> (vos_uart_contract::GetReply, Image) {
        let (r, n) = UartPoll::get(to(s));
        (r, of(n))
    }
}

#[cfg(feature = "ghost")]
pub use ghost::{
    vos_ghost_alpha_w, vos_ghost_build, vos_ghost_get, vos_ghost_init, vos_ghost_on_rx,
    vos_ghost_on_tx_ready, vos_ghost_put,
};

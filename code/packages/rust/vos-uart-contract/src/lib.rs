//! # `vos-uart-contract`: the reduced UART interface (VOS-C20c)
//!
//! This contract crate owns the public Rust trait and the Warrant model that
//! states its console-driver semantics. It contains no UART implementation.
//! The first instance fixes depth-2 FIFOs over a 2-bit byte alphabet
//! (values 0..3); swaps, drops, and inventions inside the alphabet are all
//! observable, and the shipped alphabet is full `u8`.
//!
//! ## Operations
//!
//! ```text
//! init()              -> State
//! put(s, byte)        -> (PutReply, State)
//! on_tx_ready(s)      -> (UartCmd, State)
//! on_rx(s, byte)      -> (RxReply, State)
//! get(s)              -> (GetReply, State)
//! ```
//!
//! Each operation is deterministic, by-value, and total over invariant states
//! and its complete input domain. A full FIFO refuses `put` with `TxFull` and
//! a full RX queue reports `RxOverrun` (sticky): no byte is ever dropped
//! silently. `on_tx_ready` is the only operation that returns a wire command.
//! The Warrant lemmas are contract-model checks, not evidence about an
//! implementation or compiled code.

#![no_std]
#![forbid(unsafe_code)]
#![forbid(clippy::arithmetic_side_effects)]

/// The answer to `put`: the byte was accepted, a full FIFO refused it, or
/// the byte is outside the reduced alphabet. Refusals preserve the state.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PutReply {
    Accepted,
    TxFull,
    OutOfRange,
}

/// The answer to `get`: the oldest RX byte, or the empty queue with the
/// state unchanged.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GetReply {
    Got(u8),
    RxEmpty,
}

/// The answer to `on_rx`: the byte was queued, a full FIFO refused it (and
/// set the sticky overrun flag), or the byte is outside the reduced
/// alphabet.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RxReply {
    RxAccepted,
    RxOverrun,
    RxOutOfRange,
}

/// The wire command `on_tx_ready` returns: emit one byte, or nothing to send.
/// The closed command enum of VOS21 section 1: no variant carries an address.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UartCmd {
    Emit(u8),
    NoEmit,
}

/// The reduced UART driver interface: 2-deep TX and RX FIFOs plus flags.
pub trait Uart {
    /// The driver state (FIFOs plus flags).
    type State: Copy + PartialEq;

    /// Both FIFOs empty, flags clear, no overrun.
    fn init() -> Self::State;

    /// Queue one byte for transmit, or refuse with `TxFull`.
    fn put(state: Self::State, byte: u8) -> (PutReply, Self::State);

    /// Drain one byte to the wire as a command, or `NoEmit` when empty.
    fn on_tx_ready(state: Self::State) -> (UartCmd, Self::State);

    /// Accept one byte from the wire, or refuse with `RxOverrun`.
    fn on_rx(state: Self::State, byte: u8) -> (RxReply, Self::State);

    /// Take the oldest received byte, or `RxEmpty`.
    fn get(state: Self::State) -> (GetReply, Self::State);
}

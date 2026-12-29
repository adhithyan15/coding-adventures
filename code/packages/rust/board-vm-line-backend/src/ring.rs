//! # The receive ring
//!
//! A UART receives whether or not anyone is reading, and its hardware buffer
//! is small. So an interrupt moves each byte, as it arrives, into this ring,
//! and the protocol loop takes bytes out when it gets to them.
//!
//! One producer (the interrupt) and one consumer (the loop). It uses atomic
//! **loads and stores only**: no compare-and-swap, which the Pico's
//! `thumbv6m` core does not have, and no lock, which an interrupt handler
//! must not wait on. `head` is written only by the producer and `tail` only
//! by the consumer. Both count for ever and wrap; their difference is the
//! number of bytes waiting.
//!
//! ```text
//!        tail                 head
//!         v                    v
//!   [ . . a b c d e f g h i j . . . ]     head - tail = 10 bytes waiting
//! ```
//!
//! **Losing bytes.** If the ring is full, or the hardware says it overran, the
//! stream has a hole in it. The consumer then throws away what it holds, skips
//! to the next frame delimiter (a zero byte), and delivers that delimiter. The
//! server therefore sees the broken frame *end*, rejects it, and reports it,
//! instead of gluing its first half to the next one.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

/// A single-producer, single-consumer byte ring of `N` bytes, `N` a power of
/// two. Two consumers would garble the stream (they could not corrupt memory).
pub struct RxRing<const N: usize> {
    bytes: [AtomicU8; N],
    head: AtomicUsize,
    tail: AtomicUsize,
    /// Losses so far; written by the producer only.
    losses: AtomicUsize,
    /// Losses the consumer has acted on; written by the consumer only.
    seen: AtomicUsize,
    /// The consumer is skipping to a delimiter; consumer only.
    skipping: AtomicBool,
}

impl<const N: usize> RxRing<N> {
    /// Checked when a ring of this size is built.
    const SIZE_IS_A_POWER_OF_TWO: () = assert!(N.is_power_of_two());

    pub const fn new() -> Self {
        #[allow(clippy::let_unit_value)]
        let () = Self::SIZE_IS_A_POWER_OF_TWO;
        Self {
            bytes: [const { AtomicU8::new(0) }; N],
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            losses: AtomicUsize::new(0),
            seen: AtomicUsize::new(0),
            skipping: AtomicBool::new(false),
        }
    }

    /// Producer: store a received byte. A byte that does not fit is a loss.
    pub fn push(&self, byte: u8) {
        let head = self.head.load(Ordering::Relaxed);
        if head.wrapping_sub(self.tail.load(Ordering::Acquire)) >= N {
            self.overrun();
            return;
        }
        self.bytes[head & (N - 1)].store(byte, Ordering::Relaxed);
        self.head.store(head.wrapping_add(1), Ordering::Release);
    }

    /// Producer: the hardware lost bytes before they reached [`Self::push`].
    pub fn overrun(&self) {
        let losses = self.losses.load(Ordering::Relaxed);
        self.losses.store(losses.wrapping_add(1), Ordering::Release);
    }

    /// How many losses have happened, for reporting.
    pub fn losses(&self) -> usize {
        self.losses.load(Ordering::Acquire)
    }

    /// Consumer: the next byte of the stream, if one is ready.
    pub fn pop(&self) -> Option<u8> {
        // Bounded: at most every byte the ring can hold is skipped per call.
        for _ in 0..=N {
            // `head` before `losses`: a loss that happened before a byte below
            // `head` was stored is then certainly visible.
            let head = self.head.load(Ordering::Acquire);
            let losses = self.losses.load(Ordering::Acquire);
            if losses != self.seen.load(Ordering::Relaxed) {
                self.seen.store(losses, Ordering::Relaxed);
                self.skipping.store(true, Ordering::Relaxed);
                self.tail.store(head, Ordering::Release);
                continue;
            }
            let tail = self.tail.load(Ordering::Relaxed);
            if tail == head {
                return None;
            }
            let byte = self.bytes[tail & (N - 1)].load(Ordering::Relaxed);
            self.tail.store(tail.wrapping_add(1), Ordering::Release);
            if !self.skipping.load(Ordering::Relaxed) {
                return Some(byte);
            }
            if byte == 0 {
                self.skipping.store(false, Ordering::Relaxed);
                return Some(0);
            }
        }
        None
    }
}

impl<const N: usize> Default for RxRing<N> {
    fn default() -> Self {
        Self::new()
    }
}

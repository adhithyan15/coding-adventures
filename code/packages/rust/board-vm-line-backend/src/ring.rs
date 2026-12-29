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
//!
//! **The interrupt's duty.** A loss marks a hole *after* everything pushed so
//! far. So an interrupt handler first pushes every byte the hardware still
//! holds from before the hole, and only then calls [`RxRing::overrun`].
//! Reporting first would leave the older bytes on the far side of the mark,
//! where they would be glued to what follows the hole.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

/// Where inside [`RxRing::pop`] a [`PopHook`] is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopPoint {
    /// Before the first read of `losses`.
    BeforeLosses,
    /// After it, before `head` is read.
    BeforeHead,
    /// After `head`, before `losses` is read again.
    BeforeSecondLosses,
    /// After both reads, before anything is done about them.
    AfterSecondLosses,
}

/// A seam for tests: code that runs where an interrupt could. A test hook
/// pushes into the ring it is handed, and so chooses the interleaving. The
/// ring an image builds has [`NoHook`], which costs nothing.
pub trait PopHook: Sized {
    fn at<const N: usize>(&self, point: PopPoint, ring: &RxRing<N, Self>);
}

/// No hook.
pub struct NoHook;

impl PopHook for NoHook {
    fn at<const N: usize>(&self, _: PopPoint, _: &RxRing<N, Self>) {}
}

/// A single-producer, single-consumer byte ring of `N` bytes, `N` a power of
/// two. Two consumers would garble the stream (they could not corrupt memory).
pub struct RxRing<const N: usize, H = NoHook> {
    bytes: [AtomicU8; N],
    head: AtomicUsize,
    tail: AtomicUsize,
    /// Losses so far; written by the producer only.
    losses: AtomicUsize,
    /// Losses the consumer has acted on; written by the consumer only.
    seen: AtomicUsize,
    /// The consumer is skipping to a delimiter; consumer only.
    skipping: AtomicBool,
    hook: H,
}

impl<const N: usize> RxRing<N> {
    pub const fn new() -> Self {
        Self::with_hook(NoHook)
    }
}

impl<const N: usize, H: PopHook> RxRing<N, H> {
    /// Checked when a ring of this size is built.
    const SIZE_IS_A_POWER_OF_TWO: () = assert!(N.is_power_of_two());

    /// A ring that calls `hook` inside [`Self::pop`]. For tests.
    pub const fn with_hook(hook: H) -> Self {
        #[allow(clippy::let_unit_value)]
        let () = Self::SIZE_IS_A_POWER_OF_TWO;
        Self {
            bytes: [const { AtomicU8::new(0) }; N],
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            losses: AtomicUsize::new(0),
            seen: AtomicUsize::new(0),
            skipping: AtomicBool::new(false),
            hook,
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
    ///
    /// Call this **after** pushing every byte received before the loss (drain
    /// the hardware FIFO first, then report).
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
            // `losses`, `head`, `losses` again, and use `head` only if no
            // loss was reported in between. Neither single order works:
            // `head` first can discard up to a mark older than the hole, and
            // `losses` first can read a `head` that already covers bytes from
            // beyond a hole it has not heard of.
            self.hook.at(PopPoint::BeforeLosses, self);
            let losses = self.losses.load(Ordering::Acquire);
            self.hook.at(PopPoint::BeforeHead, self);
            let head = self.head.load(Ordering::Acquire);
            self.hook.at(PopPoint::BeforeSecondLosses, self);
            let again = self.losses.load(Ordering::Acquire);
            self.hook.at(PopPoint::AfterSecondLosses, self);
            if losses != again {
                continue;
            }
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

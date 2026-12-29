//! # The interrupt against the reader, at every point they can meet
//!
//! The producer is an interrupt: it can run between any two loads the consumer
//! makes. The ring takes a hook at those points, so a test can choose where
//! each producer step happens, and try every choice.
//!
//! **The invariant.** Split what the consumer delivers at the zero bytes. Each
//! piece must be the start of *one* frame the producer sent: the whole frame,
//! or a cut one that the server will reject. A piece holding bytes of two
//! frames, or of one frame with its middle missing, is two halves glued
//! together.

use std::cell::Cell;

use board_vm_line_backend::{PopHook, PopPoint, RxRing};

#[derive(Debug, Clone, Copy)]
enum Step {
    Push(u8),
    /// The hardware lost bytes here.
    Overrun,
}

use Step::{Overrun, Push};

fn run<const N: usize, H: PopHook>(ring: &RxRing<N, H>, step: Step) {
    match step {
        Push(byte) => ring.push(byte),
        Overrun => ring.overrun(),
    }
}

/// Runs `script[i]` at the `at[i]`-th hook call.
struct Scheduled<'a> {
    script: &'a [Step],
    at: &'a [usize],
    calls: Cell<usize>,
    next: Cell<usize>,
}

impl PopHook for Scheduled<'_> {
    fn at<const N: usize>(&self, _: PopPoint, ring: &RxRing<N, Self>) {
        let call = self.calls.replace(self.calls.get() + 1);
        while self.next.get() < self.script.len() && self.at[self.next.get()] <= call {
            run(ring, self.script[self.next.replace(self.next.get() + 1)]);
        }
    }
}

/// Every non-decreasing list of `len` hook calls below `limit`.
fn schedules(len: usize, limit: usize, mut visit: impl FnMut(&[usize])) {
    let mut at = vec![0; len];
    loop {
        visit(&at);
        let Some(index) = (0..len).rev().find(|&index| at[index] + 1 < limit) else {
            return;
        };
        let value = at[index] + 1;
        at[index..].fill(value);
    }
}

fn check(delivered: &[u8], frames: &[&[u8]], context: &str) {
    for piece in delivered.split_inclusive(|&byte| byte == 0) {
        let body = piece.strip_suffix(&[0]).unwrap_or(piece);
        assert!(
            body.is_empty() || frames.iter().any(|frame| frame.starts_with(body)),
            "{context}: glued {piece:?} in {delivered:?}"
        );
    }
}

/// `before` is waiting when the reader starts; `script` happens during it.
fn every_interleaving<const N: usize>(before: &[Step], script: &[Step], frames: &[&[u8]]) {
    const CALLS: usize = 32;
    schedules(script.len(), CALLS, |at| {
        let ring = RxRing::<N, _>::with_hook(Scheduled {
            script,
            at,
            calls: Cell::new(0),
            next: Cell::new(0),
        });
        before.iter().for_each(|&step| run(&ring, step));
        let mut delivered = Vec::new();
        for _ in 0..CALLS {
            delivered.extend(ring.pop());
        }
        delivered.extend(std::iter::from_fn(|| ring.pop()));
        let context = format!("{at:?}");
        check(&delivered, frames, &context);

        // And the stream is whole again afterwards.
        for byte in [0, 90, 91, 0] {
            ring.push(byte);
            delivered.extend(std::iter::from_fn(|| ring.pop()));
        }
        assert!(
            delivered.ends_with(&[90, 91, 0]),
            "{context}: {delivered:?}"
        );
    });
}

const FRAMES: [&[u8]; 7] = [
    &[1, 2],
    &[11, 12, 13],
    &[21],
    &[90, 91],
    &[3, 4],
    &[0xc1, 0xc2, 0xc3],
    &[0xd8, 0xd9],
];

/// The interrupt ends one frame, starts the next and then finds an overrun,
/// all while the reader is between its loads.
#[test]
fn a_loss_reported_while_reading_never_glues_frames() {
    every_interleaving::<16>(
        &[Push(1)],
        &[Push(2), Push(0), Push(11), Overrun, Push(13)],
        &FRAMES,
    );
    every_interleaving::<16>(
        &[Push(1), Push(2)],
        &[Push(0), Push(11), Overrun, Push(0), Push(21)],
        &FRAMES,
    );
}

/// Two losses in one read, and a ring small enough to overflow by itself.
#[test]
fn repeated_losses_and_a_full_ring_never_glue_frames() {
    every_interleaving::<16>(
        &[Push(11)],
        &[Overrun, Push(0), Push(21), Overrun, Push(0)],
        &FRAMES,
    );
    every_interleaving::<4>(
        &[Push(1), Push(2), Push(0)],
        &[Push(11), Push(12), Push(13), Push(0), Push(21)],
        &FRAMES,
    );
}

/// The reviewer's probe: the interrupt stores the end of one frame and the
/// start of the next, finds an overrun, and stores the next frame, all at one
/// point of one read. At every such point.
#[test]
fn a_whole_interrupt_at_any_one_point_never_glues_frames() {
    let script = [
        Push(3),
        Push(4),
        Push(0),
        Push(0xc1),
        Push(0xc2),
        Overrun,
        Push(0xd8),
        Push(0xd9),
        Push(0),
    ];
    for call in 0..32 {
        let at = [call; 9];
        let ring = RxRing::<16, _>::with_hook(Scheduled {
            script: &script,
            at: &at,
            calls: Cell::new(0),
            next: Cell::new(0),
        });
        let mut delivered = Vec::new();
        for _ in 0..32 {
            delivered.extend(ring.pop());
        }
        check(&delivered, &FRAMES, &format!("at call {call}"));
    }
}

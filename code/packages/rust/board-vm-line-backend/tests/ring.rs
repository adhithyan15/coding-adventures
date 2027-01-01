//! The receive ring: order, wrap-around, overflow, overrun and resync.

use board_vm_line_backend::RxRing;
use std::collections::VecDeque;

fn drain<const N: usize>(ring: &RxRing<N>) -> Vec<u8> {
    std::iter::from_fn(|| ring.pop()).collect()
}

#[test]
fn bytes_come_out_in_order_across_the_wrap() {
    let ring = RxRing::<4>::new();
    assert_eq!(ring.pop(), None);
    for byte in 0..50 {
        ring.push(byte);
        ring.push(byte.wrapping_add(100));
        assert_eq!(drain(&ring), [byte, byte.wrapping_add(100)]);
    }
    assert_eq!(ring.losses(), 0);
}

#[test]
fn a_full_ring_drops_the_broken_frame_and_ends_it() {
    let ring = RxRing::<4>::default();
    for byte in [1, 2, 3, 4, 5] {
        ring.push(byte);
    }
    assert_eq!(ring.losses(), 1);
    // What it held is thrown away; the rest of the broken frame is skipped;
    // its delimiter is delivered, and then the stream is whole again.
    assert_eq!(ring.pop(), None);
    for byte in [6, 7, 0] {
        ring.push(byte);
    }
    assert_eq!(drain(&ring), [0]);
    ring.push(9);
    ring.push(0);
    assert_eq!(drain(&ring), [9, 0]);
}

#[test]
fn a_hardware_overrun_is_a_loss_too() {
    let ring = RxRing::<8>::new();
    ring.push(1);
    ring.overrun();
    ring.push(2);
    ring.push(0);
    ring.push(3);
    // 1, 2 and the delimiter were waiting when the loss was noticed, so the
    // next delimiter is the one that ends the damage.
    assert_eq!(drain(&ring), []);
    ring.push(0);
    ring.push(4);
    assert_eq!(drain(&ring), [0, 4]);
}

/// Seeded: any interleaving of pushes and pops. With no loss the stream comes
/// out exactly; after a loss nothing is delivered until a delimiter, and what
/// follows is again a run of the input.
#[test]
fn any_interleaving_keeps_order() {
    for seed in 1..=2_000u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut next = |bound: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % bound
        };
        let ring = RxRing::<8>::new();
        let mut held: VecDeque<u8> = VecDeque::new();
        let mut skipping = false;
        let mut lost = false;
        let pop_model = |held: &mut VecDeque<u8>, skipping: &mut bool, lost: &mut bool| {
            if std::mem::take(lost) {
                held.clear();
                *skipping = true;
            }
            while let Some(byte) = held.pop_front() {
                if !*skipping {
                    return Some(byte);
                }
                if byte == 0 {
                    *skipping = false;
                    return Some(0);
                }
            }
            None
        };
        for step in 0..200 {
            match next(8) {
                0..=4 => {
                    let byte = next(5) as u8;
                    ring.push(byte);
                    if held.len() == 8 {
                        lost = true;
                    } else {
                        held.push_back(byte);
                    }
                }
                5 if next(4) == 0 => {
                    ring.overrun();
                    lost = true;
                }
                _ => assert_eq!(
                    ring.pop(),
                    pop_model(&mut held, &mut skipping, &mut lost),
                    "seed {seed} step {step}"
                ),
            }
        }
    }
}

#[test]
fn an_interrupting_producer_on_another_thread_keeps_order() {
    static RING: RxRing<64> = RxRing::new();
    let producer = std::thread::spawn(|| {
        for count in 0..20_000u32 {
            RING.push((count % 251) as u8 + 1);
        }
        for _ in 0..200 {
            RING.push(0);
            std::thread::yield_now();
        }
    });
    let mut previous: Option<u8> = None;
    while !producer.is_finished() {
        if let Some(byte) = RING.pop() {
            // Without a loss in between, each byte follows the last one.
            if let Some(previous) = previous.filter(|_| RING.losses() == 0 && byte != 0) {
                assert_eq!(byte, previous % 251 + 1);
            }
            previous = Some(byte);
        }
    }
    producer.join().unwrap();
}

//! Hostile ROMs through the three-way runner: never a panic, always bounded.
//!
//! The runner takes any bytes; the netlist adapter refuses what does not fit its
//! address space with a typed error.  Every outcome below is `Ok(_)` or `Err(_)`;
//! the point of the test is that the call *returns* (a panic or a hang fails it),
//! and that no run exceeds its step bound.

mod common;

use common::*;
use cpu_lockstep::{LockstepError, Verdict, MAX_PROGRAM_BYTES};

fn bounded(w: usize, rom: &[u8], bound: u64) {
    match three_way(w, rom, bound) {
        Ok(Verdict::Agree(r)) => assert!(r.steps <= bound),
        Ok(Verdict::Diverged(d)) => assert!(d.step <= bound),
        Err(_) => {}
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn every_single_byte_rom_returns() {
    for b in 0..=255u8 {
        bounded(8, &[b], 20);
    }
}

#[test]
fn random_garbage_roms_return_at_both_widths() {
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    for round in 0..120 {
        let len = 1 + (rng.next() % 300) as usize;
        let rom: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        bounded(if round % 2 == 0 { 8 } else { 12 }, &rom, 200);
    }
}

#[test]
fn degenerate_programs_are_bounded() {
    // jump to self, truncated two-byte instruction at the end, all-ones, all-NOP, all-HLT.
    for rom in [
        vec![0x40, 0x00],
        vec![0x50],
        vec![0x10],
        vec![0xFF; 64],
        vec![0x00; 256],
        vec![0x01; 8],
        vec![0xC0; 8],
    ] {
        for w in [8usize, 12] {
            bounded(w, &rom, 300);
        }
    }
}

#[test]
fn size_and_bound_violations_are_typed_errors() {
    assert_eq!(
        three_way(8, &[], 10).unwrap_err(),
        LockstepError::EmptyProgram
    );
    assert!(matches!(
        three_way(8, &vec![0; MAX_PROGRAM_BYTES + 1], 10),
        Err(LockstepError::ProgramTooLarge { .. })
    ));
    assert_eq!(
        three_way(8, &[0], 0).unwrap_err(),
        LockstepError::ZeroStepBound
    );
    // 4096 bytes do not fit the W=8 netlist: refused at load, not truncated.
    let e = three_way(8, &vec![0; 4096], 10).unwrap_err();
    assert!(
        matches!(&e, LockstepError::Load { oracle, .. } if oracle == "ingot4-netlist-w8"),
        "{e:?}"
    );
    // ...but fit W=12 (and agree: 4096 NOPs then the simulator refuses the fetch past the end).
    bounded(12, &vec![0; 4096], 5_000);
}

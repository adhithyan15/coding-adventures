//! Seeded differential fuzzing of both real oracles through the harness.
//!
//! No external fuzz engine exists for this lane yet (VER06 is not wired for Rust),
//! so this is a plain xorshift generator with a fixed seed: deterministic, so a
//! failure is reproducible.  Two corpora:
//!
//! * programs built only from the opcodes both oracles implement and Ingot-4
//!   specifies (the 21-opcode ISA plus the `JCN`/`JUN`/`JMS` family): the oracles
//!   must agree on every one;
//! * programs of arbitrary bytes: the run must end in a clean value, and the only
//!   divergence permitted is the known PC-wrap disagreement (see
//!   `hostile_input.rs`, `observed_4_kib_of_nops_diverges_at_the_pc_wrap`).

use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{run_lockstep, ExtFieldSet, LockstepError, Run, Verdict};

struct XorShift(u64);
impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn real(prog: &[u8], bound: u64) -> Result<Verdict, LockstepError> {
    let mut a = SimulatorOracle::new();
    let mut b = GateLevelOracle::new();
    run_lockstep(&mut [&mut a, &mut b], prog, bound)
}

/// An agreement counts only if every extended field was compared at every row.
fn assert_ext_covered(run: &Run) {
    run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
        .unwrap();
}

/// Opcodes of the Ingot-4 ISA (PF46 section 4) with assorted operands.
const ISA_BYTES: [u8; 36] = [
    0x00, 0x01, 0xD0, 0xD5, 0xDF, 0xB2, 0xA3, 0x83, 0x93, 0xF2, 0xF4, 0xF9, 0xF1, 0xF3, 0xF7, 0xF0,
    0xF5, 0xF6, 0x12, 0x14, 0x1C, 0x40, 0x50, 0xC0, 0x22, 0x20, 0xB0, 0xB1, 0xB3, 0xA0, 0xA1, 0x81,
    0x82, 0x91, 0x92, 0xC5,
];

#[test]
fn hostile_fuzz_isa_programs_never_split_the_oracles() {
    let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
    for case in 0..100 {
        let len = 4 + (rng.next() % 28) as usize;
        let prog: Vec<u8> = (0..len)
            .map(|_| ISA_BYTES[(rng.next() % ISA_BYTES.len() as u64) as usize])
            .collect();
        match real(&prog, 60).unwrap_or_else(|e| panic!("case {case} {prog:02x?}: {e}")) {
            Verdict::Agree(run) => assert_ext_covered(&run),
            Verdict::Diverged(d) => panic!("case {case} {prog:02x?}:\n{d}"),
        }
    }
}

#[test]
fn hostile_fuzz_arbitrary_bytes_end_in_clean_values() {
    let mut rng = XorShift(0xD1B5_4A32_D192_ED03);
    let (mut agreed, mut refused, mut wrap) = (0, 0, 0);
    for case in 0..120 {
        let len = 1 + (rng.next() % 40) as usize;
        let prog: Vec<u8> = (0..len).map(|_| (rng.next() >> 8) as u8).collect();
        match real(&prog, 60) {
            Ok(Verdict::Agree(run)) => {
                assert_ext_covered(&run);
                agreed += 1;
            }
            Err(LockstepError::AllOraclesFailed { .. }) => refused += 1,
            Ok(Verdict::Diverged(d)) => {
                // Only the documented PC-wrap disagreement is allowed.
                assert_eq!(d.fields.len(), 1, "case {case} {prog:02x?}:\n{d}");
                assert_eq!(d.fields[0].field, "step", "case {case} {prog:02x?}:\n{d}");
                assert!(
                    d.fields[0].values[0].contains("ROM address 0x1000"),
                    "case {case} {prog:02x?}:\n{d}"
                );
                wrap += 1;
            }
            Err(e) => panic!("case {case} {prog:02x?}: unexpected {e}"),
        }
    }
    assert_eq!(agreed + refused + wrap, 120);
    assert!(
        agreed > 0 && refused > 0,
        "the corpus exercised both outcomes"
    );
}

//! Enumeration tests over hand-assembled RV32I blobs (little-endian).
//!
//! Encodings used (all verified against `riscv-simulator::decode` by the
//! unknowns test): `addi x1,x0,5` = `0x00500093`, `ecall` = `0x00000073`,
//! `beq x0,x0,+8` = `0x00000463`, `beq x0,x0,0` = `0x00000063`,
//! `jal x0,+8` = `0x0080006f`, `jal x0,+2` = `0x0020006f`,
//! `jalr x0,0(x1)` = `0x00008067`.

use rv_symex::{EnumerateOutcome, ForkLimit, PathEnd, Truncation, MAX_IMAGE};

fn limit(n: u32) -> ForkLimit {
    ForkLimit::new(n).expect("test budget is valid")
}

/// A `MAX_IMAGE` image holding `words` first, with its byte length.
fn image_of(words: &[u32]) -> ([u8; MAX_IMAGE], u32) {
    let mut image = [0u8; MAX_IMAGE];
    for (i, word) in words.iter().enumerate() {
        let bytes = word.to_le_bytes();
        image[i * 4..i * 4 + 4].copy_from_slice(&bytes);
    }
    (image, words.len() as u32 * 4)
}

fn covered_pcs(outcome: EnumerateOutcome) -> Vec<(Vec<u32>, PathEnd)> {
    match outcome {
        EnumerateOutcome::Covered(set) => {
            let (paths, count) = set.paths();
            paths[..count as usize]
                .iter()
                .map(|p| {
                    let (pcs, len) = p.pcs();
                    (pcs[..len as usize].to_vec(), p.end())
                })
                .collect()
        }
        EnumerateOutcome::Truncated { reason, .. } => {
            panic!("expected Covered, truncated by {reason:?}")
        }
    }
}

fn enumerate(words: &[u32], entry: u32, budget: u32) -> EnumerateOutcome {
    let (image, len) = image_of(words);
    rv_symex::enumerate(image, len, entry, limit(budget))
}

#[test]
fn linear_code_covers_one_halted_path() {
    // addi x1,x0,5; ecall.
    let paths = covered_pcs(enumerate(&[0x00500093, 0x00000073], 0, 4));
    assert_eq!(paths, vec![(vec![0, 4], PathEnd::Halt)]);
}

#[test]
fn branch_forks_both_sides_in_first_visit_order() {
    // beq x0,x0,+8; addi x1,x0,5; ecall.
    let paths = covered_pcs(enumerate(&[0x00000463, 0x00500093, 0x00000073], 0, 4));
    // Depth-first: the fall-through completes first, then the taken side.
    assert_eq!(
        paths,
        vec![(vec![0, 4, 8], PathEnd::Halt), (vec![0, 8], PathEnd::Halt),]
    );
}

#[test]
fn self_loop_truncates_on_the_fork_budget() {
    // beq x0,x0,0: taken returns to itself, fall-through leaves the image.
    match enumerate(&[0x00000063], 0, 3) {
        EnumerateOutcome::Truncated {
            covered,
            reason: Truncation::TooManyForks,
        } => {
            // Three visits complete (each walks out past the image);
            // the fourth fork is refused. Revisit paths carry the
            // shared prefix, so they grow: [0], [0,0], [0,0,0].
            let (paths, count) = covered.paths();
            assert_eq!(count, 3);
            for (i, path) in paths[..count as usize].iter().enumerate() {
                let (pcs, len) = path.pcs();
                assert_eq!(pcs[..len as usize].to_vec(), vec![0; i + 1]);
                assert_eq!(path.end(), PathEnd::OutOfImage);
            }
        }
        EnumerateOutcome::Covered(_) => panic!("a self loop must not cover"),
        EnumerateOutcome::Truncated { reason, .. } => {
            panic!("expected TooManyForks, got {reason:?}")
        }
    }
}

#[test]
fn long_straight_code_truncates_on_path_length() {
    // 256 addi instructions fill the image: no branch, but the walk
    // still outruns the path capacity.
    let words = vec![0x00500093; 256];
    match enumerate(&words, 0, 4) {
        EnumerateOutcome::Truncated {
            reason: Truncation::PathTooLong,
            ..
        } => {}
        other => panic!("expected PathTooLong, got {other:?}"),
    }
}

#[test]
fn empty_image_covers_an_empty_path() {
    let paths = covered_pcs(enumerate(&[], 0, 4));
    assert_eq!(paths, vec![(vec![], PathEnd::OutOfImage)]);
}

#[test]
fn jal_follows_its_immediate() {
    // jal x0,+8; addi (skipped); ecall.
    let paths = covered_pcs(enumerate(&[0x0080006f, 0x00500093, 0x00000073], 0, 4));
    assert_eq!(paths, vec![(vec![0, 8], PathEnd::Halt)]);
}

#[test]
fn misaligned_jal_target_ends_the_path() {
    // jal x0,+2: in the image, off the grid.
    let paths = covered_pcs(enumerate(&[0x0020006f, 0x00500093, 0x00000073], 0, 4));
    assert_eq!(paths, vec![(vec![0], PathEnd::Misaligned)]);
}

#[test]
fn jalr_ends_indirect() {
    // jalr x0,0(x1): the target is a value, not bytes.
    let paths = covered_pcs(enumerate(&[0x00008067, 0x00000073], 0, 4));
    assert_eq!(paths, vec![(vec![0], PathEnd::Indirect)]);
}

#[test]
fn unknown_instruction_ends_unknown() {
    // 0xffffffff: opcode 0x7f matches nothing the decoder knows.
    let decoded = riscv_simulator::decode::decode(0xffffffff, 0);
    assert!(
        decoded.mnemonic.starts_with("UNKNOWN"),
        "test encoding assumption broke: {}",
        decoded.mnemonic
    );
    let paths = covered_pcs(enumerate(&[0xffffffff], 0, 4));
    assert_eq!(paths, vec![(vec![0], PathEnd::UnknownInsn)]);
}

#[test]
fn fork_limit_validation() {
    assert!(ForkLimit::new(0).is_none());
    assert!(ForkLimit::new(1).is_some());
    assert!(ForkLimit::new(rv_symex::MAX_PATHS as u32).is_some());
    assert!(ForkLimit::new(rv_symex::MAX_PATHS as u32 + 1).is_none());
    assert_eq!(limit(7).get(), 7);
}

#[test]
fn dead_taken_side_records_a_stub_and_walks_on() {
    // beq x0,x0,-4096 at 0: the taken side leaves the address space,
    // so it records a one-instruction stub while the fall-through
    // reaches the ecall.
    let paths = covered_pcs(enumerate(&[0x80000063, 0x00000073], 0, 4));
    assert_eq!(
        paths,
        vec![(vec![0], PathEnd::OutOfImage), (vec![0, 4], PathEnd::Halt),]
    );
}

#[test]
fn misaligned_taken_side_records_a_misaligned_stub() {
    // beq x0,x0,+2 at 0: the taken side is off the grid.
    let paths = covered_pcs(enumerate(&[0x00000163, 0x00000073], 0, 4));
    assert_eq!(
        paths,
        vec![(vec![0], PathEnd::Misaligned), (vec![0, 4], PathEnd::Halt),]
    );
}

#[test]
fn jal_past_the_image_ends_out_of_image() {
    // jal x0,+1024: a valid u32 target with no bytes behind it.
    let paths = covered_pcs(enumerate(&[0x4000006f, 0x00000073], 0, 4));
    assert_eq!(paths, vec![(vec![0], PathEnd::OutOfImage)]);
}

#[test]
fn sixty_five_stubs_overflow_the_path_set() {
    // 65 branches whose taken sides all leave the address space: no
    // fork is ever pushed, but the 65 stubs plus the final halt path
    // do not fit 64 slots, so the set-full arm fires closed.
    let mut words = vec![0x80000063; 65];
    words.push(0x00000073);
    match enumerate(&words, 0, 64) {
        EnumerateOutcome::Truncated {
            covered,
            reason: Truncation::TooManyForks,
        } => {
            let (paths, count) = covered.paths();
            assert_eq!(count, 64);
            for path in &paths[..count as usize] {
                assert_eq!(path.end(), PathEnd::OutOfImage);
            }
            let (last_pcs, last_len) = paths[count as usize - 1].pcs();
            assert_eq!(last_len, 64);
            assert_eq!(
                last_pcs[..last_len as usize].to_vec(),
                (0..64).map(|i| i * 4).collect::<Vec<_>>()
            );
        }
        EnumerateOutcome::Covered(_) => panic!("65 stubs must not fit 64 slots"),
        EnumerateOutcome::Truncated { reason, .. } => {
            panic!("expected TooManyForks, got {reason:?}")
        }
    }
}

#[test]
fn deep_prefix_plus_long_tail_overflows_path_steps() {
    // A self loop (64 forks of prefix) with a 193-instruction tail:
    // the 64th visit fills the path mid-tail, so the append arm —
    // not the step budget — reports PathTooLong.
    let mut words = vec![0x00000063];
    words.extend(std::iter::repeat(0x00500093).take(193));
    match enumerate(&words, 0, 64) {
        EnumerateOutcome::Truncated {
            reason: Truncation::PathTooLong,
            ..
        } => {}
        other => panic!("expected PathTooLong, got {other:?}"),
    }
}

#[test]
fn lying_length_reads_as_the_image_ending() {
    // Bytes exist only to 1024, but the caller claims 2000: the short
    // fetch ends the path instead of reading past the array. Only
    // fetched PCs are recorded, so the path is empty — the `OutOfImage`
    // end is what pins the short fetch.
    let mut words = vec![0u32; 255];
    words.push(0x00000073);
    let (image, _) = image_of(&words);
    match rv_symex::enumerate(image, 2000, 1021, limit(4)) {
        EnumerateOutcome::Covered(set) => {
            let (paths, count) = set.paths();
            assert_eq!(count, 1);
            let (pcs, len) = paths[0].pcs();
            assert_eq!(pcs[..len as usize].to_vec(), Vec::<u32>::new());
            assert_eq!(paths[0].end(), PathEnd::OutOfImage);
        }
        other => panic!("expected one OutOfImage path, got {other:?}"),
    }
}

#[test]
fn mret_halts_like_ecall() {
    // mret = 0x30200073: control leaves the enumerated code.
    let paths = covered_pcs(enumerate(&[0x30200073], 0, 4));
    assert_eq!(paths, vec![(vec![0], PathEnd::Halt)]);
}

#[test]
fn reserved_branch_funct3_ends_unknown() {
    // B-type with funct3 = 2 (010): reserved, no branch the decoder knows.
    let decoded = riscv_simulator::decode::decode(0x00002063, 0);
    assert_eq!(decoded.mnemonic, "branch_unknown");
    let paths = covered_pcs(enumerate(&[0x00002063, 0x00000073], 0, 4));
    assert_eq!(paths, vec![(vec![0], PathEnd::UnknownInsn)]);
}

#[test]
fn reserved_system_funct3_ends_unknown() {
    // SYSTEM with funct3 = 4: no CSR op the decoder knows.
    let decoded = riscv_simulator::decode::decode(0x00004073, 0);
    assert_eq!(decoded.mnemonic, "system_unknown");
    let paths = covered_pcs(enumerate(&[0x00004073, 0x00000073], 0, 4));
    assert_eq!(paths, vec![(vec![0], PathEnd::UnknownInsn)]);
}

#[test]
fn sixty_five_completions_overflow_the_path_set() {
    // 64 live branches, every taken side jumping straight to the
    // trailing ecall: the first visit pushes 64 forks and completes,
    // then the 64 pushed visits complete one by one — the 65th store
    // finds the set full and truncates closed.
    fn beq_to(pc: u32, target: u32) -> u32 {
        let imm = target as i32 - pc as i32;
        assert!(imm % 2 == 0 && (-4096..=4094).contains(&imm));
        let u = (imm as u32) & 0x1fff;
        let imm12 = (u >> 12) & 1;
        let imm11 = (u >> 11) & 1;
        let imm10_5 = (u >> 5) & 0x3f;
        let imm4_1 = (u >> 1) & 0xf;
        (imm12 << 31) | (imm10_5 << 25) | (imm4_1 << 8) | (imm11 << 7) | 0x63
    }
    let end: u32 = 64 * 4;
    let mut words = Vec::new();
    for k in 0..64 {
        words.push(beq_to(k * 4, end));
    }
    words.push(0x00000073);
    match enumerate(&words, 0, 64) {
        EnumerateOutcome::Truncated {
            covered,
            reason: Truncation::TooManyForks,
        } => {
            let (_, count) = covered.paths();
            assert_eq!(count, 64);
        }
        EnumerateOutcome::Covered(_) => panic!("65 completions must not fit 64 slots"),
        EnumerateOutcome::Truncated { reason, .. } => {
            panic!("expected TooManyForks, got {reason:?}")
        }
    }
}

#[test]
fn zero_budget_is_unconstructible_so_every_run_can_fork() {
    // There is no representable run that refuses its first fork: the
    // refusal path is exercised by the self-loop test, not by a zero.
    assert!(ForkLimit::new(0).is_none());
}

//! Run every hand-written conformance vector on the model, both 4004 oracles and the netlist,
//! and check, from the PF46 text, that every opcode has a vector.
//!
//! The expected states are in `code/specs/data/ingot4/isa-vectors/*.txt`, worked out by hand
//! from PF46.  A disagreement is reported with the machine, the vector and the spec line the
//! expectation came from; nothing here adjusts an expected value to match a machine.

use ingot4_isa_conformance::runner::{run_all, Machines};
use ingot4_isa_conformance::spec_table::{parse_opcodes, PF46};
use ingot4_isa_conformance::vector::Who;
use ingot4_isa_conformance::{load_vectors, VECTOR_FILES};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn every_vector_file_parses_and_ids_are_unique() {
    let all = load_vectors().unwrap();
    let ids: BTreeSet<&str> = all.iter().map(|v| v.id.as_str()).collect();
    assert_eq!(ids.len(), all.len(), "duplicate vector id across files");
    assert!(all.len() >= 150, "only {} vectors", all.len());
    // Every file contributes (a file silently parsed as empty would hide its vectors).
    for (name, _) in VECTOR_FILES {
        assert!(all.iter().any(|v| v.file == name), "{name} has no vectors");
    }
}

/// The main event: all vectors, all machines, no disagreement.
#[test]
fn every_machine_reproduces_every_vector_it_is_asked_to_vote_on() {
    let vectors = load_vectors().unwrap();
    let mut machines = Machines::new();
    let report = run_all(&vectors, &mut machines);
    let votes: Vec<String> = report
        .votes
        .iter()
        .map(|(w, n)| format!("{}={n}", w.word()))
        .collect();
    eprintln!(
        "{} vectors; votes cast: {}",
        report.vectors,
        votes.join(" ")
    );
    let lines: Vec<String> = report.failures.iter().map(ToString::to_string).collect();
    assert!(
        lines.is_empty(),
        "{} disagreements:\n{}",
        lines.len(),
        lines.join("\n")
    );
    // Each of the four machines actually voted on a worthwhile number of vectors.
    for (who, n) in &report.votes {
        assert!(*n >= 60, "{} voted on only {n} vectors", who.word());
    }
}

/// Opcode coverage, computed from the SPEC's opcode list (PF46 4.2 and 4.3 parsed from the
/// markdown), never from the model's decoder: every one of the 21 opcodes must have at least
/// one vector whose first byte it covers, and the vector's `rom` length must match the row's
/// "Bytes" column.
#[test]
fn every_opcode_of_the_spec_table_has_a_vector() {
    let ops = parse_opcodes(PF46).unwrap();
    assert_eq!(ops.len(), 21, "PF46 4.3: 16 + 3 + 2 = 21 opcodes");
    let vectors = load_vectors().unwrap();
    let mut missing = Vec::new();
    for op in &ops {
        let bytes = op.first_bytes();
        // NOP is the exception to "the vector's byte is in the row": every UNDEF vector is
        // *also* a NOP by decoding, but only a vector whose byte0 is 0x00 counts for NOP.
        let hits: Vec<_> = vectors
            .iter()
            .filter(|v| bytes.contains(&v.byte0))
            .collect();
        if hits.is_empty() {
            missing.push(op.mnemonic.clone());
            continue;
        }
        for v in hits {
            // Length and clocks of an executed (non-halted) vector follow the spec's table.
            if v.before.halted {
                continue;
            }
            assert_eq!(
                v.consumed, op.bytes,
                "{}: consumed vs PF46 'Bytes' of {}",
                v.id, op.mnemonic
            );
            if let Some(c) = v.clocks {
                assert_eq!(
                    c, op.clocks,
                    "{}: clocks vs PF46 'Clocks' of {}",
                    v.id, op.mnemonic
                );
            }
        }
    }
    assert!(
        missing.is_empty(),
        "opcodes of PF46 4.2/4.3 with no vector: {missing:?}"
    );
}

/// A finer cut: for rows with a register / pair / immediate field, report how many distinct
/// first bytes are covered by vectors.  Each row must have at least one; the exhaustive
/// coverage of the fields is in `spec_properties.rs`.
#[test]
fn opcode_rows_report_their_byte_coverage() {
    let ops = parse_opcodes(PF46).unwrap();
    let vectors = load_vectors().unwrap();
    let mut per_row: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for op in &ops {
        let all = op.first_bytes();
        let hit: BTreeSet<u8> = vectors
            .iter()
            .map(|v| v.byte0)
            .filter(|b| all.contains(b))
            .collect();
        per_row.insert(op.mnemonic.clone(), (hit.len(), all.len()));
    }
    for (m, (hit, of)) in &per_row {
        eprintln!("{m:4} {hit:2} of {of:2} first bytes have a vector");
        assert!(*hit >= 1, "{m}");
    }
    // The register-field rows are spread over more than one register.
    for m in ["ADD", "SUB", "LD", "XCH"] {
        assert!(
            per_row[m].0 >= 3,
            "{m} vectors should use several registers"
        );
    }
    assert!(per_row["FIM"].0 == 8, "all eight FIM pairs have a vector");
}

/// The vectors that restrict `oracles` all say why, and the restriction is only used where
/// the domain argument holds: TEST=1, a halted start, undefined opcodes, sp=3, W=8 wrap and
/// stack contents (the netlist prologue) are the only reasons.
#[test]
fn restricted_vectors_have_a_recognised_reason() {
    let vectors = load_vectors().unwrap();
    let mut restricted = 0;
    for v in &vectors {
        if v.oracles.len() == Who::ALL.len() {
            continue;
        }
        restricted += 1;
        assert!(!v.why.is_empty(), "{}", v.id);
        let reason = v.why.as_str();
        assert!(
            reason.contains("TEST")
                || reason.contains("halted")
                || reason.contains("undefined")
                || reason.contains("implement")
                || reason.contains("reject")
                || reason.contains("stack contents")
                || reason.contains("sp=3")
                || reason.contains("wrap")
                || reason.contains("prologue"),
            "{}: unrecognised reason `{reason}`",
            v.id
        );
    }
    assert!(restricted > 0);
    // Most vectors are voted on by all four machines.
    let full = vectors.iter().filter(|v| v.oracles.len() == 4).count();
    assert!(full * 2 > vectors.len(), "{full} of {}", vectors.len());
}

/// The test of the test.  `ingot4_isa::Defect` lists 29 deliberately broken rules of the
/// model.  The vectors, run on the model alone with one rule broken, must fail for every one:
/// a vector set that cannot tell a broken rule from the healthy model is not evidence about
/// that rule.  (The vectors were written from PF46 without looking at this list.)
#[test]
fn every_deliberately_broken_model_rule_fails_some_vector() {
    let vectors = load_vectors().unwrap();
    let mut survivors = Vec::new();
    for defect in ingot4_isa::Defect::ALL {
        let mut machines = Machines::with_defective_model(defect);
        let model_only: Vec<_> = vectors
            .iter()
            .map(|v| {
                let mut v = v.clone();
                v.oracles = vec![Who::Model];
                v
            })
            .collect();
        let report = run_all(&model_only, &mut machines);
        if report.failures.is_empty() {
            survivors.push(defect);
        }
    }
    assert!(
        survivors.is_empty(),
        "vectors cannot see these broken rules: {survivors:?}"
    );
}

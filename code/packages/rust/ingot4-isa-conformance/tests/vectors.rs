//! Run every hand-written conformance vector on the model, both 4004 oracles and the netlist,
//! and check, from the PF46 text, that every opcode has a vector.
//!
//! The expected states are in `code/specs/data/ingot4/isa-vectors/*.txt`, worked out by hand
//! from PF46.  A disagreement is reported with the machine, the vector and the spec line the
//! expectation came from; nothing here adjusts an expected value to match a machine.

use ingot4_isa_conformance::runner::{observe, run_all, run_vector, Excluded, Machines};
use ingot4_isa_conformance::spec_table::{parse_opcodes, SpecOpcode, PF46};
use ingot4_isa_conformance::vector::{Vector, Who};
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
    // The model votes on every vector, the netlist on every vector but the two sp=3 ones, and
    // the 4004 oracles on everything inside their domain that is not masked-only.
    let n = vectors.len();
    let count = |w: Who| report.votes.iter().find(|v| v.0 == w).map(|v| v.1).unwrap();
    assert_eq!(count(Who::Model), n);
    assert_eq!(count(Who::Net), n - 2);
    assert!(count(Who::Sim) >= 100 && count(Who::Gate) >= 100);
    // Both 4004 oracles are excluded from exactly the same vectors (UNDEF.RDM is out for both:
    // each implements RDM, and a fresh simulator reads RAM 0 where the NOP keeps ACC).
    assert_eq!(count(Who::Sim), count(Who::Gate));
}

/// The vectors that *execute* an instruction of `op`: the first byte is in the opcode's row
/// and the machine is not halted.  A `HALTED.*` vector with such a first byte does not
/// exercise the opcode at all (nothing executes), so it must never count as coverage.
fn executing<'a>(op: &SpecOpcode, vectors: &'a [Vector]) -> Vec<&'a Vector> {
    let bytes = op.first_bytes();
    vectors
        .iter()
        .filter(|v| !v.before.halted && bytes.contains(&v.byte0))
        .collect()
}

/// The coverage rule: every opcode has at least one executing vector, at least one of its
/// executing vectors is voted on by a machine other than the model (a model-only vector is
/// the model grading itself), and every executing vector states the spec's length and clocks.
/// Returns what is wrong, empty when the rule holds.
fn coverage_problems(ops: &[SpecOpcode], vectors: &[Vector]) -> Vec<String> {
    let mut problems = Vec::new();
    for op in ops {
        let hits = executing(op, vectors);
        if hits.is_empty() {
            problems.push(format!("{}: no executing vector", op.mnemonic));
            continue;
        }
        if !hits
            .iter()
            .any(|v| v.oracles.iter().any(|w| *w != Who::Model))
        {
            problems.push(format!(
                "{}: no vector a non-model machine votes on",
                op.mnemonic
            ));
        }
        for v in hits {
            if v.consumed != op.bytes {
                problems.push(format!(
                    "{}: consumed {} vs PF46 'Bytes' {} of {}",
                    v.id, v.consumed, op.bytes, op.mnemonic
                ));
            }
            if v.clocks.is_some_and(|c| c != op.clocks) {
                problems.push(format!(
                    "{}: clocks vs PF46 'Clocks' {} of {}",
                    v.id, op.clocks, op.mnemonic
                ));
            }
        }
    }
    problems
}

/// Opcode coverage, computed from the SPEC's opcode list (PF46 4.2 and 4.3 parsed from the
/// markdown), never from the model's decoder: every one of the 21 opcodes must have at least
/// one *executing* (not halted) vector that a non-model machine votes on, and each executing
/// vector's `consumed` (and `clocks`, if stated) must match the row's "Bytes" and "Clocks".
#[test]
fn every_opcode_of_the_spec_table_has_a_vector() {
    let ops = parse_opcodes(PF46).unwrap();
    assert_eq!(ops.len(), 21, "PF46 4.3: 16 + 3 + 2 = 21 opcodes");
    let problems = coverage_problems(&ops, &load_vectors().unwrap());
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The coverage rule is not vacuous: delete the executing vectors of one opcode (leaving its
/// `HALTED.*` vectors, whose first byte is in the row) and the rule must complain; make an
/// opcode's executing vectors model-only and it must complain about the votes.
#[test]
fn the_coverage_rule_fails_when_an_opcode_has_only_halted_or_model_only_vectors() {
    let ops = parse_opcodes(PF46).unwrap();
    let all = load_vectors().unwrap();
    let add = ops.iter().find(|o| o.mnemonic == "ADD").unwrap();
    assert!(
        all.iter()
            .any(|v| v.before.halted && add.first_bytes().contains(&v.byte0)),
        "the test needs a halted vector whose first byte is an ADD"
    );
    // Without ADD's executing vectors only the halted one is left, and it must not count.
    let without: Vec<Vector> = all
        .iter()
        .filter(|v| v.before.halted || !add.first_bytes().contains(&v.byte0))
        .cloned()
        .collect();
    assert!(without.len() < all.len());
    let problems = coverage_problems(&ops, &without);
    assert_eq!(problems, vec!["ADD: no executing vector".to_string()]);
    // Every executing ADD vector restricted to the model: the votes rule fires.
    let model_only: Vec<Vector> = all
        .iter()
        .cloned()
        .map(|mut v| {
            if !v.before.halted && add.first_bytes().contains(&v.byte0) {
                v.oracles = vec![Who::Model];
            }
            v
        })
        .collect();
    let problems = coverage_problems(&ops, &model_only);
    assert_eq!(
        problems,
        vec!["ADD: no vector a non-model machine votes on".to_string()]
    );
    // A wrong length is caught too.
    let mut wrong = all.clone();
    let i = wrong
        .iter()
        .position(|v| !v.before.halted && add.first_bytes().contains(&v.byte0))
        .unwrap();
    wrong[i].consumed = 2;
    assert!(coverage_problems(&ops, &wrong)[0].contains("consumed 2 vs PF46 'Bytes' 1"));
}

/// A finer cut: for rows with a register / pair / immediate field, report how many distinct
/// first bytes are covered by *executing* vectors.  Each row must have at least one; the
/// exhaustive coverage of the fields is in `spec_properties.rs`.
#[test]
fn opcode_rows_report_their_byte_coverage() {
    let ops = parse_opcodes(PF46).unwrap();
    let vectors = load_vectors().unwrap();
    let mut per_row: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for op in &ops {
        let hit: BTreeSet<u8> = executing(op, &vectors).iter().map(|v| v.byte0).collect();
        per_row.insert(op.mnemonic.clone(), (hit.len(), op.first_bytes().len()));
    }
    for (m, (hit, of)) in &per_row {
        eprintln!("{m:4} {hit:2} of {of:2} first bytes have an executing vector");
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

/// A halted machine ticks exactly one idle clock and consumes no byte (step-model section 3,
/// Halted and Clocks): every vector that starts halted says so, and cites that section.
#[test]
fn every_halted_vector_states_zero_bytes_one_clock_and_cites_the_step_model() {
    let vectors = load_vectors().unwrap();
    let halted: Vec<&Vector> = vectors.iter().filter(|v| v.before.halted).collect();
    assert!(halted.len() >= 20, "{} halted vectors", halted.len());
    for v in halted {
        assert_eq!((v.consumed, v.clocks), (0, Some(1)), "{}", v.id);
        assert!(
            v.spec.contains("ISA-ingot4-step-model.md 3"),
            "{}: {}",
            v.id,
            v.spec
        );
    }
}

/// The vectors that restrict `oracles` are checked against what the excluded machines really
/// do, not only against the words in `why`.  Each excluded machine is run on the vector
/// (the 4004 oracles *unmasked*, so their answer is their own) and must
///
/// * refuse the case, for the reason `why` gives (TEST, halted, sp=3, an undefined opcode the
///   oracle rejects, the oracle's 4 KiB ROM), or
/// * disagree with the vector, for a reason `why` gives: the oracle implements an opcode PF46d
///   11 D7 makes a one-byte NOP (`implement`), or its 12-bit PC differs from the W=8 vector
///   and agrees only through the PF46d 10.1 mask (`masked`).
///
/// * agree, only when `why` says `unobservable`: the oracle implements a byte PF46 does not
///   define, but the effect (RAM address latch, bank, RAM cell, port, program RAM) is outside
///   the compared `ArchState`, so its agreement with the NOP would be vacuous.  That is
///   accepted only when the raw oracle does agree and the byte is outside the PF46 opcode
///   table.
///
/// An excluded machine that reproduces the vector could have voted, so it fails the test
/// unless it is `unobservable` as above.
///
/// Be plain about which arms bite: the TEST / halted / `sp = 3` / 4 KiB refusals come from
/// `oracle_domain`, which is the same function that decided the refusal, so those arms are
/// close to circular (and `SimMachine` forces `halted = false` before stepping).  The
/// genuine arms are `UnknownOpcode` (the oracle's own rejection), `masked`, `implement`
/// (both need the oracle's real answer to differ) and `unobservable` (it must agree on a
/// byte outside the PF46 table).
/// `masked` is held to its meaning: the masked oracle must agree where the raw one disagrees,
/// and `implement` must disagree even after masking.
#[test]
fn restricted_vectors_are_excluded_for_a_reason_the_excluded_machine_actually_shows() {
    let vectors = load_vectors().unwrap();
    let mut raw = Machines::unmasked();
    let mut masked = Machines::new();
    let spec_ops = parse_opcodes(PF46).unwrap();
    let mut restricted = 0;
    for v in &vectors {
        for who in Who::ALL.into_iter().filter(|w| !v.oracles.contains(w)) {
            restricted += 1;
            let id = &v.id;
            let why = v.why.as_str();
            assert!(!why.is_empty(), "{id}");
            match observe(v, who, &mut raw) {
                Excluded::Agrees => {
                    assert!(
                        why.contains("unobservable"),
                        "{id}: {} reproduces the vector but is excluded",
                        who.word()
                    );
                    assert!(
                        matches!(who, Who::Sim | Who::Gate),
                        "{id}: only a 4004 oracle can be unobservable"
                    );
                    assert!(
                        spec_ops.iter().all(|o| !o.first_bytes().contains(&v.byte0)),
                        "{id}: `unobservable` but {:#04x} is in the PF46 opcode table",
                        v.byte0
                    );
                }
                Excluded::Refused(r) => {
                    let need = if r.contains("TEST") {
                        "TEST"
                    } else if r.contains("halted") {
                        "halted"
                    } else if r.contains("pointer") || r.contains("unreachable") {
                        "sp=3"
                    } else if r.contains("UnknownOpcode") {
                        "reject"
                    } else if r.contains("4 KiB") {
                        "4 KiB"
                    } else {
                        panic!(
                            "{id}: {} refused for an unrecognised reason `{r}`",
                            who.word()
                        )
                    };
                    assert!(
                        why.contains(need),
                        "{id}: {} refused (`{r}`) but why lacks `{need}`: {why}",
                        who.word()
                    );
                }
                Excluded::Disagrees(d) => {
                    assert!(
                        matches!(who, Who::Sim | Who::Gate),
                        "{id}: {} disagrees: {d:?}",
                        who.word()
                    );
                    let after_mask = observe(v, who, &mut masked);
                    if why.contains("masked") {
                        assert_eq!(v.width, 8, "{id}");
                        assert_eq!(
                            after_mask,
                            Excluded::Agrees,
                            "{id}: `masked` but the masked {} disagrees",
                            who.word()
                        );
                    } else {
                        assert!(why.contains("implement"), "{id}: {} disagrees ({d:?}) but why says neither `masked` nor `implement`: {why}", who.word());
                        assert!(
                            matches!(after_mask, Excluded::Disagrees(_)),
                            "{id}: `implement` but the masked {} agrees",
                            who.word()
                        );
                    }
                }
            }
        }
    }
    assert!(restricted >= 40, "{restricted} exclusions checked");
}

/// W = 8 is a rule of the model and the netlist; the 4004 oracles have a 12-bit PC.  A
/// vector at W = 8 that lists a 4004 oracle must be one the oracle reproduces with *no*
/// masking, so no vote on the W = 8 rule comes from `mask_to_width` doing the work.
#[test]
fn a_4004_oracle_listed_on_a_width_8_vector_agrees_without_the_mask() {
    let vectors = load_vectors().unwrap();
    let mut raw = Machines::unmasked();
    let mut listed = 0;
    for v in vectors.iter().filter(|v| v.width == 8) {
        for who in [Who::Sim, Who::Gate]
            .into_iter()
            .filter(|w| v.oracles.contains(w))
        {
            listed += 1;
            assert_eq!(
                observe(v, who, &mut raw),
                Excluded::Agrees,
                "{}: {}",
                v.id,
                who.word()
            );
        }
    }
    assert!(listed >= 4, "{listed}");
}

/// The netlist is excluded only where it genuinely cannot be put in the state: `sp = 3`.
/// Everything else (TEST = 1, a halted start, stack contents, undefined bytes, W = 8 wrap) is
/// voted on by the netlist.
#[test]
fn the_netlist_votes_on_every_vector_except_sp3() {
    let vectors = load_vectors().unwrap();
    let out: Vec<&Vector> = vectors
        .iter()
        .filter(|v| !v.oracles.contains(&Who::Net))
        .collect();
    assert!(!out.is_empty());
    for v in out {
        assert_eq!(v.before.stack_ptr, 3, "{}", v.id);
        assert!(v.why.contains("sp=3"), "{}", v.id);
    }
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

/// Order independence: a vote must not depend on which vectors ran before it.  Every
/// sim / gate vote listed in the files must also hold on a machine set constructed afresh for
/// that one vector (state such as RAM, bank and ports in an oracle must not leak between
/// vectors).
#[test]
fn every_listed_vote_holds_on_freshly_constructed_machines() {
    let vectors = load_vectors().unwrap();
    let mut checked = 0;
    for v in &vectors {
        for who in [Who::Sim, Who::Gate]
            .into_iter()
            .filter(|w| v.oracles.contains(w))
        {
            let mut fresh = Machines::new();
            let failures = run_vector(v, &mut fresh);
            assert!(
                failures.iter().all(|f| f.who != who),
                "{} fails on a fresh {}: {failures:?}",
                v.id,
                who.word()
            );
            checked += 1;
        }
    }
    assert!(checked >= 200, "{checked} votes checked");
}

//! The mutation audit client (`mutation.rs`, VER18 7.6): the command line, the committed
//! receipts and the adequacy manifest, and a small real audit.

use ingot4_proofs::cli::{main_with, parse, run, run_adequacy_evidence, run_mutation, Cmd};
use ingot4_proofs::mutation::{
    audit, default_threads, evidence_text, Mode, DEFAULT_MANIFEST, LOCKSTEP_CLOCKS, RECEIPT_FULL,
    RECEIPT_SAMPLE, SAMPLE_STRIDE, SCHEMA,
};
use std::path::PathBuf;

const FULL: &str = include_str!("../receipts/mutation.txt");
const SAMPLE: &str = include_str!("../receipts/mutation-sample.txt");
const MANIFEST: &str = include_str!("../evidence/hw-adequacy.json");

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn os(a: &[&str]) -> Vec<Option<String>> {
    a.iter().map(|s| Some(s.to_string())).collect()
}

#[test]
fn the_verbs_parse_with_their_modes_and_paths_and_nothing_else() {
    assert_eq!(
        parse(&args(&["gen-mutation"])),
        Some(Cmd::GenMutation(Mode::FULL, PathBuf::from(RECEIPT_FULL)))
    );
    assert_eq!(
        parse(&args(&["check-mutation", "--sample"])),
        Some(Cmd::CheckMutation(
            Mode::SAMPLE,
            PathBuf::from(RECEIPT_SAMPLE)
        ))
    );
    assert_eq!(
        parse(&args(&["gen-mutation", "--sample", "--receipt", "x"])),
        Some(Cmd::GenMutation(Mode::SAMPLE, PathBuf::from("x")))
    );
    assert_eq!(
        parse(&args(&["check-mutation", "--receipt", "y"])),
        Some(Cmd::CheckMutation(Mode::FULL, PathBuf::from("y")))
    );
    assert_eq!(parse(&args(&["gen-mutation", "--receipt"])), None);
    assert_eq!(parse(&args(&["gen-mutation", "--sample", "z"])), None);
    assert_eq!(
        parse(&args(&["gen-adequacy-evidence"])),
        Some(Cmd::GenAdequacyEvidence(PathBuf::from(DEFAULT_MANIFEST)))
    );
    assert_eq!(
        parse(&args(&["check-adequacy-evidence", "--manifest", "m"])),
        Some(Cmd::CheckAdequacyEvidence(PathBuf::from("m")))
    );
    assert_eq!(parse(&args(&["check-adequacy-evidence", "m"])), None);
    assert_eq!(
        parse(&args(&["gen-cpu-frame"])),
        Some(Cmd::GenCpuFrame(PathBuf::from("receipts/cpu-frame.txt")))
    );
    assert_eq!(
        parse(&args(&["check-cpu-frame", "--receipt", "f"])),
        Some(Cmd::CheckCpuFrame(PathBuf::from("f")))
    );
    assert_eq!(Mode::FULL.word(), "full");
    assert_eq!(Mode::SAMPLE.word(), "sample");
    assert_eq!(Mode::SAMPLE.stride, SAMPLE_STRIDE);
    assert!(default_threads() >= 1);
}

#[test]
fn the_committed_receipts_are_closed_and_have_no_gap() {
    for (name, text, mode) in [
        ("full", FULL, "mode full stride 1 "),
        ("sample", SAMPLE, "mode sample stride 16 "),
    ] {
        assert!(
            text.starts_with("hw-adequacy 1\nchip ingot4\nspec VER18-7.6\n"),
            "{name}"
        );
        assert!(text.contains(mode), "{name}");
        assert!(text.contains(&format!("lockstep-clocks {LOCKSTEP_CLOCKS}")));
        let (body, end) = text.rsplit_once("end ").expect("an end line");
        assert_eq!(
            end.trim_end(),
            coding_adventures_sha256::sha256_hex(body.as_bytes()),
            "{name}"
        );
        for l in text.lines() {
            assert!(
                !l.starts_with("gap ") && !l.starts_with("unknown "),
                "{name}: {l}"
            );
            assert!(!l.contains("verdict FAIL"), "{name}: {l}");
        }
        assert_eq!(hw_proof::labels::forbidden_word_in(text), None, "{name}");
        // Every mutation line adds up.
        let mut targets = 0;
        for l in text.lines().filter(|l| l.starts_with("mutation ")) {
            let num = |k: &str| -> usize {
                let mut it = l.split(' ');
                while let Some(t) = it.next() {
                    if t == k {
                        return it.next().unwrap().parse().unwrap();
                    }
                }
                panic!("{l} lacks {k}")
            };
            assert_eq!(
                num("killed") + num("equivalent") + num("unknown") + num("gaps"),
                num("mutants"),
                "{l}"
            );
            assert_eq!((num("unknown"), num("gaps")), (0, 0));
            targets += 1;
        }
        assert_eq!(targets, 13, "{name}: eleven blocks and two CPUs");
    }
    // The frame claim is among the killers of both CPUs in the full receipt.
    for w in [8, 12] {
        assert!(FULL.contains(&format!(
            "kill gate/ingot4/cpu-w{w} gate/ingot4/cpu-w{w}/frame killed "
        )));
    }
    // The mutant that found the hole is not a survivor.
    assert!(!FULL.contains("c96/in0-const1"));
}

#[test]
fn the_adequacy_manifest_is_the_translation_of_the_full_receipt() {
    assert_eq!(evidence_text(RECEIPT_FULL, FULL).unwrap(), MANIFEST);
    assert!(MANIFEST.contains(&format!("\"schema\": \"{SCHEMA}\"")));
    assert!(!MANIFEST.contains("proved"));
    let digest = coding_adventures_sha256::sha256_hex(FULL.as_bytes());
    assert!(MANIFEST.contains(&format!(
        "\"file\": \"{RECEIPT_FULL}\", \"sha256\": \"{digest}\""
    )));
    // One row per mutation line and per vacuity line.
    let want = FULL
        .lines()
        .filter(|l| l.starts_with("mutation ") || l.starts_with("vacuity "))
        .count();
    assert_eq!(MANIFEST.matches("\"kind\"").count(), want);
    // A CPU row is tested (it has abs-equal equivalents), a block row is checked.
    let row = |id: &str| {
        MANIFEST
            .lines()
            .find(|l| l.contains(&format!("\"id\": \"{id}\"")))
            .unwrap()
            .to_string()
    };
    assert!(row("gate/ingot4/cpu-w8/mutation").contains("\"rung\": \"tested\""));
    assert!(row("gate/ingot4/alu/mutation").contains("\"rung\": \"checked\""));
    // A changed receipt changes the manifest.
    assert_ne!(
        evidence_text(RECEIPT_FULL, &FULL.replacen("killed 967", "killed 966", 1)).unwrap(),
        MANIFEST
    );
}

#[test]
fn a_malformed_receipt_does_not_translate() {
    let bad_label = FULL.replacen("label mutation_adequacy", "label something_else", 1);
    assert!(evidence_text("f", &bad_label)
        .unwrap_err()
        .contains("label"));
    let no_label: String = FULL
        .lines()
        .map(|l| {
            if l.starts_with("mutation ") {
                l.rsplit_once(" label ").unwrap().0.to_string()
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(evidence_text("f", &no_label).is_err());
    assert!(evidence_text("f", "mutation\n").is_err());
    assert!(evidence_text("f", "vacuity inv x\n").is_err());
    assert!(evidence_text("f", "").is_err());
}

#[test]
fn the_adequacy_evidence_verbs_check_and_refuse() {
    let (code, out, _) = run(&Cmd::CheckAdequacyEvidence(PathBuf::from(DEFAULT_MANIFEST)));
    assert_eq!(code, 0, "{out:?}");
    let (code, _, err) =
        run_adequacy_evidence(&Cmd::CheckAdequacyEvidence(PathBuf::from("no/such.json")));
    assert_eq!(code, 2, "{err:?}");
    let (code, _, err) = run_adequacy_evidence(&Cmd::GenAdequacyEvidence(PathBuf::from("../x")));
    assert_eq!(code, 2, "{err:?}");
    let (code, _, _) = run_adequacy_evidence(&Cmd::CheckEvidence(PathBuf::from("x")));
    assert_eq!(code, 2);
    let (code, _, _) = run_mutation(&Cmd::CheckEvidence(PathBuf::from("x")), 1);
    assert_eq!(code, 2);
    let (code, _, err) = run_mutation(&Cmd::CheckMutation(Mode::SAMPLE, PathBuf::from("../x")), 1);
    assert_eq!(code, 2, "{err:?}");
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(
        main_with(&os(&["check-adequacy-evidence"]), &mut out, &mut err),
        0
    );
    assert_eq!(
        main_with(&os(&["check-adequacy-evidence", "x"]), &mut out, &mut err),
        2
    );
    assert!(String::from_utf8(err).unwrap().contains("check-mutation"));
}

#[test]
fn a_small_real_audit_gen_then_check_is_byte_exact_whatever_the_thread_count() {
    // Every 1999th mutant: a handful per netlist, the whole machinery (one audit is most of a
    // minute: the output-dependence rows dominate, not the mutants).
    let mode = Mode {
        stride: 1999,
        offset: 3,
    };
    let dir = std::env::temp_dir().join(format!("ingot4-mutation-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("m.txt");
    // Unreadable receipts are exit 2 before any work is done.
    let (code, out, _) = run_mutation(&Cmd::CheckMutation(mode, path.clone()), 1);
    assert_eq!((code, out.len()), (2, 0));
    std::fs::write(&path, [0xffu8, 0xfe]).unwrap();
    let (code, _, _) = run_mutation(&Cmd::CheckMutation(mode, path.clone()), 1);
    assert_eq!(code, 2);
    let (code, out, err) = run_mutation(&Cmd::GenMutation(mode, path.clone()), 3);
    assert_eq!(code, 0, "{out:?} {err:?}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("mode sample stride 1999 offset 3 "));
    assert_eq!(
        text.matches("\nmutation ").count() + usize::from(text.starts_with("mutation ")),
        13
    );
    // One thread, same bytes.
    let (code, out, err) = run_mutation(&Cmd::CheckMutation(mode, path.clone()), 1);
    assert_eq!(code, 0, "{out:?} {err:?}");
    assert!(out.last().unwrap().ends_with("is current"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_stale_receipt_is_a_finding_and_names_the_first_differing_line() {
    // The comparison `check-mutation` makes, on the committed text and an edited copy.
    let edited = SAMPLE.replacen("killed", "kileld", 1);
    let e = hw_proof::compare(SAMPLE, &edited).unwrap_err().to_string();
    assert!(e.contains("line"), "{e}");
    assert!(hw_proof::compare(SAMPLE, SAMPLE).is_ok());
    let _ = audit;
}

//! The mutation audit client (`mutation.rs`, VER18 7.6): the command line, the committed
//! receipts and the adequacy manifest, and a small real audit.

use ingot4_proofs::cli::{main_with, parse, run, run_adequacy_evidence, run_mutation, Cmd};
use ingot4_proofs::mutation::{
    cross_check, evidence_text, Mode, DEFAULT_MANIFEST, RECEIPT_FULL, RECEIPT_SAMPLE,
    SAMPLE_STRIDE, SCHEMA,
};
use std::path::PathBuf;

const FULL: &str = include_str!("../receipts/mutation.txt");
const SAMPLE: &str = include_str!("../receipts/mutation-sample.txt");
const MANIFEST: &str = include_str!("../evidence/hw-adequacy.json");

/// Re-seal a receipt body with a correct `end` digest, so an edit is judged on its content.
fn seal(body: &str) -> String {
    let body = body.rsplit_once("end ").unwrap().0.to_string();
    format!(
        "{body}end {}\n",
        coding_adventures_sha256::sha256_hex(body.as_bytes())
    )
}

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
        assert!(text.contains(" walk-clocks "), "{name}");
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

/// Every equivalent line says its form, its rung and (for `inv-equal`) the invariant and the
/// digest of the predicate it leaned on; the label of a row says what the run covered.
#[test]
fn every_equivalent_names_its_rung_and_the_labels_say_what_was_covered() {
    for (name, text) in [("full", FULL), ("sample", SAMPLE)] {
        for l in text.lines().filter(|l| l.starts_with("equivalent ")) {
            let form = l.split(" form ").nth(1).unwrap().split(' ').next().unwrap();
            let rung = l.split(" rung ").nth(1).unwrap().split(' ').next().unwrap();
            let want = match form {
                "exhaustive" => "exhaustive",
                "abs-equal" => "tested",
                "dead" | "sat-equal" | "inv-equal" => "checked",
                other => panic!("{name}: unknown form {other}"),
            };
            assert_eq!(rung, want, "{name}: {l}");
            if form == "inv-equal" {
                let d = l.split(" detail ").nth(1).unwrap();
                let (under, rest) = d.split_once(",inv=").expect(l);
                let (inv, rst) = rest.split_once(",rst=").expect(l);
                assert!(under.starts_with("under=gate/ingot4/"), "{l}");
                assert_eq!((inv.len(), rst.len()), (64, 64), "{l}");
            }
        }
    }
    assert!(FULL.contains("label mutation_adequacy:_every_single-site_mutant"));
    assert!(!SAMPLE.contains("every_single-site_mutant"));
    assert!(SAMPLE.contains("every_sampled_mutant_(1_in_16)"));
    // The frame claim retires every abs-equal: nothing in either receipt is merely tested.
    assert!(!FULL.contains(" form abs-equal "));
    assert!(!FULL.contains("some_equivalents_are_tested"));
    // The first-byte frame invariant is among the invariants the CPU equivalences lean on.
    assert!(FULL.contains("under=gate/ingot4/cpu-w8/frame/inv,inv="));
}

#[test]
fn the_adequacy_manifest_is_the_translation_of_the_full_receipt() {
    assert_eq!(evidence_text(RECEIPT_FULL, FULL).unwrap(), MANIFEST);
    assert!(MANIFEST.contains(&format!("\"schema\": \"{SCHEMA}\"")));
    assert!(!MANIFEST.contains(concat!("pro", "ved")));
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
    // Every row, CPU included, is checked: no equivalent is a sample any more.
    let row = |id: &str| {
        MANIFEST
            .lines()
            .find(|l| l.contains(&format!("\"id\": \"{id}\"")))
            .unwrap()
            .to_string()
    };
    assert!(row("gate/ingot4/cpu-w8/mutation").contains("\"rung\": \"checked\""));
    assert!(row("gate/ingot4/alu/mutation").contains("\"rung\": \"checked\""));
    // A changed receipt changes the manifest.
    assert_ne!(
        evidence_text(
            RECEIPT_FULL,
            &seal(&FULL.replacen("killed 967", "killed 966", 1))
        )
        .unwrap(),
        MANIFEST
    );
}

#[test]
fn a_malformed_receipt_does_not_translate() {
    let bad_label = seal(&FULL.replacen("label mutation_adequacy", "label something_else", 1));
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

/// The manifest rests on a complete full run and on nothing less.
#[test]
fn only_a_complete_full_receipt_translates() {
    // A sample receipt, however well formed, is refused.
    let e = evidence_text("f", SAMPLE).unwrap_err();
    assert!(e.contains("not a full run"), "{e}");
    // A receipt whose end digest is wrong (any edit) is refused.
    let edited = FULL.replacen("killed 967", "killed 966", 1);
    let e = evidence_text("f", &edited).unwrap_err();
    assert!(e.contains("end digest"), "{e}");
    // A truncated receipt has no end line.
    let cut: String = FULL.lines().take(10).collect::<Vec<_>>().join("\n");
    assert!(evidence_text("f", &cut).is_err());
    // Re-sealing does not help when the content is a finding: a gap, an unknown, a failed
    // vacuity row, or the label of a sample on a full receipt.
    let gap = seal(&FULL.replacen("unknown 0 gaps 0", "unknown 0 gaps 1", 1));
    assert!(evidence_text("f", &gap).unwrap_err().contains("gap"));
    let unk = seal(&FULL.replacen("unknown 0 gaps", "unknown 1 gaps", 1));
    assert!(evidence_text("f", &unk).unwrap_err().contains("unknown"));
    let fail = seal(&FULL.replacen(" verdict pass ", " verdict FAIL ", 1));
    assert!(evidence_text("f", &fail).unwrap_err().contains("failed"));
    let sample_label = seal(&FULL.replacen(
        "label mutation_adequacy:_every_single-site_mutant",
        "label mutation_adequacy_of_a_sample:_every_sampled_mutant_(1_in_16)",
        1,
    ));
    assert!(evidence_text("f", &sample_label)
        .unwrap_err()
        .contains("full-run label"));
    // The honest receipt is accepted.
    assert!(evidence_text("f", FULL).is_ok());
}

fn totals_of(full: &str) -> Vec<(String, usize)> {
    full.lines()
        .filter(|l| l.starts_with("mutation "))
        .map(|l| {
            let t = l.split(' ').nth(1).unwrap().to_string();
            let n = l
                .split(" mutants ")
                .nth(1)
                .unwrap()
                .split(' ')
                .next()
                .unwrap();
            (t, n.parse().unwrap())
        })
        .collect()
}

/// `check-mutation --sample` also re-derives what it can of the full receipt (VER18 7.6.5).
#[test]
fn the_sample_is_cross_checked_against_the_full_receipt() {
    let totals = totals_of(FULL);
    cross_check(SAMPLE, FULL, &totals).expect("the committed receipts agree");
    // A full receipt for other netlists, or other claim sets.
    let stale = FULL.replacen("netlist hnlf-sha256:", "netlist hnlf-sha256:0", 1);
    assert!(cross_check(SAMPLE, &stale, &totals)
        .unwrap_err()
        .contains("netlist"));
    let claims = FULL.replacen("claims ", "claims x,", 1);
    assert!(cross_check(SAMPLE, &claims, &totals)
        .unwrap_err()
        .contains("claims"));
    // A full receipt that does not cover the netlist's whole mutant list as derived now.
    let mut short = totals.clone();
    short[0].1 += 1;
    assert!(cross_check(SAMPLE, FULL, &short)
        .unwrap_err()
        .contains("mutants"));
    // One that does not account for every mutant.
    let lost = FULL.replacen(" equivalent ", " equivalent 1", 1);
    assert!(cross_check(SAMPLE, &lost, &totals).is_err());
    // One that lacks an equivalent the sample found, or has it with another digest.
    let first = SAMPLE
        .lines()
        .find(|l| l.starts_with("equivalent ") && l.contains("inv-equal"))
        .unwrap();
    let missing = FULL.replacen(&format!("{first}\n"), "", 1);
    assert!(cross_check(SAMPLE, &missing, &totals)
        .unwrap_err()
        .contains("not in the full receipt"));
    let other = FULL.replacen(first, &first.replacen("inv=", "inv=0", 1), 1);
    assert!(cross_check(SAMPLE, &other, &totals).is_err());
    // One whose vacuity section differs by a byte.
    let vac = FULL.replacen("vacuity inv ", "vacuity  inv ", 1);
    assert!(cross_check(SAMPLE, &vac, &totals)
        .unwrap_err()
        .contains("vacuity"));
    // One that is not a full run.
    assert!(cross_check(SAMPLE, SAMPLE, &totals)
        .unwrap_err()
        .contains("mode full"));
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
    let (code, _, _) = run_mutation(&Cmd::CheckEvidence(PathBuf::from("x")));
    assert_eq!(code, 2);
    let (code, _, err) = run_mutation(&Cmd::CheckMutation(Mode::SAMPLE, PathBuf::from("../x")));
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
fn a_small_real_audit_gen_then_check_is_byte_exact() {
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
    let (code, out, _) = run_mutation(&Cmd::CheckMutation(mode, path.clone()));
    assert_eq!((code, out.len()), (2, 0));
    std::fs::write(&path, [0xffu8, 0xfe]).unwrap();
    let (code, _, _) = run_mutation(&Cmd::CheckMutation(mode, path.clone()));
    assert_eq!(code, 2);
    let (code, out, err) = run_mutation(&Cmd::GenMutation(mode, path.clone()));
    assert_eq!(code, 0, "{out:?} {err:?}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("mode sample stride 1999 offset 3 "));
    assert_eq!(
        text.matches("\nmutation ").count() + usize::from(text.starts_with("mutation ")),
        13
    );
    // Same bytes again.
    let (code, out, err) = run_mutation(&Cmd::CheckMutation(mode, path.clone()));
    assert_eq!(code, 0, "{out:?} {err:?}");
    assert!(out.iter().any(|l| l.ends_with("is current")), "{out:?}");
    // A sample check also cross-checks against the committed full receipt.
    assert!(
        out.last()
            .unwrap()
            .contains("agrees with receipts/mutation.txt"),
        "{out:?}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_stale_receipt_is_a_finding_and_names_the_first_differing_line() {
    // The comparison `check-mutation` makes, on the committed text and an edited copy.
    let edited = SAMPLE.replacen("killed", "kileld", 1);
    let e = hw_proof::compare(SAMPLE, &edited).unwrap_err().to_string();
    assert!(e.contains("line"), "{e}");
    assert!(hw_proof::compare(SAMPLE, SAMPLE).is_ok());
}

const ROWS: [&str; 3] = [
    include_str!("../receipts/blocks.txt"),
    include_str!("../receipts/cpu.txt"),
    include_str!("../receipts/cpu-frame.txt"),
];

/// The rows of the claim `id` (the claim's own row, or its `/base` and `/step` rows).
fn rows_of(id: &str) -> Vec<&'static str> {
    ROWS.iter()
        .flat_map(|t| t.lines())
        .filter(|l| {
            l.strip_prefix("claim ")
                .and_then(|r| r.split(' ').next())
                .is_some_and(|r| r == id || r.starts_with(&format!("{id}/")))
        })
        .collect()
}

/// A reader can match the audit's claim list with the receipts of the claims themselves: every
/// `id@digest` of a `mutation` line is the `spec` column of that claim's rows.
#[test]
fn every_claim_of_the_audit_is_named_with_the_spec_digest_its_rows_print() {
    let mut seen = 0;
    for l in FULL.lines().filter(|l| l.starts_with("mutation ")) {
        let claims = l
            .split(" claims ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap();
        for c in claims.split(',') {
            let (id, digest) = c.split_once('@').unwrap_or_else(|| panic!("{c}"));
            assert_eq!(digest.len(), 64, "{c}");
            let rows = rows_of(id);
            assert!(!rows.is_empty(), "no row of {id}");
            assert!(
                rows.iter().any(|r| r.contains(&format!(" spec {digest} "))),
                "{id}: no row prints spec {digest}"
            );
            seen += 1;
        }
    }
    assert!(seen > 40, "{seen}");
}

/// The digests an `inv-equal` equivalent prints are the `inv=` and `rst=` of the iface of the
/// invariant claim's own rows.
#[test]
fn an_inv_equal_names_the_digests_of_the_row_it_cites() {
    let mut seen = 0;
    for l in FULL.lines().filter(|l| l.contains(" form inv-equal ")) {
        let d = l.split(" detail ").nth(1).unwrap();
        let (id, rest) = d
            .strip_prefix("under=")
            .unwrap()
            .split_once(",inv=")
            .unwrap();
        let (inv, rst) = rest.split_once(",rst=").unwrap();
        let want = format!("K=1,inv={inv},rst={rst}");
        assert!(
            rows_of(id)
                .iter()
                .any(|r| r.contains(&format!(" iface {want} "))
                    || r.ends_with(&format!(" iface {want}"))),
            "{l}: no row of {id} has iface {want}"
        );
        seen += 1;
    }
    assert_eq!(seen, 16);
}

#[test]
fn a_weakened_specification_under_an_unchanged_id_is_not_the_same_receipt() {
    let totals = totals_of(FULL);
    // The full receipt names a different spec digest for one claim (the id is unchanged).
    let i = FULL.find('@').unwrap() + 1;
    let mut weakened = FULL.to_string();
    let flipped = if &FULL[i..=i] == "0" { "1" } else { "0" };
    weakened.replace_range(i..=i, flipped);
    let e = cross_check(SAMPLE, &weakened, &totals).unwrap_err();
    assert!(e.contains("claims"), "{e}");
    // And so does a sample that names a different one.
    let mut other = SAMPLE.to_string();
    let j = SAMPLE.find('@').unwrap() + 1;
    let flipped = if &SAMPLE[j..=j] == "0" { "1" } else { "0" };
    other.replace_range(j..=j, flipped);
    assert!(cross_check(&other, FULL, &totals)
        .unwrap_err()
        .contains("claims"));
}

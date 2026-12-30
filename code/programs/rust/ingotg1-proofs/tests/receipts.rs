//! The receipts: current, complete, honest in their words, tamper-evident; the evidence manifest
//! is exactly their translation; the command line behaves on every path.

mod common;

use common::{blocks, specs};
use hw_proof::labels::{forbidden_word_in, forbidden_word_in_id, FORBIDDEN_WORDS};
use hw_proof::Failure;
use ingotg1_proofs::cli::{main_with, parse, run, run_built, run_evidence, run_with, Cmd};
use ingotg1_proofs::evidence::{
    assumptions, compare, manifest_text, parse_receipt, rungs, DEFAULT_MANIFEST, RECEIPTS,
};
use ingotg1_proofs::{check_bytes, compare_receipt, generate, Receipt};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const BLOCKS: &str = include_str!("../receipts/blocks.txt");
const TOP: &str = include_str!("../receipts/top.txt");
const MANIFEST: &str = include_str!("../evidence/hw-claims.json");

fn generated(which: Receipt) -> &'static String {
    static B: OnceLock<String> = OnceLock::new();
    static T: OnceLock<String> = OnceLock::new();
    let cell = if which == Receipt::Blocks { &B } else { &T };
    cell.get_or_init(|| generate(which, blocks(), specs()).expect("generates").text)
}

fn scratch(tag: &str) -> common::Scratch {
    common::Scratch::new(tag)
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

// ------------------------------------------------------------- the receipts --

#[test]
fn the_committed_receipts_are_what_gen_writes_byte_for_byte() {
    assert_eq!(
        generated(Receipt::Blocks),
        BLOCKS,
        "run `ingotg1-proofs gen`"
    );
    assert_eq!(generated(Receipt::Top), TOP, "run `ingotg1-proofs gen-top`");
}

#[test]
fn the_receipt_rows_are_the_ones_the_obligation_table_lists() {
    let ids = |t: &str| -> Vec<String> {
        t.lines()
            .filter(|l| l.starts_with("claim "))
            .map(|l| l.split(' ').nth(1).unwrap().to_string())
            .collect()
    };
    assert_eq!(
        ids(BLOCKS),
        [
            "gate/ingotg1/lane-alu/miter",
            "gate/ingotg1/lane-alu/exhaustive",
            "gate/ingotg1/decoder/miter",
            "gate/ingotg1/decoder/exhaustive",
            "gate/ingotg1/lead/decode/miter",
            "gate/ingotg1/lead/decode/exhaustive",
            "gate/ingotg1/lead/f-counter/miter",
            "gate/ingotg1/lead/f-counter/exhaustive",
            "gate/ingotg1/lead/strobes/miter",
            "gate/ingotg1/lead/strobes/exhaustive",
        ]
    );
    assert_eq!(
        ids(TOP),
        [
            "gate/ingotg1/top/reset",
            "gate/ingotg1/top/reset-pins/miter",
            "gate/ingotg1/top/reset-pins/exhaustive",
            "gate/ingotg1/top/lane0-step/miter",
            "gate/ingotg1/top/lane0-mask/miter",
            "gate/ingotg1/top/lane1-step/miter",
            "gate/ingotg1/top/lane1-mask/miter",
            "gate/ingotg1/top/lane2-step/miter",
            "gate/ingotg1/top/lane2-mask/miter",
            "gate/ingotg1/top/lane3-step/miter",
            "gate/ingotg1/top/lane3-mask/miter",
            "gate/ingotg1/top/lane0-noninterference/miter",
            "gate/ingotg1/top/lane1-noninterference/miter",
            "gate/ingotg1/top/lane2-noninterference/miter",
            "gate/ingotg1/top/lane3-noninterference/miter",
            "gate/ingotg1/top/budget/miter",
            "gate/ingotg1/top/budget/exhaustive",
            "gate/ingotg1/top/display-b0/miter",
            "gate/ingotg1/top/display-b0/exhaustive",
            "gate/ingotg1/top/display-b1/miter",
            "gate/ingotg1/top/display-b1/exhaustive",
            "gate/ingotg1/top/display-b2/miter",
            "gate/ingotg1/top/display-b2/exhaustive",
            "gate/ingotg1/top/display-b3/miter",
            "gate/ingotg1/top/display-b3/exhaustive",
            "gate/ingotg1/top/display-b4/miter",
            "gate/ingotg1/top/display-b4/exhaustive",
            "gate/ingotg1/top/display-b5/miter",
            "gate/ingotg1/top/display-b5/exhaustive",
        ]
    );
}

#[test]
fn every_enumerated_row_is_domain_full_and_every_sat_row_has_a_certificate_and_a_control() {
    for text in [BLOCKS, TOP] {
        let (_, rows) = parse_receipt(text).unwrap();
        for r in &rows {
            if r.method == "enumerated" {
                assert_eq!(r.domain, "full", "{}", r.id);
            }
        }
        for l in text.lines().filter(|l| l.starts_with("  conflicts")) {
            assert!(l.contains("certificate ") && l.contains("control "), "{l}");
        }
    }
}

#[test]
fn the_ladder_stops_at_checked_and_exhaustive() {
    for text in [BLOCKS, TOP] {
        let (_, rows) = parse_receipt(text).unwrap();
        for r in rungs(&rows).unwrap() {
            assert!(
                matches!(r.spelling().as_str(), "checked" | "exhaustive"),
                "{}",
                r.spelling()
            );
        }
    }
}

#[test]
fn the_receipts_carry_no_forbidden_word_and_every_label_and_id_is_clean() {
    for text in [BLOCKS, TOP] {
        assert_eq!(forbidden_word_in(text), None);
        assert_eq!(forbidden_word_in(&text.replace(['_', '-'], " ")), None);
        assert!(text.is_ascii());
    }
    for which in [Receipt::Blocks, Receipt::Top] {
        let g = generate(which, blocks(), specs()).unwrap();
        for r in g.reports.iter().flat_map(|r| &r.rows) {
            assert_eq!(forbidden_word_in(&r.label), None, "{}", r.label);
            assert_eq!(forbidden_word_in_id(&r.id), None, "{}", r.id);
            assert_eq!(forbidden_word_in_id(&r.module), None);
        }
    }
    for id in [
        ingotg1_proofs::CHIP,
        ingotg1_proofs::ALU_ID,
        ingotg1_proofs::DECODER_ID,
        ingotg1_proofs::PIPE_STEP_ID,
        ingotg1_proofs::PIPE_MASK_ID,
        &ingotg1_proofs::lane_step_id(3),
        &ingotg1_proofs::lane_mask_id(3),
        ingotg1_proofs::LEAD_DECODE_ID,
        ingotg1_proofs::LEAD_F_ID,
        ingotg1_proofs::LEAD_STROBES_ID,
        ingotg1_proofs::TOP_RESET_ID,
        ingotg1_proofs::TOP_PINS_ID,
    ] {
        assert_eq!(forbidden_word_in_id(id), None, "{id}");
    }
    assert!(FORBIDDEN_WORDS.contains(&"proved"));
}

#[test]
fn the_sources_and_the_documents_carry_no_forbidden_word() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<_> = fs::read_dir(root.join("src"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.extend(
        [
            "README.md",
            "BUILD",
            "BUILD_windows",
            "Cargo.toml",
            "required_capabilities.json",
        ]
        .map(|f| root.join(f)),
    );
    // The changelog is one file per entry (CI-S20), so every shard is a document.
    files.extend(
        fs::read_dir(root.join("CHANGELOG.d"))
            .unwrap()
            .map(|e| e.unwrap().path()),
    );
    for e in fs::read_dir(root.join("tests")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "rs") && p.file_name().unwrap() != "receipts.rs" {
            files.push(p);
        }
    }
    for f in files {
        let text = fs::read_to_string(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        assert_eq!(forbidden_word_in(&text), None, "{}", f.display());
    }
}

#[test]
fn a_tampered_or_foreign_receipt_is_refused() {
    let g = generated(Receipt::Blocks);
    compare_receipt(g, BLOCKS.as_bytes()).unwrap();
    assert!(compare_receipt(g, BLOCKS.replacen("conflicts", "conflict", 1).as_bytes()).is_err());
    assert!(compare_receipt(g, &BLOCKS.as_bytes()[..BLOCKS.len() - 5]).is_err());
    assert!(compare_receipt(g, &[0xFF, 0xFE]).is_err());
    assert!(compare_receipt(g, b"").is_err());
    for which in [Receipt::Blocks, Receipt::Top] {
        match check_bytes(which, blocks(), specs(), &[0xFF]) {
            Err(Failure::Finding { .. }) => {}
            other => panic!("{other:?}"),
        }
    }
    // A receipt is not the other one.
    assert!(compare_receipt(g, TOP.as_bytes()).is_err());
}

// ------------------------------------------------------------------ evidence --

fn inputs() -> Vec<(&'static str, &'static str)> {
    vec![(RECEIPTS[0], BLOCKS), (RECEIPTS[1], TOP)]
}

#[test]
fn the_committed_manifest_is_the_translation_of_the_committed_receipts() {
    assert_eq!(
        manifest_text(&inputs()).unwrap(),
        MANIFEST,
        "run `gen-evidence`"
    );
    assert_eq!(MANIFEST.matches("\"evidence\"").count(), 39);
    assert!(!MANIFEST.contains("proved"));
    for (path, text) in inputs() {
        let digest = coding_adventures_sha256::sha256_hex(text.as_bytes());
        assert!(MANIFEST.contains(&format!("\"file\": \"{path}\", \"sha256\": \"{digest}\"")));
    }
}

#[test]
fn a_changed_receipt_makes_the_manifest_stale_and_compare_names_the_line() {
    let tampered = format!("{BLOCKS}\n");
    let t = manifest_text(&[(RECEIPTS[0], tampered.as_str()), (RECEIPTS[1], TOP)]);
    // Either the translation refuses it, or it differs from the committed manifest.
    if let Ok(m) = t {
        assert!(compare(MANIFEST, &m).is_err());
    }
    let e = compare("a\nb\n", "a\nc\n").unwrap_err();
    assert!(e.contains("stale"), "{e}");
}

#[test]
fn every_row_lists_the_sequential_assumptions_because_the_reader_knows_no_g1_block() {
    for text in [BLOCKS, TOP] {
        let (_, rows) = parse_receipt(text).unwrap();
        for r in &rows {
            let a = assumptions(r);
            for id in [
                "gate.reset.async-controls-state-independent",
                "gate.sequential.ideal-dff",
                "gate.single-clock-domain",
            ] {
                assert!(a.contains(&id), "{} lacks {id}", r.id);
            }
        }
    }
}

#[test]
fn the_translation_refuses_what_it_cannot_say() {
    assert!(manifest_text(&[(RECEIPTS[0], "junk\n")]).is_err());
    assert!(manifest_text(&[(RECEIPTS[0], "")]).is_err());
    let injected = BLOCKS.replacen("method sat-drat", "method proved", 1);
    assert!(manifest_text(&[(RECEIPTS[0], injected.as_str()), (RECEIPTS[1], TOP)]).is_err());
}

#[test]
fn evidence_gen_check_round_trip_and_every_refusal() {
    let d = scratch("evidence");
    let receipts: Vec<PathBuf> = RECEIPTS.iter().map(PathBuf::from).collect();
    let path = d.join("m.json");
    let (code, out, err) = run_evidence(&Cmd::GenEvidence(path.clone()), &receipts);
    assert_eq!((code, err.is_empty()), (0, true), "{err:?}");
    assert!(out[0].ends_with("(39 claim rows)"), "{out:?}");
    assert_eq!(fs::read_to_string(&path).unwrap(), MANIFEST);
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(path.clone()), &receipts).0,
        0
    );
    fs::write(&path, MANIFEST.replacen("checked", "exhaustive", 1)).unwrap();
    let (code, _, err) = run_evidence(&Cmd::CheckEvidence(path.clone()), &receipts);
    assert_eq!((code, err[0].contains("stale")), (1, true), "{err:?}");
    fs::write(&path, "").unwrap();
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(path.clone()), &receipts).0,
        1
    );
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(d.join("missing")), &receipts).0,
        2
    );
    fs::write(&path, [0xff, 0xfe]).unwrap();
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(path.clone()), &receipts).0,
        2
    );
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(PathBuf::from("../x")), &receipts).0,
        2
    );
    assert_eq!(
        run_evidence(&Cmd::GenEvidence(PathBuf::from("../x")), &receipts).0,
        2
    );
    let blocker = d.join("blocker");
    fs::write(&blocker, "x").unwrap();
    assert_eq!(
        run_evidence(&Cmd::GenEvidence(blocker.join("m.json")), &receipts).0,
        2
    );
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(path.clone()), &[d.join("absent")]).0,
        2
    );
    let bin = d.join("bin.txt");
    fs::write(&bin, [0xff, 0xfe]).unwrap();
    assert_eq!(run_evidence(&Cmd::GenEvidence(path.clone()), &[bin]).0, 2);
    let junk = d.join("junk.txt");
    fs::write(&junk, "junk\n").unwrap();
    assert_eq!(run_evidence(&Cmd::GenEvidence(path.clone()), &[junk]).0, 1);
    assert_eq!(run_evidence(&Cmd::Check(path), &receipts).0, 2);
}

// ------------------------------------------------------------------------ CLI --

#[test]
fn the_verbs_parse_and_bad_usage_is_refused() {
    assert_eq!(
        parse(&args(&["gen"])),
        Some(Cmd::Gen("receipts/blocks.txt".into()))
    );
    assert_eq!(
        parse(&args(&["check-top"])),
        Some(Cmd::CheckTop("receipts/top.txt".into()))
    );
    assert_eq!(
        parse(&args(&["gen-top", "--receipt", "x"])),
        Some(Cmd::GenTop("x".into()))
    );
    assert_eq!(
        parse(&args(&["check-evidence", "--manifest", "m"])),
        Some(Cmd::CheckEvidence("m".into()))
    );
    assert_eq!(
        parse(&args(&["gen-evidence"])),
        Some(Cmd::GenEvidence(DEFAULT_MANIFEST.into()))
    );
    for bad in [
        args(&[]),
        args(&["frobnicate"]),
        args(&["gen", "--manifest", "x"]),
        args(&["gen", "--receipt"]),
        args(&["gen", "x"]),
        args(&["check-evidence", "--receipt", "x"]),
    ] {
        assert_eq!(parse(&bad), None, "{bad:?}");
    }
}

#[test]
fn check_and_check_top_accept_the_committed_receipts_through_the_real_entry_point() {
    for (cmd, name) in [
        (
            Cmd::Check("receipts/blocks.txt".into()),
            "receipts/blocks.txt",
        ),
        (Cmd::CheckTop("receipts/top.txt".into()), "receipts/top.txt"),
    ] {
        let (code, out, err) = run(&cmd);
        assert_eq!((code, err.is_empty()), (0, true), "{err:?}");
        assert_eq!(out.last().unwrap(), &format!("{name} is current"));
    }
    let (code, out, _) = run(&Cmd::CheckEvidence(DEFAULT_MANIFEST.into()));
    assert_eq!(code, 0);
    assert_eq!(
        out,
        vec![format!("{DEFAULT_MANIFEST} is current (39 claim rows)")]
    );
}

#[test]
fn gen_check_and_every_file_refusal() {
    let d = scratch("cli");
    let path = d.join("top.txt");
    let (code, out, err) = run_with(&Cmd::GenTop(path.clone()), blocks(), specs());
    assert_eq!((code, err.is_empty()), (0, true), "{err:?}");
    assert!(out.last().unwrap().starts_with("wrote "));
    assert_eq!(fs::read_to_string(&path).unwrap(), TOP);
    assert_eq!(
        run_with(&Cmd::CheckTop(path.clone()), blocks(), specs()).0,
        0
    );
    // Writing again over an existing file works (atomic replace).
    assert_eq!(run_with(&Cmd::GenTop(path.clone()), blocks(), specs()).0, 0);
    // A stale receipt is a finding.
    fs::write(&path, TOP.replacen("conflicts", "conflict", 1)).unwrap();
    let (code, _, err) = run_with(&Cmd::CheckTop(path.clone()), blocks(), specs());
    assert_eq!(code, 1, "{err:?}");
    // Not UTF-8: a finding too (HW09), never a panic.
    fs::write(&path, [0xff, 0xfe]).unwrap();
    assert_eq!(
        run_with(&Cmd::CheckTop(path.clone()), blocks(), specs()).0,
        1
    );
    // Missing, oversized, `..`, a directory, a symlink.
    assert_eq!(
        run_with(&Cmd::CheckTop(d.join("missing")), blocks(), specs()).0,
        2
    );
    fs::write(&path, vec![b'a'; (1 << 20) + 1]).unwrap();
    assert_eq!(
        run_with(&Cmd::CheckTop(path.clone()), blocks(), specs()).0,
        2
    );
    assert_eq!(
        run_with(&Cmd::GenTop(PathBuf::from("../x")), blocks(), specs()).0,
        2
    );
    assert_eq!(
        run_with(&Cmd::CheckTop(d.to_path_buf()), blocks(), specs()).0,
        2
    );
    #[cfg(unix)]
    {
        let link = d.join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(run_with(&Cmd::CheckTop(link), blocks(), specs()).0, 2);
    }
    // An evidence verb handed to the proof runner is a usage error.
    assert_eq!(run_with(&Cmd::GenEvidence(path), blocks(), specs()).0, 2);
}

#[test]
fn main_with_reports_usage_and_runs_a_verb() {
    let os = |a: &[&str]| a.iter().map(|s| Some(s.to_string())).collect::<Vec<_>>();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&os(&["check-evidence"]), &mut out, &mut err), 0);
    assert!(String::from_utf8(out).unwrap().contains("is current"));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&os(&["nonsense"]), &mut out, &mut err), 2);
    assert!(String::from_utf8(err)
        .unwrap()
        .contains("usage: ingotg1-proofs"));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&[None], &mut out, &mut err), 2);
    // A standard output that cannot be written is exit 2.
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("closed"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut err = Vec::new();
    assert_eq!(
        main_with(&os(&["check-evidence"]), &mut Broken, &mut err),
        2
    );
}

#[test]
fn a_structural_refusal_is_a_finding_not_a_usage_error() {
    let (code, out, err) = ingotg1_proofs::cli::structural_refusal("the cone reaches flop 3");
    assert_eq!(code, 1);
    assert!(out.is_empty());
    assert_eq!(err.len(), 1);
    assert!(
        err[0].contains("HW10") && err[0].contains("the cone reaches flop 3"),
        "{err:?}"
    );
}

#[test]
fn a_refused_build_is_an_hw10_finding_with_exit_1_not_a_usage_error() {
    for cmd in [
        Cmd::Check("receipts/blocks.txt".into()),
        Cmd::GenTop("never-written.txt".into()),
    ] {
        let (code, out, err) = run_built(&cmd, || Err("lane 2 has 44 flops, not 45".to_string()));
        assert_eq!(code, 1);
        assert!(out.is_empty());
        let text = err.join("\n");
        assert!(text.contains("HW10"), "{text}");
        assert!(text.contains("lane 2 has 44 flops, not 45"), "{text}");
    }
    assert!(!std::path::Path::new("never-written.txt").exists());
}

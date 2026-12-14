//! VER18 section 8.8 (#20808): the receipts become assurance claim rows, and the translation
//! cannot drift, overclaim or be quietly edited.
//!
//! The tests read the **committed** receipts and manifest (no proof is re-run here: `check` and
//! `check-cpu` do that). Where a test needs a line the real receipts do not contain (a `bmc`
//! row, a hostile token) it edits a real line, so the shape stays the one `gen` writes.

use ingot4_proofs::cli::{main_with, parse, run, run_evidence, Cmd};
use ingot4_proofs::evidence::{
    assumptions, compare, manifest_text, parse_receipt, parse_row, rungs, Rung, DEFAULT_MANIFEST,
    RECEIPTS, SCHEMA,
};
use std::fs;
use std::path::PathBuf;

const BLOCKS: &str = include_str!("../receipts/blocks.txt");
const CPU: &str = include_str!("../receipts/cpu.txt");
const MANIFEST: &str = include_str!("../evidence/hw-claims.json");

fn inputs() -> Vec<(&'static str, &'static str)> {
    vec![(RECEIPTS[0], BLOCKS), (RECEIPTS[1], CPU)]
}

fn manifest() -> String {
    manifest_text(&inputs()).expect("the committed receipts translate")
}

/// The committed receipt line of row `id`.
fn line(id: &str) -> String {
    BLOCKS
        .lines()
        .chain(CPU.lines())
        .find(|l| l.starts_with(&format!("claim {id} ")))
        .unwrap_or_else(|| panic!("no receipt row {id}"))
        .to_string()
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ingot4-evidence-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

const ENUM_FULL: &str = "gate/ingot4/alu/exhaustive";
const SAT: &str = "gate/ingot4/alu/miter";
const INDUCTION: &str = "gate/ingot4/inv/stack-ptr-w8/base";
const RESET: &str = "gate/ingot4/pc-w8/reset";
const CITING: &str = "gate/ingot4/stack-w8-under-inv/miter";
const REFINE: &str = "gate/ingot4/cpu-w8/refine";
const RESTRICTED: &str = "gate/ingot4/model/stack-d3-w3-under-inv/exhaustive";

// ---------------------------------------------------------------------------
// Staleness: the manifest is exactly the translation of the receipts
// ---------------------------------------------------------------------------

#[test]
fn the_committed_manifest_matches_the_committed_receipts_byte_for_byte() {
    assert_eq!(manifest(), MANIFEST, "run `ingot4-proofs gen-evidence`");
    assert!(MANIFEST.contains(&format!("\"schema\": \"{SCHEMA}\"")));
    // The manifest binds the receipts it was made from by digest.
    for (path, text) in inputs() {
        let digest = coding_adventures_sha256::sha256_hex(text.as_bytes());
        assert!(MANIFEST.contains(&format!("\"file\": \"{path}\", \"sha256\": \"{digest}\"")));
    }
}

#[test]
fn every_receipt_row_is_a_claim_row_in_receipt_order() {
    let ids: Vec<String> = BLOCKS
        .lines()
        .chain(CPU.lines())
        .filter(|l| l.starts_with("claim "))
        .map(|l| l.split(' ').nth(1).unwrap().to_string())
        .collect();
    assert_eq!(ids.len(), 48);
    let in_manifest: Vec<String> = MANIFEST
        .lines()
        .filter_map(|l| l.trim().strip_prefix("\"id\": \""))
        .map(|l| l.trim_end_matches("\",").to_string())
        .collect();
    assert_eq!(in_manifest, ids);
}

#[test]
fn a_changed_receipt_makes_the_committed_manifest_stale() {
    // One digit of one CNF digest, one domain, one added row, one removed row: each changes the
    // translation, and `compare` names the first differing line.
    let edits: Vec<(String, String)> = vec![
        (
            BLOCKS.replacen("cnf 6e8cd751", "cnf 7e8cd751", 1),
            CPU.to_string(),
        ),
        (
            BLOCKS.replacen("domain full", "domain restricted:x", 1),
            CPU.to_string(),
        ),
        (
            BLOCKS.replacen("budget route", "budget  route", 1),
            CPU.to_string(),
        ),
        (
            BLOCKS.to_string(),
            CPU.replacen(
                "claim gate/ingot4/cpu-w8/dbg/miter",
                "claim gate/ingot4/cpu-w8/dbg/miterx",
                1,
            ),
        ),
    ];
    let mut changed = 0;
    for (b, c) in &edits {
        match manifest_text(&[(RECEIPTS[0], b.as_str()), (RECEIPTS[1], c.as_str())]) {
            Ok(m) => {
                let e = compare(MANIFEST, &m).expect_err("the manifest must be stale");
                assert!(e.contains("is stale"), "{e}");
                changed += 1;
            }
            // A receipt that no longer parses is also a refusal, not a pass.
            Err(_) => changed += 1,
        }
    }
    assert_eq!(changed, edits.len());
    // And the untouched receipts translate to the committed bytes (the control).
    assert_eq!(
        manifest_text(&[(RECEIPTS[0], BLOCKS), (RECEIPTS[1], CPU)]).unwrap(),
        MANIFEST
    );
}

#[test]
fn compare_names_the_first_differing_line_and_clips_it() {
    assert_eq!(compare("a\nb\n", "a\nb\n"), Ok(()));
    let e = compare("a\nb\nc\n", "a\nX\nc\n").unwrap_err();
    assert!(
        e.contains("line 2 differs") && e.contains("\"b\"") && e.contains("\"X\""),
        "{e}"
    );
    let e = compare("a\n", "a\nb\n").unwrap_err();
    assert!(e.contains("<end of file>") || e.contains("line 2"), "{e}");
    let e = compare("a\nb\n", "a\n").unwrap_err();
    assert!(e.contains("line 2"), "{e}");
    // A hostile line is escaped and clipped, so it cannot shape the message.
    let long = format!("{}\n", "x\u{1b}[31m".repeat(100));
    let e = compare(&long, "ok\n").unwrap_err();
    assert!(e.len() < 400 && !e.contains('\u{1b}'), "{e}");
}

// ---------------------------------------------------------------------------
// What the rows say
// ---------------------------------------------------------------------------

#[test]
fn no_row_is_over_claimed_and_the_ladder_stops_at_checked() {
    // None of the words the engine forbids (VER18 8.6), the strongest rung's among them, is in
    // the manifest.
    for w in hw_proof::labels::FORBIDDEN_WORDS {
        assert!(!MANIFEST.contains(w), "the manifest contains {w}");
    }
    assert_eq!(hw_proof::labels::forbidden_word_in(MANIFEST), None);
    for (_, text) in inputs() {
        let (_, rows) = parse_receipt(text).unwrap();
        for r in rungs(&rows).unwrap() {
            assert!(r <= Rung::Checked);
        }
    }
    // The only generator labels are the two a DRAT result can carry.
    for l in MANIFEST.lines().filter(|l| l.contains("\"label\": ")) {
        assert!(l.contains("\"label\": \"checked\""), "{l}");
    }
}

#[test]
fn methods_follow_the_receipt_and_rungs_follow_the_methods() {
    let (_, rows) = parse_receipt(BLOCKS).unwrap();
    let (_, cpu_rows) = parse_receipt(CPU).unwrap();
    let all: Vec<_> = rows.into_iter().chain(cpu_rows).collect();
    let ranks = rungs(&all).unwrap();
    let (mut enumerated, mut sat, mut induction) = (0, 0, 0);
    for (r, rung) in all.iter().zip(&ranks) {
        let spelled = |m: &str, g: &str| {
            let at = MANIFEST.find(&format!("\"id\": \"{}\"", r.id)).unwrap();
            let block = &MANIFEST[at..(at + 1400).min(MANIFEST.len())];
            assert!(block.contains(&format!("\"method\": \"{m}\"")), "{}", r.id);
            assert!(block.contains(&format!("\"rung\": \"{g}\"")), "{}", r.id);
        };
        match (r.method.as_str(), r.domain.as_str()) {
            ("enumerated", "full") => {
                enumerated += 1;
                assert_eq!(*rung, Rung::Exhaustive);
                spelled("enumerated", "exhaustive");
            }
            ("enumerated", _) => {
                enumerated += 1;
                assert_eq!(*rung, Rung::Tested);
                spelled("enumerated", "tested");
            }
            ("sat-drat", _) => {
                sat += 1;
                assert_eq!(*rung, Rung::Checked);
                spelled("sat-drat", "checked");
            }
            ("induction", _) => {
                induction += 1;
                assert_eq!(*rung, Rung::Checked);
                spelled("induction(1)", "checked");
            }
            other => panic!("unexpected method {other:?}"),
        }
    }
    assert_eq!((enumerated, sat, induction), (8, 30, 10));
}

#[test]
fn a_citing_row_cites_every_row_it_rests_on_and_ranks_with_the_weakest() {
    let (_, rows) = parse_receipt(BLOCKS).unwrap();
    let ranks = rungs(&rows).unwrap();
    let at = |id: &str| rows.iter().position(|r| r.id == id).unwrap();
    assert_eq!(rows[at(CITING)].cites.len(), 3);
    assert_eq!(ranks[at(CITING)], Rung::Checked);
    // A restricted enumeration that cites stays `tested`: min(tested, checked, ...).
    assert_eq!(ranks[at(RESTRICTED)], Rung::Tested);
    // Weakening a cited row weakens the citing row.
    let mut weak = rows.clone();
    weak[at("gate/ingot4/inv/stack-ptr-w8/step")].bounded = Some(3);
    let ranks = rungs(&weak).unwrap();
    assert_eq!(ranks[at(CITING)], Rung::Bounded(3));
    assert_eq!(
        ranks[at("gate/ingot4/inv/stack-ptr-w8/step")],
        Rung::Bounded(3)
    );
}

#[test]
fn every_row_lists_assumptions_from_ver18_section_9_and_every_sat_row_keeps_the_tool_trust_ids_open(
) {
    for (_, text) in inputs() {
        let (_, rows) = parse_receipt(text).unwrap();
        for r in rows {
            let a = assumptions(&r);
            assert!(
                a.windows(2).all(|w| w[0] < w[1]),
                "{} is sorted and unique",
                r.id
            );
            assert!(a.contains(&"gate.model.is-netlist") && a.contains(&"gate.primitives.correct"));
            let sat = r.method != "enumerated";
            for t in ["tcb.drat.checker-correct", "tcb.bitblast.encoding-correct"] {
                assert_eq!(a.contains(&t), sat, "{} {t}", r.id);
            }
        }
    }
    let row = |id: &str| parse_row(&line(id)).unwrap();
    // Combinational and sequential blocks differ by the cut-model ids only.
    assert!(!assumptions(&row(SAT)).contains(&"gate.sequential.ideal-dff"));
    assert!(assumptions(&row("gate/ingot4/pc-w8/miter")).contains(&"gate.sequential.ideal-dff"));
    assert!(assumptions(&row(INDUCTION)).contains(&"gate.single-clock-domain"));
    // A reset row adds the reset-clock id; a refinement adds the ISA, memory and clock ids.
    assert!(assumptions(&row(RESET)).contains(&"gate.reset.single-clock"));
    assert!(!assumptions(&row(SAT)).contains(&"gate.reset.single-clock"));
    let refine = assumptions(&row(REFINE));
    for id in [
        "gate.isa-model.rust-not-warrant",
        "gate.isa-model.matches-oracles",
        "gate.memory.abstraction",
        "gate.rom.latency-zero",
        "gate.clocking.bounded-cycles-per-instruction",
        "gate.isa-equivalence",
        "gate.reset.single-clock",
    ] {
        assert!(refine.contains(&id), "{id}");
    }
    assert_eq!(refine.len(), 16);
    assert!(assumptions(&row("gate/ingot4/cpu-w8/reset")).contains(&"gate.reset.single-clock"));
    assert!(!assumptions(&row(CITING)).contains(&"gate.isa-model.rust-not-warrant"));
}

#[test]
fn a_collapsed_miter_says_so_and_a_bounded_row_says_its_bound() {
    let collapsed = BLOCKS
        .lines()
        .find(|l| l.contains("collapsed propagation-only"))
        .unwrap();
    let id = collapsed.split(' ').nth(1).unwrap();
    let at = MANIFEST.find(&format!("\"id\": \"{id}\"")).unwrap();
    assert!(MANIFEST[at..(at + 1400).min(MANIFEST.len())]
        .contains("\"certificate_kind\": \"trivial-miter\""));
    // A `bmc(N)` row (none in the Ingot-4 receipts) is bounded and below exhaustive.
    let bmc = line(SAT) + " kind bmc bounded 6 cites -";
    let row = parse_row(&bmc).unwrap();
    assert_eq!(row.bounded, Some(6));
    let (chip, _) = parse_receipt(BLOCKS).unwrap();
    let receipt = format!(
        "hw-proof 1\nchip {chip}\nbudget route conflicts 1 check-work 1\nenum-bits 8\n{bmc}\nend\n"
    );
    let m = manifest_text(&[("r.txt", receipt.as_str())]).unwrap();
    assert!(
        m.contains("\"rung\": \"bounded(6)\"") && m.contains("\"label\": \"bounded(6)\""),
        "{m}"
    );
    assert_eq!(Rung::Bounded(6).spelling(), "bounded(6)");
    assert!(Rung::Bounded(6) < Rung::Exhaustive && Rung::Tested < Rung::Bounded(0));
}

// ---------------------------------------------------------------------------
// Hostile receipts are refused, never translated
// ---------------------------------------------------------------------------

fn refuses_row(text: &str, needle: &str) {
    match parse_row(text) {
        Ok(_) => panic!("accepted {text:?}"),
        Err(e) => assert!(e.contains(needle), "{e}"),
    }
}

#[test]
fn a_receipt_row_must_be_exactly_the_row_gen_writes() {
    let sat = line(SAT);
    let en = line(ENUM_FULL);
    assert!(parse_row(&sat).is_ok() && parse_row(&en).is_ok());
    refuses_row(&sat.replacen("claim ", "claim  ", 1), "bad token");
    refuses_row(&sat.replacen("claim ", "clam ", 1), "must start with");
    refuses_row("claim", "must start with");
    refuses_row(&format!("{sat} extra"), "words after the id");
    refuses_row(
        &sat.replacen(" netlist ", " netlisx ", 1),
        "expected field netlist",
    );
    refuses_row(
        &sat.replacen("method sat-drat", "method kernel", 1),
        "unknown method",
    );
    refuses_row(
        &sat.replacen("verdict unsat", "verdict enumerated-equal", 1),
        "does not fit",
    );
    refuses_row(
        &en.replacen("verdict enumerated-equal", "verdict unsat", 1),
        "does not fit",
    );
    refuses_row(&sat.replacen("cnf 6e8c", "cnf 6E8C", 1), "not 64 hex");
    refuses_row(&sat.replacen("cnf 6e8c", "cnf 6e8c0", 1), "not 64 hex");
    refuses_row(
        &en.replacen("cnf -", &format!("cnf {}", "a".repeat(64)), 1),
        "no cnf",
    );
    refuses_row(
        &sat.replace(
            &format!(
                "cnf {}",
                "6e8cd751592e25ef1e70e783b7d63ec3b6fab763aac74ff9c910e3a870c0fa30"
            ),
            "cnf -",
        ),
        "no cnf",
    );
    refuses_row(
        &sat.replacen("domain -", "domain everything", 1),
        "not -, full or restricted",
    );
    refuses_row(
        &sat.replacen(" k - ", " k x ", 1),
        "k must be a plain number",
    );
    refuses_row(
        &en.replacen("cases 8192", "cases many", 1),
        "cases must be a plain number",
    );
    refuses_row(
        &en.replacen("cases 8192", "cases -", 1),
        "positive case count",
    );
    refuses_row(
        &en.replacen("cases 8192", "cases 0", 1),
        "positive case count",
    );
    let cites = line(CITING);
    assert_eq!(parse_row(&cites).unwrap().cites.len(), 3);
    refuses_row(
        &cites.replacen("bounded -", "bounded x", 1),
        "bounded must be a plain number",
    );
    refuses_row(
        &cites.replacen(" kind ", " kinx ", 1),
        "expected field kind",
    );
    // A hostile token cannot reach the JSON.
    refuses_row(
        &sat.replacen("module ingot4_alu", "module in\"got", 1),
        "bad token",
    );
    refuses_row(
        &sat.replacen("module ingot4_alu", "module in\\got", 1),
        "bad token",
    );
    refuses_row(
        &sat.replacen("module ingot4_alu", "module a\u{1b}b", 1),
        "bad token",
    );
    refuses_row(
        &sat.replacen(
            "module ingot4_alu",
            &format!("module {}", "a".repeat(5000)),
            1,
        ),
        "bad token",
    );
}

#[test]
fn a_receipt_must_be_a_whole_receipt() {
    let ok = format!(
        "hw-proof 1\nchip ingot4\nbudget b\nenum-bits 8\n{}\nend\n",
        line(SAT)
    );
    assert!(parse_receipt(&ok).is_ok());
    let err = |t: &str, needle: &str| {
        let e = parse_receipt(t).expect_err("refused");
        assert!(e.contains(needle), "{e}");
    };
    err(ok.trim_end(), "ends with a newline");
    err("hw-proof 1\nend\n", "not a hw-proof 1 receipt");
    err(
        &ok.replacen("hw-proof 1", "hw-proof 2", 1),
        "not a hw-proof 1 receipt",
    );
    err(
        &ok.replacen("end\n", "ende\n", 1),
        "not a hw-proof 1 receipt",
    );
    err(&ok.replacen("chip ingot4", "ship ingot4", 1), "chip <name>");
    err(
        &ok.replacen("chip ingot4", "chip in\"got", 1),
        "chip <name>",
    );
    err(
        &ok.replacen("budget b", "bidget b", 1),
        "budget and enum-bits",
    );
    err(
        &ok.replacen("enum-bits 8", "enum 8", 1),
        "budget and enum-bits",
    );
    err(&ok.replacen("claim ", "claims ", 1), "must start with");
}

#[test]
fn the_receipts_must_be_consistent_before_they_are_translated() {
    let (_, rows) = parse_receipt(BLOCKS).unwrap();
    let at = |id: &str| rows.iter().position(|r| r.id == id).unwrap();
    let err = |rows: &[ingot4_proofs::evidence::ReceiptRow], needle: &str| {
        let e = rungs(rows).expect_err("refused");
        assert!(e.contains(needle), "{e}");
    };
    let mut dup = rows.clone();
    dup[at(ENUM_FULL)].id = SAT.to_string();
    err(&dup, "used twice");
    let mut orphan = rows.clone();
    orphan[at(CITING)].cites[0] = "gate/ingot4/none".to_string();
    err(&orphan, "which is not a row");
    let mut chain = rows.clone();
    let target = at("gate/ingot4/inv/stack-ptr-w8/base");
    chain[target].cites = vec![SAT.to_string()];
    err(&chain, "must not cite");
    let mut bare = rows.clone();
    bare[at(CITING)].cites.clear();
    err(&bare, "must cite the rows");
    let mut bare = rows.clone();
    bare[at(CITING)].cites.clear();
    bare[at(CITING)].inv = None;
    bare[at(CITING)].reset = Some("gate/ingot4/stack-w8/reset".to_string());
    err(&bare, "must cite the rows");
    // A row that names an inv or a reset but cites nothing rests on rows it cannot see.
    let mut blind = rows.clone();
    blind[at(SAT)].inv = Some("gate/ingot4/inv/stack-ptr-w8".to_string());
    err(&blind, "names an inv or a reset but cites nothing");
    // A cited row that itself cites: with the citing row first, the walk reaches the cited row
    // only through the citing row, so the "which itself cites" guard is the one that fires.
    let mut deep = rows.clone();
    let first = deep.remove(at(CITING));
    let cited = first.cites[0].clone();
    deep.insert(0, first);
    let j = deep.iter().position(|r| r.id == cited).unwrap();
    deep[j].cites = vec![SAT.to_string()];
    err(&deep, "which itself cites");
}

#[test]
fn the_translation_refuses_what_it_cannot_say() {
    let err = |inputs: &[(&str, &str)], needle: &str| {
        let e = manifest_text(inputs).expect_err("refused");
        assert!(e.contains(needle), "{e}");
    };
    err(&[], "no receipts");
    err(&[("a b", BLOCKS)], "not a plain token");
    err(&[(RECEIPTS[0], "junk\n")], "receipts/blocks.txt");
    err(
        &[
            (RECEIPTS[0], BLOCKS),
            (RECEIPTS[1], &CPU.replacen("chip ingot4", "chip other", 1)),
        ],
        "different chips",
    );
    // A row id used twice across the file is caught per receipt.
    let doubled = BLOCKS.replacen("end\n", &format!("{}\nend\n", line(SAT)), 1);
    err(&[(RECEIPTS[0], &doubled)], "used twice");
    // An induction row without a depth cannot be spelled.
    let no_k = BLOCKS.replace(
        &line(INDUCTION),
        &line(INDUCTION).replacen(" k 1 ", " k - ", 1),
    );
    err(&[(RECEIPTS[0], &no_k)], "needs k >= 1");
}

// ---------------------------------------------------------------------------
// The command line
// ---------------------------------------------------------------------------

#[test]
fn the_evidence_verbs_parse() {
    assert_eq!(
        parse(&args(&["gen-evidence"])),
        Some(Cmd::GenEvidence(PathBuf::from(DEFAULT_MANIFEST)))
    );
    assert_eq!(
        parse(&args(&["check-evidence"])),
        Some(Cmd::CheckEvidence(PathBuf::from(DEFAULT_MANIFEST)))
    );
    assert_eq!(
        parse(&args(&["check-evidence", "--manifest", "m.json"])),
        Some(Cmd::CheckEvidence(PathBuf::from("m.json")))
    );
    for bad in [
        vec!["gen-evidence", "--receipt", "x"],
        vec!["gen-evidence", "x"],
        vec!["check-evidence", "--manifest"],
        vec!["check", "--manifest", "x"],
    ] {
        assert_eq!(parse(&args(&bad)), None, "{bad:?}");
    }
}

#[test]
fn the_committed_manifest_is_current_through_the_real_entry_point() {
    // The test runs in the program directory, like the BUILD.
    let (code, out, err) = run(&Cmd::CheckEvidence(PathBuf::from(DEFAULT_MANIFEST)));
    assert_eq!((code, err.is_empty()), (0, true), "{err:?}");
    assert_eq!(
        out,
        vec![format!("{DEFAULT_MANIFEST} is current (48 claim rows)")]
    );
}

#[test]
fn gen_then_check_round_trip_and_a_stale_or_missing_manifest_is_refused() {
    let d = scratch("cli");
    let receipts: Vec<PathBuf> = RECEIPTS.iter().map(PathBuf::from).collect();
    let path = d.join("m.json");
    let (code, out, err) = run_evidence(&Cmd::GenEvidence(path.clone()), &receipts);
    assert_eq!((code, err.is_empty()), (0, true), "{err:?}");
    assert!(
        out[0].starts_with("wrote ") && out[0].ends_with("(48 claim rows)"),
        "{out:?}"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), MANIFEST);
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(path.clone()), &receipts).0,
        0
    );

    // A stale manifest is a finding (exit 1) and names the line.
    fs::write(
        &path,
        MANIFEST.replacen("\"rung\": \"checked\"", "\"rung\": \"exhaustive\"", 1),
    )
    .unwrap();
    let (code, _, err) = run_evidence(&Cmd::CheckEvidence(path.clone()), &receipts);
    assert_eq!(code, 1);
    assert!(
        err[0].contains("is stale") && err[0].contains("gen-evidence"),
        "{err:?}"
    );
    // A manifest with one receipt row's rung edited by hand is stale too; so is an empty one.
    fs::write(&path, "").unwrap();
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(path.clone()), &receipts).0,
        1
    );

    // Exit 2: missing or non-UTF-8 manifest, `..` paths, an unwritable target.
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(d.join("missing")), &receipts).0,
        2
    );
    fs::write(&path, [0xff, 0xfe]).unwrap();
    let (code, _, err) = run_evidence(&Cmd::CheckEvidence(path.clone()), &receipts);
    assert_eq!((code, err[0].contains("not UTF-8")), (2, true));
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

    // A missing, non-UTF-8 or untranslatable receipt.
    assert_eq!(
        run_evidence(&Cmd::CheckEvidence(path.clone()), &[d.join("absent.txt")]).0,
        2
    );
    let bin = d.join("bin.txt");
    fs::write(&bin, [0xff, 0xfe]).unwrap();
    let (code, _, err) = run_evidence(&Cmd::GenEvidence(path.clone()), &[bin]);
    assert_eq!((code, err[0].contains("not UTF-8")), (2, true));
    let junk = d.join("junk.txt");
    fs::write(&junk, "junk\n").unwrap();
    let (code, _, err) = run_evidence(&Cmd::GenEvidence(path.clone()), &[junk]);
    assert_eq!((code, err[0].contains("cannot translate")), (1, true));

    // The wrong family of command is a usage error, not a panic.
    assert_eq!(run_evidence(&Cmd::Check(path), &receipts).0, 2);
}

#[test]
fn main_with_runs_the_evidence_verbs() {
    let os = |a: &[&str]| a.iter().map(|s| Some(s.to_string())).collect::<Vec<_>>();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&os(&["check-evidence"]), &mut out, &mut err), 0);
    assert!(String::from_utf8(out)
        .unwrap()
        .contains("is current (48 claim rows)"));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(
        main_with(&os(&["check-evidence", "x"]), &mut out, &mut err),
        2
    );
    assert!(String::from_utf8(err)
        .unwrap()
        .contains("gen-evidence|check-evidence"));
    // The block and CPU runners refuse an evidence command instead of proving nothing.
    let blocks = ingot4_proofs::Blocks::build().unwrap();
    let (code, _, e) = ingot4_proofs::cli::run_with(
        &Cmd::GenEvidence(PathBuf::from("m.json")),
        &blocks,
        &ingot4_proofs::Specs::default(),
    );
    assert_eq!((code, e[0].contains("run_evidence")), (2, true));
}

// ---------------------------------------------------------------------------
// Review fixes (#20808): the emitter holds the rules the reader holds
// ---------------------------------------------------------------------------

#[test]
fn a_value_copied_into_the_manifest_is_a_plain_token() {
    let sat = line(SAT);
    // The charset is the reader's: letters, digits and `_ . / : + -`, at most 256 bytes.
    for (what, bad) in [
        (
            "an id with a tilde",
            sat.replacen(SAT, "gate/ingot4/a~b", 1),
        ),
        (
            "an id with a comma",
            sat.replacen(SAT, "gate/ingot4/a,b", 1),
        ),
        (
            "an id over 256 bytes",
            sat.replacen(SAT, &format!("gate/ingot4/{}", "a".repeat(250)), 1),
        ),
        (
            "a module with an at sign",
            sat.replacen("module ingot4_alu ", "module ingot4@alu ", 1),
        ),
        (
            "a domain with a hash",
            line(RESTRICTED).replacen("domain restricted:", "domain restricted:#", 1),
        ),
        (
            "a collapsed reason with a star",
            line(SAT).replacen("collapsed no", "collapsed n*", 1),
        ),
        (
            "an inv with a semicolon",
            line(CITING).replacen(" inv ", " inv ;", 1),
        ),
        (
            "a reset with a bracket",
            line(CITING).replacen(" reset ", " reset [", 1),
        ),
    ] {
        match parse_row(&bad) {
            Ok(_) => panic!("{what} was accepted"),
            Err(e) => assert!(!e.is_empty(), "{what}"),
        }
    }
    // A cite is held to the same rule.
    let cite = line(CITING).replacen("cites ", "cites gate/ingot4/a~b,", 1);
    assert!(parse_row(&cite).is_err());
    // The real rows are all plain.
    for l in BLOCKS
        .lines()
        .chain(CPU.lines())
        .filter(|l| l.starts_with("claim "))
    {
        parse_row(l).expect("a real row");
    }
}

#[test]
fn the_kind_is_one_of_the_known_kinds() {
    let bad = line(SAT) + " kind proof-of-work bounded - cites -";
    refuses_row(&bad, "unknown kind");
    let ok = line(SAT) + " kind bmc bounded 6 cites -";
    assert!(parse_row(&ok).is_ok());
    for k in ["block", "reset", "reset-second-form", "bmc"] {
        let b = if k == "bmc" { "6" } else { "-" };
        assert!(
            parse_row(&format!("{} kind {k} bounded {b} cites -", line(SAT))).is_ok(),
            "{k}"
        );
    }
}

#[test]
fn bmc_is_bounded_and_only_bmc_is_bounded() {
    let sat = line(SAT);
    // Reviewer probe p09 on the emitter side: a bmc row with no bound would be labelled checked.
    refuses_row(
        &format!("{sat} kind bmc bounded - cites -"),
        "kind bmc needs bounded",
    );
    // A bound on a row that is not a bmc row would hide a lower rung behind a name.
    refuses_row(
        &format!("{sat} kind reset bounded 6 cites -"),
        "no other kind may carry bounded",
    );
    // Even a bound of 0 is a bound: it is refused on a row that is not a bmc row too.
    refuses_row(
        &format!("{sat} kind reset bounded 0 cites -"),
        "no other kind may carry bounded",
    );
    // The bound is at least one and has one spelling (probe p13).
    for b in ["0", "007", "+6", "6x", "-6", ""] {
        let t = format!("{sat} kind bmc bounded {b} cites -");
        assert!(parse_row(&t).is_err(), "bounded {b:?} was accepted");
    }
    // Numbers elsewhere have one spelling too.
    refuses_row(
        &line(INDUCTION).replacen(" k 1 ", " k 01 ", 1),
        "plain number",
    );
    refuses_row(
        &line(ENUM_FULL).replacen("cases 8192", "cases +8192", 1),
        "plain number",
    );
}

#[test]
fn a_kind_fixes_the_method_that_may_carry_it() {
    // Probe p12: an invariant base as an enumeration, a reset as an induction, and so on.
    let swap = |id: &str, from: &str, to: &str| line(id).replacen(from, to, 1);
    refuses_row(
        &swap(INDUCTION, "method induction", "method enumerated"),
        "cannot use the method enumerated",
    );
    refuses_row(
        &swap(RESET, "method sat-drat", "method enumerated"),
        "cannot use the method enumerated",
    );
    refuses_row(
        &swap(REFINE, "method sat-drat", "method induction"),
        "cannot use the method induction",
    );
    refuses_row(
        &swap(SAT, "method sat-drat", "method induction"),
        "cannot use the method induction",
    );
    refuses_row(
        &swap(CITING, "method sat-drat", "method induction"),
        "cannot use the method induction",
    );
}

#[test]
fn a_citing_row_cites_a_closure_of_its_own_module() {
    let (_, rows) = parse_receipt(BLOCKS).unwrap();
    let at = |id: &str| rows.iter().position(|r| r.id == id).unwrap();
    let err = |rows: &[ingot4_proofs::evidence::ReceiptRow], needle: &str| {
        let e = rungs(rows).expect_err("refused");
        assert!(e.contains(needle), "{e}");
    };
    rungs(&rows).expect("the real receipt is closed");
    // Probe p10: a step row citing an unrelated checked block row.
    let mut unrelated = rows.clone();
    unrelated[at(CITING)].cites = vec![SAT.to_string()];
    err(&unrelated, "another module or chip");
    // Probe p11: the reset cite dropped, and the base or the step dropped.
    let reset = "gate/ingot4/stack-w8/reset".to_string();
    let mut no_reset = rows.clone();
    no_reset[at(CITING)].cites.retain(|c| *c != reset);
    err(&no_reset, "exactly one reset row");
    let mut no_step = rows.clone();
    no_step[at(CITING)].cites.retain(|c| !c.ends_with("/step"));
    err(&no_step, "each invariant base with its step");
    let mut no_base = rows.clone();
    no_base[at(CITING)].cites.retain(|c| !c.ends_with("/base"));
    err(&no_base, "each invariant base with its step");
    // A cited row of a kind a step row does not rest on.
    let mut wrong_kind = rows.clone();
    wrong_kind[at(CITING)]
        .cites
        .push("gate/ingot4/stack-w8/miter".to_string());
    err(&wrong_kind, "does not rest on");
    // A non-citing row that cites, and a step row that cites a row that does not exist.
    let mut extra = rows.clone();
    extra[at(SAT)].cites = vec![ENUM_FULL.to_string()];
    err(&extra, "must not cite");
    let mut missing = rows.clone();
    missing[at(CITING)]
        .cites
        .push("gate/ingot4/zzz".to_string());
    err(&missing, "which is not a row");
    // The cpu receipt's refine row needs its reset-second-form row.
    let (_, cpu) = parse_receipt(CPU).unwrap();
    let refine = cpu.iter().position(|r| r.id == REFINE).unwrap();
    rungs(&cpu).expect("the real cpu receipt is closed");
    let mut no_second = cpu.clone();
    no_second[refine].cites.retain(|c| !c.ends_with("/reset"));
    assert!(rungs(&no_second)
        .unwrap_err()
        .contains("exactly one reset-second-form"));
}

//! VER18 section 8.8 (#20808): the hardware claim manifest of `ingot4-proofs` is read by
//! `hardware`, which holds every row to the VER31 ladder.
//!
//! Each test starts from the **real** committed manifest (`code/programs/rust/ingot4-proofs/
//! evidence/hw-claims.json`), changes one thing in one row, and asserts the specific refusal.
//! One test checks the untouched manifest passes, so a refusal is caused by the change and by
//! nothing else.

use coding_adventures_ca_assurance_report::catalogue::CatalogueSet;
use coding_adventures_ca_assurance_report::hardware::{
    check_hw_claims, check_hw_claims_at, parse_proposal, HwError, Method, Proposal, Rung, OPEN_TCB,
    PROPOSAL_PATH,
};
use std::fs;
use std::path::{Path, PathBuf};

const PKG: &str = "code/programs/rust/ingot4-proofs";
const MANIFEST: &str = "code/programs/rust/ingot4-proofs/evidence/hw-claims.json";
/// The receipt set the chip client's BUILD pins: the files `check` and `check-cpu` regenerate.
const PINNED: [&str; 2] = ["receipts/blocks.txt", "receipts/cpu.txt"];

const ENUM_FULL: &str = "gate/ingot4/alu/exhaustive";
const ENUM_RESTRICTED: &str = "gate/ingot4/model/stack-d3-w3-under-inv/exhaustive";
const SAT: &str = "gate/ingot4/alu/miter";
const INDUCTION: &str = "gate/ingot4/inv/stack-ptr-w8/base";
const CITING: &str = "gate/ingot4/stack-w8-under-inv/miter";
const REFINE: &str = "gate/ingot4/cpu-w8/refine";

fn root() -> PathBuf {
    // code/packages/rust/ca-assurance-report is four levels below the repository root.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../..")
        .canonicalize()
        .expect("the repository root")
}

fn real() -> String {
    fs::read_to_string(root().join(MANIFEST)).expect("the committed manifest")
}

fn set() -> CatalogueSet {
    CatalogueSet::load_from_root(&root()).expect("the signed catalogue")
}

fn proposal() -> Proposal {
    let text = fs::read_to_string(root().join(PROPOSAL_PATH)).expect("the proposal");
    parse_proposal(&text, &set().catalogue).expect("the proposal is valid")
}

fn check(text: &str) -> Result<coding_adventures_ca_assurance_report::hardware::HwReport, HwError> {
    check_hw_claims(text, &set().catalogue, &proposal())
}

/// Replace `from` by `to` inside the block of row `id` (the first `from` after the row's id).
fn tamper(text: &str, id: &str, from: &str, to: &str) -> String {
    let at = text
        .find(&format!("\"id\": \"{id}\""))
        .unwrap_or_else(|| panic!("row {id} is not in the manifest"));
    let rel = text[at..]
        .find(from)
        .unwrap_or_else(|| panic!("{from:?} is not in row {id}"));
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..at + rel]);
    out.push_str(to);
    out.push_str(&text[at + rel + from.len()..]);
    assert_ne!(out, text);
    out
}

/// Replace the whole value of single-line field `key` of row `id` by `value` (JSON text).
fn set_field(text: &str, id: &str, key: &str, value: &str) -> String {
    let at = text.find(&format!("\"id\": \"{id}\"")).expect("row");
    let k = at + text[at..].find(&format!("\"{key}\": ")).expect("field");
    let start = k + key.len() + 4;
    let end = start + text[start..].find('\n').unwrap();
    let comma = if text[..end].ends_with(',') { "," } else { "" };
    let end = end - comma.len();
    format!("{}{value}{}", &text[..start], &text[end..])
}

#[track_caller]
fn refuses(text: &str, needle: &str) {
    match check(text) {
        Ok(_) => panic!("the manifest was accepted; wanted a refusal mentioning {needle:?}"),
        Err(e) => assert!(
            e.0.contains(needle),
            "refused for {:?}, wanted {needle:?}",
            e.0
        ),
    }
}

// ---------------------------------------------------------------------------
// The untouched manifest
// ---------------------------------------------------------------------------

#[test]
fn the_committed_manifest_passes_and_is_read_from_its_own_path() {
    let report = check(&real()).expect("the committed manifest is accepted");
    assert_eq!(report.chip, "ingot4");
    assert_eq!(report.claims.len(), 48);
    // The same answer through the file entry point (what the BUILD runs: an explicit root, an
    // explicit package, the pinned receipts), which also reads the two receipt files and
    // re-derives every row from them.
    let via_file = check_hw_claims_at(&root(), &root().join(PKG), &root().join(MANIFEST), &PINNED);
    assert_eq!(via_file.expect("via file"), report);
}

#[test]
fn no_row_is_above_checked_and_none_is_called_proved() {
    let text = real();
    assert!(
        !text.contains("proved"),
        "the manifest never spells the word"
    );
    let report = check(&text).unwrap();
    for c in &report.claims {
        assert!(c.rung <= Rung::Checked, "{} is above checked", c.id);
        assert!(!c.rung.to_string().contains("proved"));
        // The open tool-trust ids are what holds a certificate row at `checked`.
        if c.method != Method::Enumerated {
            for t in OPEN_TCB {
                assert!(c.assumptions.iter().any(|a| a == t), "{} omits {t}", c.id);
            }
        }
    }
}

#[test]
fn the_rows_land_on_the_rungs_the_methods_reach() {
    let report = check(&real()).unwrap();
    let counts = report.rung_counts();
    assert_eq!(counts[&Rung::Tested], 1);
    assert_eq!(counts[&Rung::Exhaustive], 7);
    assert_eq!(counts[&Rung::Checked], 40);
    let by_id = |id: &str| report.claims.iter().find(|c| c.id == id).unwrap();
    assert_eq!(by_id(ENUM_FULL).rung, Rung::Exhaustive);
    assert_eq!(by_id(ENUM_FULL).method, Method::Enumerated);
    assert_eq!(by_id(ENUM_RESTRICTED).rung, Rung::Tested);
    assert_eq!(by_id(SAT).rung, Rung::Checked);
    assert_eq!(by_id(SAT).method, Method::SatDrat);
    assert_eq!(by_id(INDUCTION).method, Method::Induction(1));
    assert_eq!(by_id(CITING).cites.len(), 3);
    assert_eq!(by_id(REFINE).cites.len(), 3);
}

#[test]
fn every_hardware_row_rests_on_the_open_encoding_and_checker_assumptions_and_the_unsigned_ids_are_reported(
) {
    let report = check(&real()).unwrap();
    // All nine proposed ids are in use, and every one is reported as unsigned and open.
    assert_eq!(report.unsigned_ids().len(), 9);
    let refine = report.claims.iter().find(|c| c.id == REFINE).unwrap();
    assert_eq!(refine.assumptions.len(), 16);
    assert_eq!(refine.unsigned.len(), 9);
    // The rendering says so.
    let text = report.render();
    assert!(text.starts_with("hardware claims of chip ingot4: 48 rows\n"));
    assert!(
        text.contains("gate/ingot4/alu/miter | sat-drat | checked | cites 0 | open 6 (unsigned 2)")
    );
    assert!(text.contains("rungs: tested 1, exhaustive 7, checked 40"));
    assert!(text.contains("unsigned proposal ids in use: 9 ("));
    assert!(text.ends_with("no row is above checked: the tool-trust ids stay open\n"));
}

#[test]
fn the_ladder_orders_and_prints() {
    assert!(Rung::Tested < Rung::Bounded(1));
    assert!(Rung::Bounded(1) < Rung::Bounded(2));
    assert!(Rung::Bounded(u32::MAX) < Rung::Exhaustive);
    assert!(Rung::Exhaustive < Rung::Checked);
    assert_eq!(Rung::Bounded(5).to_string(), "bounded(5)");
    assert_eq!(Method::Induction(2).spelling(), "induction(2)");
    assert_eq!(Method::Enumerated.spelling(), "enumerated");
    assert_eq!(Method::SatDrat.spelling(), "sat-drat");
}

// ---------------------------------------------------------------------------
// A tampered rung or method is refused
// ---------------------------------------------------------------------------

#[test]
fn a_tampered_rung_is_refused() {
    let text = real();
    // A SAT row cannot be called exhaustive, an enumeration cannot be called checked, a
    // restricted enumeration cannot be called exhaustive, and a downgrade is also a mismatch.
    refuses(
        &tamper(
            &text,
            SAT,
            "\"rung\": \"checked\"",
            "\"rung\": \"exhaustive\"",
        ),
        "reaches checked",
    );
    refuses(
        &tamper(
            &text,
            ENUM_FULL,
            "\"rung\": \"exhaustive\"",
            "\"rung\": \"checked\"",
        ),
        "reaches exhaustive",
    );
    refuses(
        &tamper(
            &text,
            ENUM_RESTRICTED,
            "\"rung\": \"tested\"",
            "\"rung\": \"exhaustive\"",
        ),
        "reaches tested",
    );
    refuses(
        &tamper(&text, SAT, "\"rung\": \"checked\"", "\"rung\": \"tested\""),
        "reaches checked",
    );
}

#[test]
fn a_rung_that_says_proved_is_refused_by_name() {
    let text = real();
    refuses(
        &tamper(&text, SAT, "\"rung\": \"checked\"", "\"rung\": \"proved\""),
        "nothing here can be proved",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"rung\": \"checked\"",
            "\"rung\": \"proved, baseline discharged\"",
        ),
        "nothing here can be proved",
    );
    // The label, the method and the kind are held to the same rule.
    refuses(
        &tamper(
            &text,
            SAT,
            "\"label\": \"checked\"",
            "\"label\": \"proved\"",
        ),
        "not checked or bounded(N)",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"method\": \"sat-drat\"",
            "\"method\": \"proved\"",
        ),
        "nothing here can be proved",
    );
    refuses(
        &tamper(&text, SAT, "\"kind\": \"block\"", "\"kind\": \"proved\""),
        "nothing here can be proved",
    );
}

#[test]
fn a_tampered_method_is_refused() {
    let text = real();
    refuses(
        &tamper(
            &text,
            SAT,
            "\"method\": \"sat-drat\"",
            "\"method\": \"enumerated\"",
        ),
        "no proof block",
    );
    refuses(
        &tamper(
            &text,
            ENUM_FULL,
            "\"method\": \"enumerated\"",
            "\"method\": \"sat-drat\"",
        ),
        "no exhaustive block",
    );
    refuses(
        &tamper(
            &text,
            ENUM_FULL,
            "\"method\": \"enumerated\"",
            "\"method\": \"induction(1)\"",
        ),
        "cannot use the method",
    );
    refuses(
        &tamper(
            &text,
            INDUCTION,
            "\"method\": \"induction(1)\"",
            "\"method\": \"enumerated\"",
        ),
        "cannot use the method",
    );
    for bad in [
        "kernel",
        "induction(0)",
        "induction()",
        "induction(x)",
        "induction(1",
        "induction(99999999999)",
        "",
    ] {
        refuses(
            &tamper(
                &text,
                INDUCTION,
                "\"method\": \"induction(1)\"",
                &format!("\"method\": \"{bad}\""),
            ),
            "unknown method",
        );
    }
    // An induction depth other than the one the row states still fits the ladder: the method
    // spelling is carried, not guessed.
    let k2 = check(&tamper(&text, INDUCTION, "induction(1)", "induction(2)")).unwrap();
    assert_eq!(
        k2.claims.iter().find(|c| c.id == INDUCTION).unwrap().method,
        Method::Induction(2)
    );
}

#[test]
fn a_bounded_row_is_a_bmc_row_and_only_a_bmc_row_is_bounded() {
    // alu/miter as a bounded-model-checking row: kind bmc, label bounded(7).
    let bmc = tamper(&real(), SAT, "\"kind\": \"block\"", "\"kind\": \"bmc\"");
    // Kind bmc with the label still `checked` is refused (reviewer probe p09): bmc means bounded.
    refuses(&bmc, "a bmc row must carry a bounded(N) label");
    let labelled = tamper(
        &bmc,
        SAT,
        "\"label\": \"checked\"",
        "\"label\": \"bounded(7)\"",
    );
    refuses(&labelled, "reaches bounded(7)");
    let text = tamper(
        &labelled,
        SAT,
        "\"rung\": \"checked\"",
        "\"rung\": \"bounded(7)\"",
    );
    let report = check(&text).unwrap();
    let row = report.claims.iter().find(|c| c.id == SAT).unwrap();
    assert_eq!(row.rung, Rung::Bounded(7));
    assert!(row.rung < Rung::Exhaustive);
    // A bounded label on any other kind is refused: it would hide a lower rung behind a name.
    let plain = tamper(
        &real(),
        SAT,
        "\"label\": \"checked\"",
        "\"label\": \"bounded(7)\"",
    );
    refuses(
        &plain,
        "a bmc row must carry a bounded(N) label and no other row may",
    );
    // The reset row of probe p09 (kind switched to bmc, label left checked).
    let p09 = tamper(
        &real(),
        "gate/ingot4/pc-w8/reset",
        "\"kind\": \"reset\"",
        "\"kind\": \"bmc\"",
    );
    refuses(&p09, "a bmc row must carry a bounded(N) label");
}

#[test]
fn a_cited_row_cannot_be_bounded_so_a_citing_row_is_ranked_by_its_own_method() {
    let text = real();
    // The invariant base labelled bounded(2): a base is an induction row, never a bmc row.
    let weak = tamper(
        &text,
        "gate/ingot4/inv/stack-ptr-w8/base",
        "\"label\": \"checked\"",
        "\"label\": \"bounded(2)\"",
    );
    refuses(
        &weak,
        "a bmc row must carry a bounded(N) label and no other row may",
    );
    // A restricted-domain enumeration that cites checked rows stays at the rung of its method.
    let report = check(&text).unwrap();
    let row = report
        .claims
        .iter()
        .find(|c| c.id == ENUM_RESTRICTED)
        .unwrap();
    assert_eq!(row.rung, Rung::Tested);
    assert_eq!(
        report.claims.iter().find(|c| c.id == CITING).unwrap().rung,
        Rung::Checked
    );
}

#[test]
fn an_assumption_that_is_in_no_catalogue_is_refused() {
    let text = tamper(
        &real(),
        SAT,
        "\"tcb.hw-proof.control-faithful\"]",
        "\"tcb.hw-proof.control-faithful\", \"zzz.invented\"]",
    );
    refuses(
        &text,
        "neither the signed catalogue nor the unsigned proposal",
    );
    // The proposal ids are accepted only through the proposal: with it empty they are unknown.
    let err = check_hw_claims(&real(), &set().catalogue, &Proposal::default()).unwrap_err();
    assert!(
        err.0
            .contains("neither the signed catalogue nor the unsigned proposal"),
        "{}",
        err.0
    );
}

#[test]
fn a_certificate_row_that_forgets_a_tool_trust_id_is_refused() {
    let text = real();
    for t in OPEN_TCB {
        let from = format!("\"{t}\", ");
        refuses(&tamper(&text, SAT, &from, ""), t);
    }
}

#[test]
fn assumption_lists_are_sorted_and_without_repeats() {
    let text = real();
    refuses(
        &tamper(
            &text,
            SAT,
            "\"gate.model.is-netlist\", \"gate.primitives.correct\"",
            "\"gate.primitives.correct\", \"gate.model.is-netlist\"",
        ),
        "assumptions must be sorted",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"gate.model.is-netlist\", ",
            "\"gate.model.is-netlist\", \"gate.model.is-netlist\", ",
        ),
        "assumptions must be sorted",
    );
    refuses(
        &tamper(&text, SAT, "\"assumptions\": [", "\"assumptions\": [7, "),
        "plain tokens",
    );
    refuses(
        &set_field(&text, SAT, "assumptions", "{}"),
        "assumptions must be an array",
    );
    refuses(
        &set_field(&text, SAT, "evidence", "3"),
        "evidence must be an array",
    );
}

// ---------------------------------------------------------------------------
// Citations
// ---------------------------------------------------------------------------

#[test]
fn citations_must_resolve_and_must_not_chain() {
    let text = real();
    refuses(
        &tamper(
            &text,
            CITING,
            "\"gate/ingot4/stack-w8/reset\"]",
            "\"gate/ingot4/stack-w8/resetzzz\"]",
        ),
        "which is not a row",
    );
    // A row that cites a row that cites is refused (there is no such row in a receipt).
    refuses(
        &tamper(
            &text,
            SAT,
            "\"kind\": \"block\"",
            "\"kind\": \"step-equiv\"",
        ),
        "a step-equiv row must cite",
    );
    refuses(
        &tamper(
            &text,
            CITING,
            "\"gate/ingot4/stack-w8/reset\"]",
            "\"gate/ingot4/model/stack-d3-w3-under-inv/exhaustive\", \"gate/ingot4/stack-w8/reset\"]",
        ),
        "which is about another module or chip",
    );
    // The kinds that cite must cite, and the others must not.
    refuses(
        &tamper(
            &text,
            SAT,
            "\"cites\": []",
            "\"cites\": [\"gate/ingot4/alu/exhaustive\"]",
        ),
        "must not cite",
    );
    refuses(
        &tamper(
            &text,
            CITING,
            "\"kind\": \"step-equiv\"",
            "\"kind\": \"block\"",
        ),
        "must not cite",
    );
    // Unsorted citations.
    refuses(
        &tamper(
            &text,
            CITING,
            "\"cites\": [\"gate/ingot4/inv/stack-ptr-w8/base\", \"gate/ingot4/inv/stack-ptr-w8/step\", \"gate/ingot4/stack-w8/reset\"]",
            "\"cites\": [\"gate/ingot4/inv/stack-ptr-w8/step\", \"gate/ingot4/inv/stack-ptr-w8/base\", \"gate/ingot4/stack-w8/reset\"]",
        ),
        "cites must be sorted",
    );
}

// ---------------------------------------------------------------------------
// Row shape
// ---------------------------------------------------------------------------

#[test]
fn an_enumeration_states_its_domain_twice_and_never_by_case_count() {
    let text = real();
    // `full` in the row but not in the exhaustive block: never inferred.
    refuses(
        &tamper(&text, ENUM_FULL, ", \"domain\": \"full\"}", "}"),
        "disagree",
    );
    // A restricted row that claims `full` in its exhaustive block.
    refuses(
        &tamper(
            &text,
            ENUM_RESTRICTED,
            "\"status\": \"pass\"",
            "\"status\": \"pass\", \"domain\": \"full\"",
        ),
        "disagree",
    );
    refuses(
        &tamper(
            &text,
            ENUM_FULL,
            "\"domain\": \"full\",\n      \"rung\"",
            "\"domain\": \"-\",\n      \"rung\"",
        ),
        "disagree",
    );
    refuses(
        &tamper(
            &text,
            ENUM_FULL,
            "\"status\": \"pass\"",
            "\"status\": \"fail\"",
        ),
        "must be pass",
    );
    refuses(
        &tamper(&text, ENUM_FULL, "\"cases\": 8192", "\"cases\": 0"),
        "positive integer",
    );
    refuses(
        &tamper(&text, ENUM_FULL, "\"cases\": 8192", "\"cases\": \"many\""),
        "positive integer",
    );
    refuses(
        &tamper(
            &text,
            ENUM_FULL,
            "\"status\": \"pass\"",
            "\"status\": \"pass\", \"extra\": 1",
        ),
        "unknown field",
    );
    refuses(
        &tamper(&text, ENUM_FULL, "\"proof\": null", "\"proof\": {}"),
        "no proof block",
    );
}

#[test]
fn a_sat_row_has_a_cnf_certificate_and_no_enumeration() {
    let text = real();
    refuses(
        &tamper(&text, SAT, "\"exhaustive\": null", "\"exhaustive\": {}"),
        "no exhaustive block",
    );
    refuses(
        &tamper(&text, SAT, "\"domain\": \"-\"", "\"domain\": \"full\""),
        "has no domain",
    );
    refuses(
        &tamper(&text, SAT, "cnf:sha256:6e8c", "drat:sha256:6e8c"),
        "cnf:sha256:<64 hex>",
    );
    refuses(
        &tamper(&text, SAT, "cnf:sha256:6e8c", "cnf:sha256:6E8C"),
        "cnf:sha256:<64 hex>",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"certificate_kind\": \"miter\"",
            "\"certificate_kind\": \"vacuous\"",
        ),
        "certificate_kind",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"label\": \"checked\"",
            "\"label\": \"bounded()\"",
        ),
        "not checked or bounded(N)",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"label\": \"checked\"",
            "\"label\": \"bounded(x)\"",
        ),
        "not checked or bounded(N)",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"label\": \"checked\"",
            "\"label\": \"exhaustive\"",
        ),
        "not checked or bounded(N)",
    );
    refuses(
        &tamper(&text, SAT, "\"proof\": {", "\"proof\": {\"extra\": 1, "),
        "unknown field",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"exhaustive\": null,\n      \"proof\": {",
            "\"exhaustive\": null,\n      \"proofx\": {",
        ),
        "unknown field",
    );
    // A collapsed miter is still a miter row, with its own certificate kind.
    let collapsed = tamper(
        &text,
        SAT,
        "\"certificate_kind\": \"miter\"",
        "\"certificate_kind\": \"trivial-miter\"",
    );
    check(&collapsed).unwrap();
}

#[test]
fn a_row_is_a_known_shape() {
    let text = real();
    refuses(
        &tamper(
            &text,
            SAT,
            "\"id\": \"gate/ingot4/alu/miter\"",
            "\"id\": \"gate/ingot4/alu/mit er\"",
        ),
        "not a plain token",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"symbol\": \"ingot4_alu\"",
            "\"symbol\": \"a b\"",
        ),
        "symbol",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"receipt\": \"receipts/blocks.txt\"",
            "\"receipt\": \"\"",
        ),
        "receipt",
    );
    refuses(
        &tamper(&text, SAT, "\"kind\": \"block\"", "\"kind\": \"vibes\""),
        "unknown kind",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"evidence\": [\"gate/ingot4/alu/miter\"]",
            "\"evidence\": [\"gate/ingot4/alu/exhaustive\"]",
        ),
        "evidence must be exactly",
    );
    refuses(
        &tamper(&text, SAT, "\"symbol\": \"ingot4_alu\"", "\"symbol\": 3"),
        "`symbol` must be a string",
    );
    refuses(
        &tamper(
            &text,
            SAT,
            "\"symbol\": \"ingot4_alu\",",
            "\"symbol\": \"ingot4_alu\", \"label\": \"proved\",",
        ),
        "unknown field",
    );
    // Two rows with one id.
    refuses(
        &tamper(
            &set_field(&text, ENUM_FULL, "evidence", "[\"gate/ingot4/alu/miter\"]"),
            "gate/ingot4/alu/exhaustive",
            "\"id\": \"gate/ingot4/alu/exhaustive\"",
            "\"id\": \"gate/ingot4/alu/miter\"",
        ),
        "is used twice",
    );
}

// ---------------------------------------------------------------------------
// The manifest as a whole
// ---------------------------------------------------------------------------

#[test]
fn the_manifest_header_is_checked() {
    let text = real();
    let first = |from: &str, to: &str| text.replacen(from, to, 1);
    refuses(&first("hw-claims-v1", "hw-claims-v2"), "schema");
    refuses(
        &first("\"chip\": \"ingot4\"", "\"chip\": \"in got\""),
        "chip name",
    );
    refuses(
        "{\"schema\": \"hw-claims-v1\", \"chip\": \"c\", \"receipts\": 3, \"claims\": []}",
        "`receipts` must be an array",
    );
    refuses(
        "{\"schema\": \"hw-claims-v1\", \"chip\": \"c\", \"receipts\": [], \"claims\": 3}",
        "`claims` must be an array",
    );
    // The first receipt hash in upper case. It is read from the manifest, not written out,
    // so the test does not go stale when a receipt is regenerated.
    let at = text.find("\"sha256\": \"").expect("a receipt hash") + "\"sha256\": \"".len();
    let hash = &text[at..at + 64];
    assert!(hash.bytes().any(|b| b.is_ascii_lowercase()), "{hash}");
    refuses(&first(hash, &hash.to_ascii_uppercase()), "64-hex sha256");
    refuses(
        &first(
            "{\"file\": \"receipts/blocks.txt\", ",
            "{\"file\": \"receipts/blocks.txt\", \"extra\": 1, ",
        ),
        "unknown field",
    );
    refuses(
        &first("\"schema\"", "\"extra\": 1, \"schema\""),
        "unknown field",
    );
    refuses(
        "{\"schema\": \"hw-claims-v1\", \"chip\": \"c\", \"receipts\": [], \"claims\": []}",
        "no claims",
    );
    refuses("[1, 2]", "must be an object");
    refuses("{", "manifest");
    refuses(
        &text.replacen("{\n", "{\n  \"claims\": 1,\n", 1),
        "manifest",
    );
}

// ---------------------------------------------------------------------------
// The unsigned proposal
// ---------------------------------------------------------------------------

fn proposal_with(entry_edit: impl Fn(&str) -> String) -> Result<Proposal, HwError> {
    let text = fs::read_to_string(root().join(PROPOSAL_PATH)).unwrap();
    parse_proposal(&entry_edit(&text), &set().catalogue)
}

#[test]
fn the_proposal_is_unsigned_and_never_discharges_anything() {
    let p = proposal();
    // Twelve ids through ING05 K1b; A5 (#22228) proposed the thirteenth,
    // `tcb.hw-proof.boundary-check-correct`, the trust id behind receipts/boundary.txt.
    // ING05 B9 (#21584) proposed the fourteenth, `gate.reset.recovery-removal-met`.
    assert_eq!(p.ids.len(), 14);
    assert_eq!(p.ids["gate.reset.recovery-removal-met"].bucket, "a");
    assert!(p.ids["gate.reset.recovery-removal-met"].floor);
    assert!(p.ids.contains_key("gate.isa-model.rust-not-warrant"));
    assert_eq!(p.ids["tcb.hw-proof.boundary-check-correct"].bucket, "c");
    assert!(!p.ids["tcb.hw-proof.boundary-check-correct"].floor);
    assert_eq!(p.ids["gate.reset.single-clock"].bucket, "a");
    assert!(p.ids["gate.reset.single-clock"].floor);
    assert_eq!(p.ids["tcb.hw-proof.control-faithful"].bucket, "c");
    // None of the proposed ids is in the signed catalogue (that is what makes it a proposal).
    for id in p.ids.keys() {
        assert!(set().catalogue.get(id).is_none(), "{id} is already signed");
    }
}

#[test]
fn a_proposal_that_is_not_what_it_says_is_refused() {
    let err = |r: Result<Proposal, HwError>, needle: &str| {
        let e = r.expect_err("a refusal");
        assert!(e.0.contains(needle), "{}", e.0);
    };
    err(
        proposal_with(|t| t.replacen("ver13-proposed-ids-v1", "x", 1)),
        "schema must be",
    );
    err(
        proposal_with(|t| {
            t.replacen(
                "PROPOSED - requires owner signature",
                "signed by the owner",
                1,
            )
        }),
        "decided_by must say PROPOSED",
    );
    err(
        parse_proposal(
            "{\"schema\": \"ver13-proposed-ids-v1\", \"decided_by\": \"PROPOSED\", \"assumptions\": 5}",
            &set().catalogue,
        ),
        "must be an array",
    );
    err(
        proposal_with(|t| t.replacen("\"status\": \"assumed\"", "\"status\": \"discharged\"", 1)),
        "can only be assumed or floor",
    );
    err(
        proposal_with(|t| t.replacen("\"bucket\": \"a\"", "\"bucket\": \"z\"", 1)),
        "has bucket",
    );
    err(
        proposal_with(|t| t.replacen("\"layer\": \"gate\"", "\"layer\": \"moon\"", 1)),
        "has layer",
    );
    err(
        proposal_with(|t| t.replacen("\"floor\": false", "\"floor\": \"no\"", 1)),
        "must be a boolean",
    );
    err(
        proposal_with(|t| t.replacen("\"floor\": false", "\"floor\": false, \"extra\": 1", 1)),
        "unknown field",
    );
    err(
        proposal_with(|t| {
            t.replacen(
                "gate.clocking.bounded-cycles-per-instruction",
                "gate bad id",
                1,
            )
        }),
        "not a VER13 id",
    );
    // An id the catalogue already signed must leave the proposal.
    err(
        proposal_with(|t| t.replacen("gate.rom.latency-zero", "gate.memory.abstraction", 1)),
        "already in the signed catalogue",
    );
    // Two entries with one id.
    err(
        proposal_with(|t| t.replacen("gate.rom.latency-zero", "gate.single-clock-domain", 1)),
        "listed twice",
    );
    err(
        proposal_with(|t| t.replacen("{\n", "{\n  \"extra\": 1,\n", 1)),
        "unknown field",
    );
    err(proposal_with(|_| "{".to_string()), "proposal");
}

// ---------------------------------------------------------------------------
// Review fixes (#20808): kind and method, minimum assumptions, closure, bounded(N)
// ---------------------------------------------------------------------------

const TCB_ONLY: &str = "[\"tcb.bitblast.encoding-correct\", \"tcb.drat.checker-correct\"]";

#[test]
fn a_row_must_list_at_least_the_assumptions_its_kind_and_module_rest_on() {
    // Probe p07: a refine row that keeps only the two tool-trust ids.
    refuses(
        &set_field(&real(), REFINE, "assumptions", TCB_ONLY),
        "must list the assumption",
    );
    // Probe p08: an enumeration with no assumptions at all.
    refuses(
        &set_field(&real(), ENUM_FULL, "assumptions", "[]"),
        "must list the assumption gate.model.is-netlist",
    );
    // Each group is enforced on its own: take one id out of an otherwise complete list.
    let report = check(&real()).unwrap();
    for id in [
        REFINE,
        CITING,
        "gate/ingot4/cpu-w8/reset",
        "gate/ingot4/pc-w8/reset",
        INDUCTION,
    ] {
        let row = report.claims.iter().find(|c| c.id == id).unwrap();
        for dropped in &row.assumptions {
            // tcb.hw-proof / tcb.hnl ids are only a floor through the SAT group.
            let kept: Vec<String> = row
                .assumptions
                .iter()
                .filter(|a| *a != dropped)
                .map(|a| format!("\"{a}\""))
                .collect();
            let text = set_field(
                &real(),
                id,
                "assumptions",
                &format!("[{}]", kept.join(", ")),
            );
            assert!(
                check(&text).is_err(),
                "{id} was accepted without {dropped}: every id of the real row is in its floor"
            );
        }
    }
}

#[test]
fn a_kind_fixes_the_method_that_may_carry_it() {
    let text = real();
    // Probe p12: an invariant base claimed as a full enumeration with one case.
    let p12 = set_field(&text, INDUCTION, "method", "\"enumerated\"");
    let p12 = set_field(&p12, INDUCTION, "domain", "\"full\"");
    let p12 = set_field(&p12, INDUCTION, "proof", "null");
    let p12 = set_field(
        &p12,
        INDUCTION,
        "exhaustive",
        "{\"cases\": 1, \"status\": \"pass\", \"domain\": \"full\"}",
    );
    let p12 = set_field(&p12, INDUCTION, "rung", "\"exhaustive\"");
    refuses(
        &p12,
        "a invariant-base row cannot use the method enumerated",
    );
    // The other direction: a reset row or a refinement row as an enumeration, a block as induction.
    for (id, m) in [
        ("gate/ingot4/pc-w8/reset", "\"enumerated\""),
        ("gate/ingot4/pc-w8/reset", "\"induction(1)\""),
        (REFINE, "\"enumerated\""),
        (REFINE, "\"induction(2)\""),
        (SAT, "\"induction(1)\""),
        (INDUCTION, "\"sat-drat\""),
    ] {
        refuses(&set_field(&text, id, "method", m), "cannot use the method");
    }
}

#[test]
fn a_refinement_or_step_row_cites_a_matching_closure() {
    let text = real();
    // Probe p10: a step-equiv row citing an unrelated checked block row.
    refuses(
        &set_field(
            &text,
            ENUM_RESTRICTED,
            "cites",
            "[\"gate/ingot4/alu/miter\"]",
        ),
        "about another module or chip",
    );
    // Probe p11: a refine row without its reset-second-form cite.
    refuses(
        &set_field(
            &text,
            REFINE,
            "cites",
            "[\"gate/ingot4/cpu-w8/inv/stack-ptr/base\", \"gate/ingot4/cpu-w8/inv/stack-ptr/step\"]",
        ),
        "exactly one reset-second-form",
    );
    // Without the base, without the step, and with a plain reset where the second form is due.
    refuses(
        &set_field(
            &text,
            REFINE,
            "cites",
            "[\"gate/ingot4/cpu-w8/inv/stack-ptr/step\", \"gate/ingot4/cpu-w8/reset\"]",
        ),
        "must cite each invariant base with its step",
    );
    refuses(
        &set_field(
            &text,
            REFINE,
            "cites",
            "[\"gate/ingot4/cpu-w8/inv/stack-ptr/base\", \"gate/ingot4/cpu-w8/reset\"]",
        ),
        "must cite each invariant base with its step",
    );
    refuses(
        &set_field(&text, CITING, "cites", "[\"gate/ingot4/inv/stack-ptr-w8/base\", \"gate/ingot4/inv/stack-ptr-w8/step\", \"gate/ingot4/pc-w8/reset\"]"),
        "about another module or chip",
    );
    // A citing row cannot cite a row of another kind (an enumeration, a plain block).
    refuses(
        &set_field(&text, CITING, "cites", "[\"gate/ingot4/inv/stack-ptr-w8/base\", \"gate/ingot4/inv/stack-ptr-w8/step\", \"gate/ingot4/stack-w8/miter\", \"gate/ingot4/stack-w8/reset\"]"),
        "which a step-equiv row does not rest on",
    );
}

#[test]
fn bounded_n_is_spelled_plainly_and_is_at_least_one() {
    // Probe p13: bounded(007) and bounded(0) on bmc rows.
    let bmc = |label: &str| {
        let t = tamper(&real(), SAT, "\"kind\": \"block\"", "\"kind\": \"bmc\"");
        tamper(
            &t,
            SAT,
            "\"label\": \"checked\"",
            &format!("\"label\": \"{label}\""),
        )
    };
    for label in [
        "bounded(007)",
        "bounded(0)",
        "bounded(+3)",
        "bounded(-1)",
        "bounded()",
        "bounded( 3)",
        "bounded(3",
    ] {
        let text = tamper(
            &bmc(label),
            SAT,
            "\"rung\": \"checked\"",
            "\"rung\": \"bounded(3)\"",
        );
        refuses(&text, "is not checked or bounded(N)");
    }
    // The rung spelling follows the same rule.
    for rung in ["bounded(0)", "bounded(03)"] {
        let text = tamper(
            &bmc("bounded(3)"),
            SAT,
            "\"rung\": \"checked\"",
            &format!("\"rung\": \"{rung}\""),
        );
        assert!(check(&text).is_err(), "{rung} was accepted");
    }
    // Induction depths too: induction(0) and induction(01).
    for m in ["induction(0)", "induction(01)"] {
        refuses(
            &set_field(&real(), INDUCTION, "method", &format!("\"{m}\"")),
            "unknown method",
        );
    }
}

// ---------------------------------------------------------------------------
// Corners of the manifest checks
// ---------------------------------------------------------------------------

#[test]
fn a_restricted_domain_must_be_a_plain_token_and_a_receipt_entry_too() {
    let m = real();
    let m1 = set_field(&m, ENUM_RESTRICTED, "domain", "\"restricted:x y\"");
    let e = check(&m1).expect_err("a domain with a space");
    assert!(
        e.0.contains("disagree") || e.0.contains("domain"),
        "{}",
        e.0
    );
    let m2 = m.replacen(
        "\"file\": \"receipts/cpu.txt\"",
        "\"file\": \"receipts/cp u.txt\"",
        1,
    );
    let e = check(&m2).expect_err("a receipt entry that is not a token");
    assert!(e.0.contains("plain file token"), "{}", e.0);
}

#[test]
fn a_cited_row_of_another_chip_is_refused() {
    // Rename the cited base and step of one row (and nothing else): same module, other chip.
    let m = real();
    let from = "gate/ingot4/model/inv/stack-ptr-w3/";
    assert!(m.contains(from));
    let renamed = m.replace(from, "gate/ingot3/model/inv/stack-ptr-w3/");
    let e = check(&renamed).expect_err("another chip");
    assert!(e.0.contains("another module or chip"), "{}", e.0);
}

#[test]
fn errors_print_and_a_missing_manifest_file_is_refused() {
    assert_eq!(HwError("boom".to_string()).to_string(), "boom");
    let e = check_hw_claims_at(
        &root(),
        &root().join(PKG),
        Path::new("/nonexistent-dir/evidence/hw-claims.json"),
        &PINNED,
    )
    .expect_err("no such file");
    assert!(!e.0.is_empty());
}

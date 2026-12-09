//! VER18 section 8.8 (#20808): the hardware claim manifest of `ingot4-proofs` is read by
//! `hardware`, which holds every row to the VER31 ladder.
//!
//! Each test starts from the **real** committed manifest (`code/programs/rust/ingot4-proofs/
//! evidence/hw-claims.json`), changes one thing in one row, and asserts the specific refusal.
//! One test checks the untouched manifest passes, so a refusal is caused by the change and by
//! nothing else.

use coding_adventures_ca_assurance_report::catalogue::CatalogueSet;
use coding_adventures_ca_assurance_report::hardware::{
    check_hw_claims, check_hw_claims_at, check_hw_claims_file, find_root, parse_proposal, HwError,
    Method, Proposal, Rung, OPEN_TCB, PROPOSAL_PATH,
};
use std::fs;
use std::path::{Path, PathBuf};

const MANIFEST: &str = "code/programs/rust/ingot4-proofs/evidence/hw-claims.json";

const ENUM_FULL: &str = "gate/ingot4/alu/exhaustive";
const ENUM_RESTRICTED: &str = "gate/ingot4/model/stack-d3-w3-under-inv/exhaustive";
const SAT: &str = "gate/ingot4/alu/miter";
const INDUCTION: &str = "gate/ingot4/inv/stack-ptr-w8/base";
const CITING: &str = "gate/ingot4/stack-w8-under-inv/miter";
const REFINE: &str = "gate/ingot4/cpu-w8/refine";

fn root() -> PathBuf {
    find_root(Path::new(env!("CARGO_MANIFEST_DIR"))).expect("the repository root")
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
    // The same answer through the file entry point (what the BUILD runs).
    let via_file = check_hw_claims_file(&root().join(MANIFEST)).expect("via file");
    assert_eq!(via_file, report);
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
        "no exhaustive block",
    );
    refuses(
        &tamper(
            &text,
            INDUCTION,
            "\"method\": \"induction(1)\"",
            "\"method\": \"enumerated\"",
        ),
        "no proof block",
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
fn a_bounded_row_is_bounded_and_ranks_below_exhaustive() {
    let text = tamper(
        &real(),
        SAT,
        "\"label\": \"checked\"",
        "\"label\": \"bounded(7)\"",
    );
    refuses(&text, "reaches bounded(7)");
    let text = tamper(
        &text,
        SAT,
        "\"rung\": \"checked\"",
        "\"rung\": \"bounded(7)\"",
    );
    let report = check(&text).unwrap();
    let row = report.claims.iter().find(|c| c.id == SAT).unwrap();
    assert_eq!(row.rung, Rung::Bounded(7));
    assert!(row.rung < Rung::Exhaustive);
}

#[test]
fn a_citing_row_is_ranked_no_higher_than_its_weakest_cited_row() {
    let text = real();
    // Weaken one cited row (the invariant base) to bounded(2): the step claim that rests on it
    // can no longer be `checked`, and the manifest that still says so is refused.
    let weak = tamper(
        &text,
        "gate/ingot4/inv/stack-ptr-w8/base",
        "\"label\": \"checked\"",
        "\"label\": \"bounded(2)\"",
    );
    let weak = tamper(
        &weak,
        "gate/ingot4/inv/stack-ptr-w8/base",
        "\"rung\": \"checked\"",
        "\"rung\": \"bounded(2)\"",
    );
    refuses(&weak, "reaches bounded(2)");
    // Stating the lower rung on the citing row makes the manifest consistent again.
    let fixed = tamper(
        &weak,
        CITING,
        "\"rung\": \"checked\"",
        "\"rung\": \"bounded(2)\"",
    );
    let report = check(&fixed).unwrap();
    assert_eq!(
        report.claims.iter().find(|c| c.id == CITING).unwrap().rung,
        Rung::Bounded(2)
    );
}

// ---------------------------------------------------------------------------
// Assumptions
// ---------------------------------------------------------------------------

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
            "gate/ingot4/inv/stack-ptr-w8/base",
            "\"kind\": \"invariant-base\"",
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
        "which itself cites",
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
    refuses(
        &first("\"sha256\": \"6ccf", "\"sha256\": \"6CCF"),
        "64-hex sha256",
    );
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
    assert_eq!(p.ids.len(), 9);
    assert!(p.ids.contains_key("gate.isa-model.rust-not-warrant"));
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
// Files
// ---------------------------------------------------------------------------

/// A scratch directory under the system temp dir, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("hw-claims-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A root with the three signed files copied (and the proposal, if asked).
fn scratch_root(name: &str, with_proposal: bool) -> Scratch {
    let s = Scratch::new(name);
    let dst = s.0.join("code/assumptions");
    fs::create_dir_all(&dst).unwrap();
    for f in [
        "catalogue-v1.json",
        "evidence-kinds.json",
        "non-claims.json",
    ] {
        fs::copy(root().join("code/assumptions").join(f), dst.join(f)).unwrap();
    }
    if with_proposal {
        fs::copy(root().join(PROPOSAL_PATH), s.0.join(PROPOSAL_PATH)).unwrap();
    }
    s
}

#[test]
fn the_file_entry_points_refuse_what_they_cannot_read() {
    // No repository above a bare temp directory.
    let bare = Scratch::new("bare");
    let manifest = bare.0.join("m.json");
    fs::write(&manifest, real()).unwrap();
    let e = check_hw_claims_file(&manifest).unwrap_err();
    assert!(e.0.contains("not found above"), "{e}");
    assert!(find_root(&bare.0.join("missing")).is_err());

    // A root without the proposal, then with it.
    let no_proposal = scratch_root("noprop", false);
    let e = check_hw_claims_at(&no_proposal.0, &manifest).unwrap_err();
    assert!(e.0.contains("cannot read"), "{}", e.0);

    let with = scratch_root("prop", true);
    assert_eq!(
        check_hw_claims_at(&with.0, &manifest).unwrap().claims.len(),
        48
    );
    // The manifest next to such a root is found through find_root as well.
    let inside = with.0.join("evidence");
    fs::create_dir_all(&inside).unwrap();
    fs::write(inside.join("m.json"), real()).unwrap();
    assert_eq!(
        check_hw_claims_file(&inside.join("m.json"))
            .unwrap()
            .claims
            .len(),
        48
    );
    // A bare file name has no parent directory component: it is read from the current directory.
    assert!(check_hw_claims_file(Path::new("no-such-manifest.json")).is_err());

    // Not UTF-8, missing, and over the size cap.
    fs::write(with.0.join("bad.json"), [0xff, 0xfe, 0x00]).unwrap();
    let e = check_hw_claims_at(&with.0, &with.0.join("bad.json")).unwrap_err();
    assert!(e.0.contains("not UTF-8"), "{}", e.0);
    assert!(check_hw_claims_at(&with.0, &with.0.join("absent.json")).is_err());
    fs::write(with.0.join("big.json"), vec![b' '; (1 << 20) + 1]).unwrap();
    assert!(check_hw_claims_at(&with.0, &with.0.join("big.json")).is_err());
}

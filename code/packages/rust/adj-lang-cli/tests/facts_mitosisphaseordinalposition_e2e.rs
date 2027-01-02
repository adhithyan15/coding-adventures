//! End-to-end test for the biology FACTS library
//! (`adj-facts-stdlib/biology/mitosis-phase-ordinal-position.adj`) driven
//! through the built CLI: a `rule` composing the NEW `mitosis_phase_order`
//! table (`biology/mitosis-phase-order.adj`) with the already-shipped
//! `ordinal_number` table (`mathematics/ordinal-numbers.adj`, a
//! CROSS-DIRECTORY import via `../mathematics/ordinal-numbers.adj`, the
//! same shape `astronomy/planet-ordinal-position.adj` and
//! `astronomy/moon-phase-ordinal-position.adj` already established) to
//! DERIVE `mitosis_phase_ordinal_position($Phase, $Ordinal)` -- the FOURTH
//! cross-directory `rule` composition in this loop's science curriculum
//! sweep, and the FIRST in the biology domain. 0 answer-time model calls.

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

#[path = "common/steps.rs"]
mod steps;
use steps::{answer_binding, Steps};

use std::path::{Path, PathBuf};
use std::process::Command;

fn facts_stdlib() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../specs/data/adj-facts-stdlib")
        .canonicalize()
        .expect("shipped adj-facts-stdlib must exist")
}

fn run(program: &Path) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(program)
        .output()
        .expect("run adj-lang-cli");
    (out.status.success(), String::from_utf8(out.stdout).unwrap())
}

/// Copy BOTH shipped libraries, preserving their real relative directory
/// structure: `mitosis-phase-ordinal-position.adj` (in `biology/`) imports
/// `mitosis-phase-order.adj` (same dir) and
/// `../mathematics/ordinal-numbers.adj` (cross-directory), so the entry
/// program must sit at a root that contains both subtrees.
fn place_libs(dir: &Path) {
    let src = facts_stdlib();
    for (rel_src, rel_dst) in [
        (
            "biology/mitosis-phase-order.adj",
            "biology/mitosis-phase-order.adj",
        ),
        (
            "biology/mitosis-phase-ordinal-position.adj",
            "biology/mitosis-phase-ordinal-position.adj",
        ),
        (
            "mathematics/ordinal-numbers.adj",
            "mathematics/ordinal-numbers.adj",
        ),
    ] {
        let dst = dir.join(rel_dst);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::copy(src.join(rel_src), &dst)
            .unwrap_or_else(|e| panic!("copy shipped {rel_src}: {e}"));
    }
}

#[test]
fn anaphase_derives_third_with_dual_citations() {
    let dir = scratch("anaphase");
    place_libs(&dir);
    std::fs::write(
        dir.join("case.adj"),
        "import \"biology/mitosis-phase-ordinal-position.adj\"\n\
         ? mitosis_phase_ordinal_position(anaphase, $O)\n",
    )
    .unwrap();

    let (ok, out) = run(&dir.join("case.adj"));
    assert!(ok, "cli should succeed: {out}");
    assert!(out.contains("\"recall\""), "has a recall section: {out}");
    assert_eq!(
        answer_binding(&out, "O"),
        "third",
        "anaphase is the third phase of mitosis: {out}"
    );
    // The derivation composes citations from BOTH sibling libraries: NCI
    // SEER (mitosis_phase_order) AND the ordinal-word convention
    // (ordinal_number).
    assert!(
        out.contains("\"kind\":\"rule\"") && out.contains("\"kind\":\"fact\""),
        "the derivation is a rule composing two fact steps: {out}"
    );
    // The SEER side is pinned as TEXT JOINED TO LOCATOR, not as a bare host.
    // A host-only probe is satisfied by any string whatsoever sitting in the
    // `source` slot -- it was satisfied by the fabricated composite this
    // installment removed ("The four phases of mitosis are Prophase ...
    // Metaphase ... Anaphase ... Telophase.", a string that occurs nowhere on
    // the page). Joining the pair also stops the two halves drifting apart
    // into a text from one citation and a locator from another.
    //
    // The needle CLOSES on `"corroborations":[]`, which buys two more things.
    // It bounds the locator at its RIGHT end -- an open needle was equally
    // happy with `cycle.html.attacker.example/`. And it pins the corroboration
    // list EMPTY: without that, a fabricated `cites` carrying the exact string
    // this installment deleted can be appended to the library and the whole
    // suite stays green. That is installment 4i's strongest finding, which
    // recurs wherever a provenance CONTAINER is left unbounded (#14735). The
    // needle is taken from the serialiser's real output, not from memory of
    // it. It therefore asserts something strong -- this citation and no
    // corroborations -- so a future genuine corroboration will redden it and
    // require a deliberate edit here. For a provenance pin that is the right
    // trade.
    //
    // The other half of the trade, stated plainly: a needle spanning four
    // adjacent keys also pins compact-JSON FIELD ORDER and separators. A key
    // renamed, a field inserted between `source` and `locator`, or output
    // pretty-printed will redden these for reasons that have nothing to do
    // with provenance. That is accepted deliberately: a serialisation change
    // SHOULD make someone re-read the provenance assertions.
    assert!(
        out.contains(
            "\"source\":\"The four phases of mitosis are\",\"locator\":\"https://training.seer.cancer.gov/disease/cancer/biology/cycle.html\",\"annotations\":{\"trust\":\"authoritative\"},\"corroborations\":[]"
        ),
        "the SEER citation is the page's own contiguous lead-in, with its locator: {out}"
    );
    // PER-STEP CITATION PINS (#14745). `mitosis-phase-ordinal-position.adj`
    // carries its OWN inline copy of the ordinal-numbers citation, so a
    // whole-output `contains` needle is satisfied by EITHER copy: truncating
    // ordinal-numbers.adj's own `source` left the suite green. Here each proof
    // step is checked on its own envelope, identified by its goal's predicate
    // (not array position), so a step can only be satisfied by its own
    // library's citation. Three steps, three independent pins.
    let steps = Steps::from_cli_output(&out);
    assert_eq!(steps.len(), 3, "rule + two fact steps: {out}");
    // The rule's own citation (mitosis-phase-ordinal-position.adj).
    // Goals are pinned exactly as emitted: the rule step is instantiated with
    // the query's constant, body steps show their un-instantiated variables.
    let rule = steps.by_predicate("mitosis_phase_ordinal_position");
    rule.assert_goal("mitosis_phase_ordinal_position(anaphase, O)");
    rule.assert_citation(
        "rule",
        "1 one first, 2 two second, 3 three third, 4 four fourth, 5 five fifth",
        "https://www.ef.edu/english-resources/english-grammar/numbers-english/",
        "consensus",
    );
    // mitosis-phase-order.adj's own citation.
    let order = steps.by_predicate("mitosis_phase_order");
    order.assert_goal("mitosis_phase_order(Phase, Number)");
    order.assert_citation(
        "fact",
        "The four phases of mitosis are",
        "https://training.seer.cancer.gov/disease/cancer/biology/cycle.html",
        "authoritative",
    );
    // ordinal-numbers.adj's own citation: only this step can satisfy it.
    let ordinal = steps.by_predicate("ordinal_number");
    ordinal.assert_goal("ordinal_number(Number, Ordinal)");
    ordinal.assert_citation(
        "fact",
        "1 one first, 2 two second, 3 three third, 4 four fourth, 5 five fifth",
        "https://www.ef.edu/english-resources/english-grammar/numbers-english/",
        "consensus",
    );
    // AND A STRUCTURAL BOUND OVER THE WHOLE OUTPUT, which is the only thing here
    // that actually closes the container class (#14735).
    //
    // Why the needles above alone were not enough: `mitosis-phase-ordinal-position.adj`
    // carries its OWN INLINE COPY of the ordinal-numbers citation, so a `contains`
    // needle is satisfied by that copy and says nothing about the composed
    // library (#14745). That gap is now closed by the per-step pins above, which
    // check each step's own envelope and goal.
    //
    // What remains for this assertion is the container class (#14735): a
    // fabricated `cites` appended to any library.
    //
    // This assertion does not name a citation at all. It says that NO citation
    // anywhere in this derivation carries a corroboration, which is true of every
    // library involved and cannot be satisfied by a copy.
    assert!(
        !out.contains("\"corroborations\":[{"),
        "no citation in this derivation carries a corroboration; a non-empty one means a `cites` was introduced in the rule or in either composed library: {out}"
    );
}

#[test]
fn first_reverse_binds_to_prophase() {
    let dir = scratch("reverse");
    place_libs(&dir);
    std::fs::write(
        dir.join("case.adj"),
        "import \"biology/mitosis-phase-ordinal-position.adj\"\n\
         ? mitosis_phase_ordinal_position($P, first)\n",
    )
    .unwrap();

    let (ok, out) = run(&dir.join("case.adj"));
    assert!(ok, "cli should succeed: {out}");
    assert!(
        out.contains("\"P\":\"prophase\""),
        "prophase is the first phase of mitosis: {out}"
    );
}

#[test]
fn interphase_abstains_honestly_as_not_one_of_the_four_ordered_phases() {
    let dir = scratch("abstain");
    place_libs(&dir);
    std::fs::write(
        dir.join("case.adj"),
        "import \"biology/mitosis-phase-ordinal-position.adj\"\n\
         ? mitosis_phase_ordinal_position(interphase, $O)\n",
    )
    .unwrap();

    let (ok, out) = run(&dir.join("case.adj"));
    assert!(ok, "cli should succeed: {out}");
    assert!(
        out.contains("\"abstained\":true"),
        "interphase is the resting phase BETWEEN divisions, not one of the four ordered mitotic phases -- honest abstention, never invented: {out}"
    );
}

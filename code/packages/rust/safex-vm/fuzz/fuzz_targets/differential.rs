//! The VM against the independent oracle, and the ambiguity check against the
//! oracle's brute force, on smith patterns driven by the fuzzer. The oracle is
//! test code, included here by path; the crate does not depend on it.

#![no_main]

#[allow(dead_code)] // this target runs its own operations
mod common;
#[allow(dead_code)]
#[path = "../../tests/support/oracle.rs"]
mod oracle;
#[path = "../../tests/support/smith.rs"]
mod smith;

use common::{limits, Bytes};
use libfuzzer_sys::fuzz_target;
use oracle::{all_matches, conflict, Policy};
use safex_vm::ir::{AmbiguityPolicy, MatchPolicy};
use safex_vm::{CheckedPattern, Operation};
use smith::{feature, Choices, Config, Tree, MUTATIONS};

/// The most parses the oracle is asked to list. It keeps every parse, so a
/// repeated choice of repeats makes it (not the crate) exponential.
const ORACLE_LIMIT: u64 = 2_000;

/// A rough upper estimate of how many ways a tree can parse a short text.
fn parses(tree: &Tree) -> u64 {
    let each = tree.children().into_iter().map(parses);
    match tree {
        Tree::Seq(_) => each.fold(1, u64::saturating_mul),
        Tree::Choice(_) => each.fold(0, u64::saturating_add),
        Tree::Repeat(child, min, max) => {
            let times = max.unwrap_or(10).max(*min).min(10);
            parses(child).saturating_add(1).saturating_pow(times)
        }
        Tree::Capture(_, child) => parses(child),
        _ => 1,
    }
}

impl Choices for Bytes<'_> {
    fn below(&mut self, n: u64) -> u64 {
        self.pick(n)
    }
}

fuzz_target!(|data: &[u8]| {
    let mut c = Bytes(data);
    // Small: the oracle lists every parse.
    let mut config = Config::default();
    if c.pick(2) == 0 {
        config = config.swarm(&mut c);
    }
    // Comparisons and balanced delimiters, half the time.
    if c.pick(2) == 0 {
        config.features |= feature::EQUAL | feature::NESTED;
    }
    let extent = smith::extent(&mut c);
    let text = smith::text(
        &mut c,
        &Config {
            features: config.features | Config::default().features,
            ..Config::default()
        },
        10,
    );
    let mut tree = smith::tree(&mut c, &config);
    for _ in 0..c.pick(3) {
        if tree.count() < 40 {
            let mutation = MUTATIONS[c.pick(4) as usize];
            smith::mutate(&mut c, &mut tree, mutation);
        }
    }
    if tree.count() > 60 {
        return;
    }
    let mut pattern = tree.pattern(extent);
    // Under leftmost-first the oracle's first parse is the rule only where no
    // round of a repetition is empty, so there the run is checked for crashes
    // and budgets; `tests/leftmost_first.rs` compares results with `regex`.
    if c.pick(4) == 0 {
        pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
        if let Ok(checked) = CheckedPattern::compile(&pattern, limits()) {
            let _ = checked.find(&text);
            if checked.allowed_operations().allows(Operation::FindAll) {
                let _ = checked.find_all(&text);
            }
        }
        return;
    }
    // The crate compiles and runs every case; only the oracle is skipped when
    // it would be the thing that hangs.
    let oracle_can = parses(&tree) <= ORACLE_LIMIT;
    let checked = match CheckedPattern::compile(&pattern, limits()) {
        Ok(checked) => checked,
        Err(e) => {
            if let Some(found) = e.ambiguity.as_ref().filter(|_| oracle_can) {
                assert!(
                    conflict(&pattern, &found.witness),
                    "false ambiguity {:?}: {pattern:?}",
                    found.witness
                );
            } else {
                let id = e.id.as_str();
                let expected = id.starts_with("SFX-LIM-")
                    || id.starts_with("SFX-AMBIG-")
                    || ["SFX-PRIM-003", "SFX-PRIM-005", "SFX-PRIM-006"].contains(&id);
                assert!(expected, "{e}: {pattern:?}");
            }
            return;
        }
    };
    let all = checked.allowed_operations().allows(Operation::FindAll);
    let got = if all {
        checked.find_all(&text)
    } else {
        checked.find(&text).map(|m| m.into_iter().collect())
    };
    if !oracle_can {
        return;
    }
    assert!(
        !conflict(&pattern, &text),
        "missed ambiguity on {text:?}: {pattern:?}"
    );
    // A budget may run out; an answer must be right.
    let Ok(got) = got else { return };
    let mut expected = all_matches(&pattern, &text, Policy::LeftmostLongest);
    // `find` answers with the first match only, and `each line` can hold more.
    if !all {
        expected.truncate(1);
    }
    assert_eq!(got.len(), expected.len(), "{text:?}: {pattern:?}");
    for (m, w) in got.iter().zip(&expected) {
        let captures: Vec<_> = m
            .captures
            .iter()
            .map(|c| c.as_ref().map(|r| (r.start, r.end)))
            .collect();
        assert_eq!(
            (m.span.start, m.span.end),
            (w.start, w.end),
            "{text:?}: {pattern:?}"
        );
        assert!(w.captures.contains(&captures), "{text:?}: {pattern:?}");
    }
});

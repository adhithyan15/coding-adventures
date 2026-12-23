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
use safex_vm::{CheckedPattern, Operation};
use smith::{Choices, Config, Tree, MUTATIONS};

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

/// Can it match nothing (somewhere)?
fn nullable(tree: &Tree) -> bool {
    match tree {
        Tree::Literal(_) | Tree::Set(_) => false,
        Tree::Position(_) => true,
        Tree::Seq(c) => c.iter().all(nullable),
        Tree::Choice(c) => c.iter().any(nullable),
        Tree::Repeat(child, min, _) => *min == 0 || nullable(child),
        Tree::Capture(_, child) => nullable(child),
    }
}

/// A **known difference**, found by this target. The oracle never follows an
/// iteration that consumed nothing with another one. The program for `x{0,2}`
/// does, so the checker also sees two branches that overlap only inside such
/// an iteration, and refuses the pattern. That errs on the refusing side; for
/// these shapes the oracle cannot confirm a refusal.
fn has_emptyable_loop(tree: &Tree) -> bool {
    let here = matches!(tree, Tree::Repeat(child, _, max)
        if max.is_none_or(|m| m > 1) && nullable(child));
    here || tree.children().into_iter().any(has_emptyable_loop)
}

fuzz_target!(|data: &[u8]| {
    let mut c = Bytes(data);
    // Small: the oracle lists every parse.
    let mut config = Config::default();
    if c.pick(2) == 0 {
        config = config.swarm(&mut c);
    }
    let extent = smith::extent(&mut c);
    let text = smith::text(&mut c, &Config::default(), 10);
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
    let pattern = tree.pattern(extent);
    // The crate compiles and runs every case; only the oracle is skipped when
    // it would be the thing that hangs.
    let oracle_can = parses(&tree) <= ORACLE_LIMIT;
    let checked = match CheckedPattern::compile(&pattern, limits()) {
        Ok(checked) => checked,
        Err(e) => {
            let confirmable = oracle_can && !has_emptyable_loop(&tree);
            if let Some(found) = e.ambiguity.as_ref().filter(|_| confirmable) {
                assert!(
                    conflict(&pattern, &found.witness),
                    "false ambiguity {:?}: {pattern:?}",
                    found.witness
                );
            } else {
                let id = e.id.as_str();
                let expected = id.starts_with("SFX-LIM-") || id.starts_with("SFX-AMBIG-");
                assert!(expected, "{e}: {pattern:?}");
            }
            return;
        }
    };
    let got = if checked.allowed_operations().allows(Operation::FindAll) {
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
    let expected = all_matches(&pattern, &text, Policy::LeftmostLongest);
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

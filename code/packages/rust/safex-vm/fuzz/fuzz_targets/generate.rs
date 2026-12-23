//! Input generation on smith patterns driven by the fuzzer: examples, near
//! misses, worst cases, and the comparison of a pattern with a mutated copy.
//! Nothing may panic; every budget is a typed error; and where the oracle can
//! run, it must agree with every text reported.

#![no_main]

#[allow(dead_code)] // this target runs no operations of its own
mod common;
#[allow(dead_code)]
#[path = "../../tests/support/oracle.rs"]
mod oracle;
#[path = "../../tests/support/smith.rs"]
mod smith;

use common::{limits, Bytes};
use libfuzzer_sys::fuzz_target;
use oracle::{all_matches, Policy};
use safex_vm::generate::{
    compare, Coverage, GenerateError, GenerationLimits, Generator, Rng, Work,
};
use safex_vm::Pattern;
use smith::{feature, Choices, Config, Tree, MUTATIONS};

/// As in the differential target: the oracle lists every parse.
const ORACLE_LIMIT: u64 = 500;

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

impl Rng for Bytes<'_> {
    fn below(&mut self, n: u64) -> u64 {
        self.pick(n)
    }
}

fn accepts(pattern: &Pattern, text: &str) -> bool {
    !all_matches(pattern, text, Policy::LeftmostLongest).is_empty()
}

fn budget() -> GenerationLimits {
    GenerationLimits {
        max_candidates: 2_000,
        max_results: 32,
        max_text_bytes: 64,
        max_work: 200_000,
        max_vm_steps: 2_000_000,
        max_states: 2_000,
        max_state_bytes: 1 << 20,
        max_length: 8,
        random_examples: 2,
    }
}

fuzz_target!(|data: &[u8]| {
    let mut c = Bytes(data);
    let mut config = Config::default();
    if c.pick(2) == 0 {
        config = config.swarm(&mut c);
    }
    if c.pick(2) == 0 {
        config.features |= feature::EQUAL | feature::NESTED;
    }
    let extent = smith::extent(&mut c);
    let tree = smith::tree(&mut c, &config);
    if tree.count() > 40 {
        return;
    }
    let mut other = tree.clone();
    if c.pick(4) == 0 {
        other = smith::tree(&mut c, &config);
    } else {
        let mutation = MUTATIONS[c.pick(4) as usize];
        smith::mutate(&mut c, &mut other, mutation);
    }
    if other.count() > 40 {
        return;
    }
    let (first, second) = (tree.pattern(extent), other.pattern(extent));
    let Ok(one) = Generator::new(&first, limits(), budget()) else {
        return;
    };
    let can = parses(&tree) <= ORACLE_LIMIT;
    if let Ok(examples) = one.examples(&mut c) {
        for e in &examples.examples {
            assert!(!can || e.text.len() > 24 || accepts(&first, &e.text), "{first:?}");
        }
        if let Ok(misses) = one.near_misses(&examples) {
            for m in &misses.misses {
                assert!(!can || m.text.len() > 24 || !accepts(&first, &m.text), "{first:?}");
            }
        }
    }
    let work = if c.pick(2) == 0 {
        Work::Find
    } else {
        Work::FindAll
    };
    if let Ok(worst) = one.worst_case(c.pick(32) as usize, work) {
        assert!(Some(worst.steps) <= worst.bound, "{first:?}: {worst:?}");
    }
    let Ok(two) = Generator::new(&second, limits(), budget()) else {
        return;
    };
    let found = match compare(one.checked(), two.checked(), &budget()) {
        Ok(found) => found,
        Err(e) => {
            assert!(e != GenerateError::Invariant, "{first:?} {second:?}");
            return;
        }
    };
    if !can || parses(&other) > ORACLE_LIMIT {
        return;
    }
    for (witness, mine) in [(&found.only_first, true), (&found.only_second, false)] {
        if let Some(w) = witness.as_ref().filter(|w| w.len() <= 24) {
            assert_eq!(accepts(&first, w), mine, "{first:?} {second:?}");
            assert_eq!(accepts(&second, w), !mine, "{first:?} {second:?}");
        }
    }
    // A text on which they differ must not be missed within what was decided.
    let text = smith::text(&mut c, &Config::default(), 6);
    let (a, b) = (accepts(&first, &text), accepts(&second, &text));
    let length = text.chars().count();
    let decided = match found.coverage {
        Coverage::Complete => true,
        Coverage::UpToLength(n) => length <= n,
    };
    if a != b && decided {
        let witness = if a {
            &found.only_first
        } else {
            &found.only_second
        };
        let shortest = witness.as_ref().map(|w| w.chars().count());
        assert!(
            shortest.is_some_and(|n| n <= length),
            "{text:?} missed: {found:?} {first:?} {second:?}"
        );
    }
});

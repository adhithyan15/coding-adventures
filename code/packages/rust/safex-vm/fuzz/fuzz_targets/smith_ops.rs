//! SafeX-smith driven by the fuzzer's bytes: valid structured patterns,
//! mutated, on every extent, through every operation.

#![no_main]

mod common;
#[path = "../../tests/support/smith.rs"]
mod smith;

use common::{limits, operations, Bytes};
use libfuzzer_sys::fuzz_target;
use safex_vm::ir::{AmbiguityPolicy, MatchPolicy};
use safex_vm::CheckedPattern;
use smith::{feature, Choices, Config, MUTATIONS};

impl Choices for Bytes<'_> {
    fn below(&mut self, n: u64) -> u64 {
        self.pick(n)
    }
}

fuzz_target!(|data: &[u8]| {
    let mut c = Bytes(data);
    let mut config = Config {
        depth: 2 + c.pick(5) as u32,
        width: 2 + c.pick(3),
        bound: 2 + c.pick(30),
        ..Config::default()
    };
    if c.pick(2) == 0 {
        config = config.swarm(&mut c);
    }
    // Comparisons and balanced delimiters, half the time.
    if c.pick(2) == 0 {
        config.features |= feature::EQUAL | feature::NESTED;
    }
    let extent = smith::extent(&mut c);
    let report = c.pick(4) == 0;
    let text = smith::text(
        &mut c,
        &Config {
            features: config.features | (Config::default().features),
            ..Config::default()
        },
        64,
    );
    let mut tree = smith::tree(&mut c, &config);
    for _ in 0..c.pick(4) {
        if tree.count() < 200 {
            let mutation = MUTATIONS[c.pick(4) as usize];
            smith::mutate(&mut c, &mut tree, mutation);
        }
    }
    if tree.count() > 400 {
        return;
    }
    let mut pattern = tree.pattern(extent);
    // Captures need `reject`.
    if report && !format!("{tree:?}").contains("Capture") {
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    if c.pick(4) == 0 {
        pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    match CheckedPattern::compile(&pattern, limits()) {
        Ok(checked) => operations(&checked, &text),
        Err(e) => {
            let id = e.id.as_str();
            assert!(
                id.starts_with("SFX-AMBIG-")
                    || id.starts_with("SFX-LIM-")
                    // What `the same text as` refuses: a search, an unbounded
                    // or ambiguous capture, leftmost-first.
                    || ["SFX-PRIM-003", "SFX-PRIM-005", "SFX-PRIM-006", "SFX-IR-007"].contains(&id),
                "{e}: {pattern:?}"
            );
        }
    }
});

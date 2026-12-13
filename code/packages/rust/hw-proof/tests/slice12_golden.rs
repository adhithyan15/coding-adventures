//! Slice 3 must not move a byte of what slices 1 and 2 print: the receipts of the slice 1
//! block claims and of the slice 2 citation closure (reset, invariant, step under `Inv`) are
//! compared with the text the engine printed **before** the `refine` claim existed
//! (`tests/golden/slice12.txt`, generated once from the commit that precedes slice 3 with
//! `HW_GOLDEN_WRITE=1`). A change to the text of an old row kind, to its fields, to its
//! labels or to the header is a failure here and in `ingot4-proofs`' `check`.

mod common;
use common::*;
use hw_proof::{Claim, Job, Limits};

fn text() -> String {
    let limits = Limits::default();
    // Slice 1: two block claims over a 4-bit adder.
    let adder = adder(4);
    let aspec = AdderSpec { w: 4, bug: false };
    let env = CinZero;
    let blocks = vec![
        Job {
            claim: Claim::comb("gate/chip1/adder", "adder spec v1", &aspec)
                .with_native(adder_native(aspec.w)),
            net: &adder,
        },
        Job {
            claim: Claim::comb("gate/chip1/adder-cin0", "adder spec v1, cin 0", &aspec)
                .with_env("gate/chip1/env/cin0", &env),
            net: &adder,
        },
    ];
    let mut out = gen("chip1", &limits, &blocks).unwrap().text;
    // Slice 2: reset, invariant and a step claim under it, on the mod-3 counter.
    let net = counter();
    let rst = RstInput;
    let not_three = NotThree;
    let spec = CounterSpec;
    let jobs = vec![
        Job {
            claim: Claim::reset("gate/c/reset", "reset spec", &rst, &[false, false]),
            net: &net,
        },
        Job {
            claim: Claim::invariant("gate/c/inv", "inv spec", &rst)
                .with_predicate(&not_three)
                .into(),
            net: &net,
        },
        Job {
            claim: Claim::step("gate/c/counter", "counter spec", &spec)
                .with_inv("gate/c/inv", "gate/c/reset", &not_three)
                .with_rst(&rst),
            net: &net,
        },
    ];
    out.push_str(&gen("c", &limits, &jobs).unwrap().text);
    out
}

#[test]
fn the_receipts_of_slices_1_and_2_are_byte_identical_to_the_ones_before_slice_3() {
    let now = text();
    if std::env::var("HW_GOLDEN_WRITE").is_ok() {
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/slice12.txt"),
            &now,
        )
        .unwrap();
        return;
    }
    let golden = include_str!("golden/slice12.txt");
    assert_eq!(now, golden, "a slice 1 or slice 2 receipt changed");
    assert!(golden.contains(" kind step-equiv bounded - cites "));
    assert!(golden.contains("method enumerated"));
}

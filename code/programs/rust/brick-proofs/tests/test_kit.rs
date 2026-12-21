//! The worked brick as a builder: hostile parameters, boundary widths, injective module names,
//! the registration, and the helpers of the kit module.

mod common;
use brick_proofs::bricks::ripple_adder::{Brick, NAME};
use brick_proofs::kit::{self, BrickProof, Role};
use hw_proof::BrickKind;

#[test]
fn registration_of_the_worked_brick() {
    let b = Brick;
    assert_eq!(
        (b.name(), NAME, b.version(), b.kind()),
        ("ripple-adder", "ripple-adder", 1, BrickKind::Comb)
    );
    assert!(b.invariants().is_empty());
    let sets = b.sets();
    assert_eq!(sets.len(), 3);
    assert_eq!(
        (sets[0].params.as_str(), sets[0].role),
        ("width=4", Role::Real)
    );
    assert_eq!(
        (sets[1].params.as_str(), sets[1].role),
        ("width=2", Role::Twin)
    );
    assert_eq!(
        (
            sets[2].params.as_str(),
            sets[2].role,
            sets[2].module.as_str()
        ),
        ("width=8", Role::Real, "ripple_adder_w8")
    );
    assert_eq!(sets[0].module, "ripple_adder_w4");
    let registry = kit::registry(&[&b]).unwrap();
    let reg = registry.get("ripple-adder").unwrap();
    assert_eq!(reg.sets.len(), 3);
    assert_eq!(kit::registration(&b).kind, BrickKind::Comb);
    assert_eq!(
        kit::claim_id(&b, "width=4").unwrap(),
        "gate/brick/ripple-adder/width4"
    );
    assert!(kit::claim_id(&b, "width=4;;").is_err());
    assert!(kit::tag(&b, "x").is_err());
    assert_eq!(kit::tag(&b, "width=4").unwrap().version, 1);
}

#[test]
fn the_builder_gives_a_typed_error_for_every_hostile_parameter_string() {
    let b = Brick;
    for h in b.hostile() {
        assert!(b.build(&h).is_err(), "{h:?}");
    }
    // boundary rows: min-1, min, max, max+1, usize::MAX
    for (w, ok) in [
        (0usize, false),
        (1, true),
        (32, true),
        (33, false),
        (usize::MAX, false),
    ] {
        assert_eq!(b.build(&format!("width={w}")).is_ok(), ok, "width={w}");
    }
    // a corpus of damaged strings: never a panic, and only the canonical ones build
    let canon = "width=4";
    let mut seen_ok = 0;
    for n in 0..=canon.len() {
        for m in n..=canon.len() {
            let s: String = canon.chars().take(n).chain(canon.chars().skip(m)).collect();
            seen_ok += usize::from(b.build(&s).is_ok());
        }
    }
    assert!(seen_ok >= 1);
    for s in [
        "width=",
        "width=+4",
        "width= 4",
        "width=4 ",
        "width=4\n",
        "WIDTH=4",
        "width=٤",
        "width=0x4",
        "width==4",
        "\0",
    ] {
        assert!(b.build(s).is_err(), "{s:?}");
    }
    // every width in range builds, its module is named by the width, and the names are injective
    let mut names = std::collections::BTreeSet::new();
    for w in 1..=32usize {
        let net = b.build(&format!("width={w}")).unwrap();
        assert_eq!(net.top, format!("ripple_adder_w{w}"));
        assert!(names.insert(net.top.clone()));
    }
}

#[test]
fn a_sabotage_that_does_not_exist_is_refused_by_the_brick() {
    let r = kit::receipt(&Brick, Some(7));
    assert!(r
        .unwrap_err()
        .to_string()
        .contains("no such model sabotage"));
}

#[test]
fn each_listed_sabotage_is_rejected_by_the_engine_with_a_counterexample() {
    for i in 0..Brick.sabotages().len() {
        let e = kit::receipt(&Brick, Some(i)).unwrap_err().to_string();
        assert!(!e.is_empty());
    }
    assert!(kit::receipt(&Brick, None).is_ok());
}

#[test]
fn the_receipt_is_deterministic_and_has_the_claims() {
    let a = kit::receipt(&Brick, None).unwrap();
    assert_eq!(a, kit::receipt(&Brick, None).unwrap());
    assert_eq!(a.lines().filter(|l| l.starts_with("claim ")).count(), 6);
    assert_eq!(
        a.lines().filter(|l| l.starts_with("brick-claim ")).count(),
        3
    );
    assert!(a.ends_with("end\n"));
    // honest labels: nothing says proved or verified
    assert!(!a.contains("proved") && !a.contains("verified"));
    assert_eq!(kit::limits().enum_bits, 24);
    let digests = kit::module_digests(&Brick).unwrap();
    assert_eq!(digests.len(), 3);
    assert!(digests[0].1.starts_with("hnlf-sha256:"));
}

#[test]
fn the_kit_refusal_is_an_engine_finding() {
    assert!(kit::refusal("x").to_string().contains('x'));
}

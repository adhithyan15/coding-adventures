//! `check_lock`: every failure of ING05 2.5 steps 1 and 2 has a test, plus the comparison with
//! the registration (K1a's own addition) and the hostile claim corpus.
#![allow(clippy::unwrap_used)]

mod common;
use brick_kit::{check_lock, verify_receipts, CheckError, Mismatch, Registration, Registry};
use common::*;
use hw_proof::brick::{self, BrickError};
use hw_proof::BrickKind;

fn both() -> brick_kit::Lock {
    lock_of(vec![adder_cite(), counter_cite()])
}

#[test]
fn a_current_lock_passes_and_says_how_much_it_relies_on() {
    let lock = both();
    let checked = check_lock(&lock, &registry(), &chip_modules(&lock), &[ADDER, COUNTER]).unwrap();
    assert_eq!(checked.len(), 2);
    // Lock order: mod3-counter, then ripple-adder.
    assert_eq!(checked[0].key.name, "mod3-counter");
    assert_eq!(checked[0].kind, BrickKind::Seq);
    assert_eq!((checked[0].relied, checked[0].listed), (5, 5));
    assert_eq!(checked[1].key.name, "ripple-adder");
    assert_eq!(checked[1].kind, BrickKind::Comb);
    assert_eq!((checked[1].relied, checked[1].listed), (2, 2));
    // The order the receipts are offered in does not matter.
    assert!(check_lock(&lock, &registry(), &chip_modules(&lock), &[COUNTER, ADDER]).is_ok());
}

#[test]
fn step_0_the_brick_must_be_registered_at_that_version_and_params() {
    let lock = lock_of(vec![adder_cite()]);
    let modules = chip_modules(&lock);
    let reg_with = |version: u32, params: &str| {
        let mut r = Registry::new();
        r.register(
            Registration::new("ripple-adder", version, BrickKind::Comb).param_set(params, "adder"),
        )
        .unwrap();
        r
    };
    // Not registered at all.
    let empty = Registry::new();
    assert!(matches!(
        check_lock(&lock, &empty, &modules, &[ADDER]).unwrap_err(),
        CheckError::Registration {
            line: 1,
            mismatch: Mismatch::UnknownBrick(_)
        }
    ));
    // Registered at another version: the chip pinned a stale brick.
    assert!(matches!(
        check_lock(&lock, &reg_with(2, "width=4"), &modules, &[ADDER]).unwrap_err(),
        CheckError::Registration {
            mismatch: Mismatch::Version(_, 2, 1),
            ..
        }
    ));
    // Registered, but not at these params.
    assert!(matches!(
        check_lock(&lock, &reg_with(1, "width=8"), &modules, &[ADDER]).unwrap_err(),
        CheckError::Registration {
            mismatch: Mismatch::UnknownParams(_),
            ..
        }
    ));
}

#[test]
fn step_1_a_missing_module_is_refused() {
    let lock = both();
    let none = |_: &str| None;
    let err = check_lock(&lock, &registry(), &none, &[ADDER, COUNTER]).unwrap_err();
    assert!(matches!(err, CheckError::ModuleMissing { line: 1, .. }));
    assert!(err.to_string().contains("no module"));
}

#[test]
fn step_1_a_module_whose_digest_changed_is_refused() {
    let lock = both();
    let other = format!("hnlf-sha256:{}", "7".repeat(64));
    let modules = |m: &str| {
        if m == "adder" {
            Some(other.clone())
        } else {
            chip_modules(&lock)(m)
        }
    };
    let err = check_lock(&lock, &registry(), &modules, &[ADDER, COUNTER]).unwrap_err();
    // `adder` is on line 2 of the sorted lock.
    match &err {
        CheckError::ModuleSha {
            line,
            module,
            found,
        } => {
            assert_eq!(*line, 2);
            assert_eq!(module, "adder");
            assert_eq!(found, &other);
        }
        e => panic!("{e}"),
    }
}

#[test]
fn step_1_is_reported_before_the_receipts_are_read() {
    // The brick receipts are garbage AND the module is stale: the stale module is what is said.
    let lock = lock_of(vec![adder_cite()]);
    let stale = |_: &str| Some(format!("hnlf-sha256:{}", "1".repeat(64)));
    let err = check_lock(&lock, &registry(), &stale, &["not a receipt"]).unwrap_err();
    assert!(matches!(err, CheckError::ModuleSha { .. }));
}

#[test]
fn step_2_a_key_with_no_claim_in_the_offered_receipts_is_refused() {
    let lock = both();
    let err = check_lock(&lock, &registry(), &chip_modules(&lock), &[ADDER]).unwrap_err();
    assert!(matches!(
        err,
        CheckError::Claim {
            line: 1,
            error: BrickError::UnknownClaim(_)
        }
    ));
    let none = check_lock(&lock, &registry(), &chip_modules(&lock), &[]).unwrap_err();
    assert!(matches!(none, CheckError::Claim { .. }));
}

#[test]
fn step_2_a_pinned_claim_sha_that_is_not_the_claims_is_refused() {
    let mut cite = adder_cite();
    cite.claim_sha = "5".repeat(64);
    let lock = lock_of(vec![cite]);
    let err = check_lock(&lock, &registry(), &chip_modules(&lock), &[ADDER]).unwrap_err();
    assert!(matches!(
        err,
        CheckError::Claim {
            error: BrickError::ClaimShaMismatch { .. },
            ..
        }
    ));
}

#[test]
fn step_2_a_lock_module_sha_that_is_not_the_claims_is_refused() {
    // The chip's module really hashes to the pinned digest (step 1 passes) but the claim is
    // about different bytes.
    let mut cite = adder_cite();
    cite.module_sha = format!("hnlf-sha256:{}", "9".repeat(64));
    let lock = lock_of(vec![cite]);
    let err = check_lock(&lock, &registry(), &chip_modules(&lock), &[ADDER]).unwrap_err();
    assert!(matches!(
        err,
        CheckError::Claim {
            error: BrickError::ModuleShaMismatch(_),
            ..
        }
    ));
}

#[test]
fn step_2_reliance_must_be_inside_closed_and_at_least_the_minimum() {
    let claim = claim_of(COUNTER);
    let prefix = "gate/brick/mod3-counter/states3";
    let id = |s: &str| format!("{prefix}/{s}");
    let run = |relies: Vec<String>| {
        let lock = lock_of(vec![cite_of(COUNTER, "mod3", Some(&relies))]);
        check_lock(&lock, &registry(), &chip_modules(&lock), &[COUNTER])
    };
    // Outside the claim.
    let mut outside = claim.requires.clone();
    outside.push(id("zzz/extra"));
    assert!(matches!(
        run(outside).unwrap_err(),
        CheckError::Claim {
            error: BrickError::RelianceNotInClaim(_),
            ..
        }
    ));
    // Not closed: the step row relies on rows it cites but the lock does not rely on them.
    let not_closed = vec![id("step/miter")];
    assert!(matches!(
        run(not_closed).unwrap_err(),
        CheckError::Claim {
            error: BrickError::RelianceNotClosed(_),
            ..
        }
    ));
    // Below the minimum: a reset row alone is closed, but is not a functional claim.
    let below = vec![id("reset")];
    assert!(matches!(
        run(below).unwrap_err(),
        CheckError::Claim {
            error: BrickError::RelianceBelowMinimum(_),
            ..
        }
    ));
    // A combinational citation must rely on the miter, not only on the exhaustive row.
    let lock = lock_of(vec![cite_of(
        ADDER,
        "adder",
        Some(&["gate/brick/ripple-adder/width4/exhaustive".to_string()]),
    )]);
    assert!(matches!(
        check_lock(&lock, &registry(), &chip_modules(&lock), &[ADDER]).unwrap_err(),
        CheckError::Claim {
            error: BrickError::RelianceBelowMinimum(_),
            ..
        }
    ));
}

#[test]
fn step_2_a_claim_that_lacks_a_required_obligation_is_refused() {
    // Drop the miter from the claim's `requires`: the other row is perfect, the claim is not.
    let cut = replace_once(
        ADDER,
        "requires gate/brick/ripple-adder/width4/exhaustive,gate/brick/ripple-adder/width4/miter",
        "requires gate/brick/ripple-adder/width4/exhaustive",
    );
    let lock = lock_of(vec![adder_cite()]);
    let err = check_lock(&lock, &registry(), &chip_modules(&lock), &[&cut]).unwrap_err();
    assert!(matches!(
        err,
        CheckError::Receipt(BrickError::MissingObligation(_))
    ));
}

#[test]
fn step_2_a_row_edited_after_the_claim_was_made_is_refused() {
    // One digit of the miter row's `clauses` count: the claim-sha no longer matches its rows.
    let edited = replace_once(ADDER, "clauses 232", "clauses 233");
    let lock = lock_of(vec![adder_cite()]);
    let err = check_lock(&lock, &registry(), &chip_modules(&lock), &[&edited]).unwrap_err();
    assert!(matches!(
        err,
        CheckError::Receipt(BrickError::ClaimShaMismatch { .. })
    ));
}

#[test]
fn step_2_receipts_that_are_not_brick_receipts_are_refused() {
    let lock = lock_of(vec![adder_cite()]);
    let modules = chip_modules(&lock);
    let reg = registry();
    for (what, text) in [
        ("empty", String::new()),
        ("garbage", "x\n".to_string()),
        ("no end", ADDER.replace("end\n", "")),
        ("chip receipt", ADDER.replace("chip brick", "chip demo")),
    ] {
        let err = check_lock(&lock, &reg, &modules, &[&text]).unwrap_err();
        assert!(matches!(err, CheckError::Receipt(_)), "{what}: {err}");
    }
}

#[test]
fn step_2_one_key_claimed_in_two_receipts_is_refused() {
    let err = verify_receipts(&[ADDER, COUNTER, ADDER]).unwrap_err();
    assert!(matches!(err, CheckError::DuplicateClaim(_)));
    assert!(err.to_string().contains("two brick receipts"));
}

#[test]
fn step_2_more_than_256_receipts_are_refused_before_any_is_read() {
    let many: Vec<&str> = vec![ADDER; 257];
    assert!(matches!(
        verify_receipts(&many).unwrap_err(),
        CheckError::Receipt(BrickError::Receipt(_))
    ));
}

// ---------------------------------------------------------------- the registration --

#[test]
fn a_claim_whose_kind_differs_from_the_registration_is_refused() {
    let lock = both();
    let modules = chip_modules(&lock);
    let mut wrong = Registry::new();
    wrong
        .register(
            Registration::new("ripple-adder", 1, BrickKind::Seq)
                .invariant("inv")
                .param_set("width=4", "adder"),
        )
        .unwrap();
    wrong
        .register(
            Registration::new("mod3-counter", 1, BrickKind::Seq)
                .invariant("inv")
                .param_set("states=3", "mod3"),
        )
        .unwrap();
    // The adder's receipt says comb; its registration says seq.
    let err = check_lock(&lock_of(vec![adder_cite()]), &wrong, &modules, &[ADDER]).unwrap_err();
    assert!(matches!(
        err,
        CheckError::Declared {
            mismatch: Mismatch::Kind(_, BrickKind::Seq, BrickKind::Comb),
            ..
        }
    ));
    assert!(err.to_string().contains("registered as seq"));
    // And the other way round: a sequential claim for a brick registered combinational.
    let mut comb = Registry::new();
    comb.register(
        Registration::new("mod3-counter", 1, BrickKind::Comb).param_set("states=3", "mod3"),
    )
    .unwrap();
    let lock = lock_of(vec![counter_cite()]);
    let err = check_lock(&lock, &comb, &chip_modules(&lock), &[COUNTER]).unwrap_err();
    assert!(matches!(
        err,
        CheckError::Declared {
            mismatch: Mismatch::Kind(_, BrickKind::Comb, BrickKind::Seq),
            ..
        }
    ));
}

#[test]
fn a_claim_with_an_undeclared_or_missing_invariant_is_refused() {
    let lock = lock_of(vec![counter_cite()]);
    let modules = chip_modules(&lock);
    let reg = |invs: &[&str]| {
        let mut r = Registry::new();
        let mut g =
            Registration::new("mod3-counter", 1, BrickKind::Seq).param_set("states=3", "mod3");
        for i in invs {
            g = g.invariant(i);
        }
        r.register(g).unwrap();
        r
    };
    // The claim proves `inv`; the registration declares nothing.
    assert!(matches!(
        check_lock(&lock, &reg(&[]), &modules, &[COUNTER]).unwrap_err(),
        CheckError::Declared {
            mismatch: Mismatch::UndeclaredInvariant(..),
            ..
        }
    ));
    // The registration declares one more than the claim proves.
    let err = check_lock(&lock, &reg(&["inv", "inv2"]), &modules, &[COUNTER]).unwrap_err();
    assert!(matches!(
        err,
        CheckError::Declared {
            mismatch: Mismatch::MissingInvariant(..),
            ..
        }
    ));
    assert!(err.to_string().contains("declares the invariant inv2"));
    // The exact set passes.
    assert!(check_lock(&lock, &reg(&["inv"]), &modules, &[COUNTER]).is_ok());
}

/// The case the receipt alone cannot see: the generator **dropped** the invariant (its rows
/// and its listing), then derived the claim from what was left. Every K1b check passes; only
/// the registration knows an invariant is missing.
#[test]
fn a_dropped_invariant_is_caught_only_by_the_registration() {
    let head: String = COUNTER
        .lines()
        .filter(|l| {
            !l.starts_with("claim gate/brick/mod3-counter/states3/inv/")
                && !l.starts_with("brick-claim ")
                && *l != "end"
        })
        // The step rows of a brick that never had the invariant do not cite it either.
        .map(|l| {
            let l = l.replace(
                "cites gate/brick/mod3-counter/states3/inv/base,gate/brick/mod3-counter/states3/inv/step,",
                "cites ",
            );
            format!("{l}\n")
        })
        .collect::<String>()
        + "end\n";
    let rows = brick::parse_receipt(&head).unwrap().rows;
    assert_eq!(rows.len(), 3);
    let claim = brick::derive_claim(&rows, "mod3-counter", 1, "states=3", BrickKind::Seq).unwrap();
    let text = brick::with_lines(&head, &[claim.render().unwrap()]).unwrap();
    // The receipt is internally consistent: K1b's checks accept it.
    let verified = brick::verify_claims(&brick::parse_receipt(&text).unwrap()).unwrap();
    assert_eq!(verified.len(), 1);
    // The lock pins that claim; the registry declares `inv`.
    let cite = cite_of(&text, "mod3", None);
    let lock = lock_of(vec![cite]);
    let err = check_lock(&lock, &registry(), &chip_modules(&lock), &[&text]).unwrap_err();
    assert!(
        matches!(
            err,
            CheckError::Declared {
                mismatch: Mismatch::MissingInvariant(..),
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn a_whole_receipt_is_compared_with_the_registration() {
    let reg = registry();
    let claims = verify_receipts(&[ADDER]).unwrap();
    // The adder receipt covers width=4 only; the registry registers width=2 as well.
    let err = reg.compare_receipt(&claims).unwrap_err();
    assert!(matches!(err, Mismatch::MissingParamSet(_, ref p) if p.contains("width=2")));
    assert!(err.to_string().contains("no claim for it"));
    // The counter receipt is complete.
    assert!(reg
        .compare_receipt(&verify_receipts(&[COUNTER]).unwrap())
        .is_ok());
    // An empty receipt holds no claim.
    assert_eq!(reg.compare_receipt(&[]).unwrap_err(), Mismatch::Empty);
    // A claim for an unregistered brick.
    let mut other = Registry::new();
    other
        .register(Registration::new("other", 1, BrickKind::Comb).param_set("k=1", "o"))
        .unwrap();
    assert!(matches!(
        other.compare_receipt(&claims).unwrap_err(),
        Mismatch::UnknownBrick(_)
    ));
}

// ---------------------------------------------------------------- hostile corpora --

#[test]
fn every_position_of_the_claim_line_is_hostile_territory() {
    let lock = both();
    let modules = chip_modules(&lock);
    let reg = registry();
    for (text, other) in [(ADDER, COUNTER), (COUNTER, ADDER)] {
        let line = text
            .lines()
            .find(|l| l.starts_with("brick-claim "))
            .unwrap();
        let mut refused = 0;
        for v in variants(line) {
            let damaged = text.replacen(line, &v, 1);
            // Each variant makes the lock fail. Never a panic, never a pass.
            let r = check_lock(&lock, &reg, &modules, &[&damaged, other]);
            assert!(r.is_err(), "a damaged claim passed: {v}");
            refused += 1;
        }
        assert!(refused > 300);
    }
}

#[test]
fn every_prefix_and_every_damaged_byte_of_a_receipt_is_a_verdict() {
    for text in [ADDER, COUNTER] {
        let bytes = text.as_bytes();
        // Every strict prefix is refused (there is no `end` yet or the line is cut).
        let original = verify_receipts(&[text]).unwrap();
        for n in 0..bytes.len() - 1 {
            if let Ok(s) = std::str::from_utf8(&bytes[..n]) {
                assert!(
                    verify_receipts(&[s]).is_err(),
                    "a prefix of {n} bytes was accepted"
                );
            }
        }
        // A single damaged byte anywhere is refused or leaves the verified claims unchanged.
        for i in (0..bytes.len()).step_by(7) {
            for b in *b"0z \n/" {
                let mut copy = bytes.to_vec();
                copy[i] = b;
                if let Ok(s) = std::str::from_utf8(&copy) {
                    // Refused, or the very claims of the original (a byte outside every
                    // hashed row, such as the budget line).
                    if let Ok(claims) = verify_receipts(&[s]) {
                        assert_eq!(claims, original, "byte {i} -> {}", b as char);
                    }
                }
            }
        }
    }
}

#[test]
fn step_0_the_chips_module_must_be_the_registered_module() {
    // The lock cites `adder_other` (and the chip has it with the right digest), but the
    // registration says the module of this parameter set is `adder`.
    let lock = lock_of(vec![cite_of(ADDER, "adder_other", None)]);
    let err = check_lock(&lock, &registry(), &chip_modules(&lock), &[ADDER]).unwrap_err();
    match &err {
        CheckError::Registration {
            line: 1,
            mismatch: Mismatch::Module(_, reg, got),
        } => assert_eq!((reg.as_str(), got.as_str()), ("adder", "adder_other")),
        e => panic!("{e}"),
    }
    assert!(err.to_string().contains("registered as module adder"));
}

#[test]
fn every_row_of_a_claim_must_be_about_the_registered_module() {
    // The receipt's rows say `module adder`; this registry registers the parameter set under
    // another module name.
    let mut other = Registry::new();
    other
        .register(
            Registration::new("ripple-adder", 1, BrickKind::Comb).param_set("width=4", "other"),
        )
        .unwrap();
    let claims = verify_receipts(&[ADDER]).unwrap();
    let err = other.compare_claim(&claims[0]).unwrap_err();
    assert!(
        matches!(err, Mismatch::Module(_, ref reg, ref got) if reg == "other" && got == "adder")
    );
    // And the matching registry accepts it.
    assert!(registry().compare_claim(&claims[0]).is_ok());
}

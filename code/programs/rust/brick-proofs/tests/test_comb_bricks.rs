//! The combinational retro-claims of ING05 slice B1a: `full-adder`, `incrementer`, `decrementer`,
//! `subtractor`, `equal`, `is-zero`, `mux-tree` and `decoder` (and the third `ripple-adder` set).
//! Each brick registers the shape the kit expects, refuses its hostile parameter strings with a
//! typed error, builds the module it names, files the rows it promises, and has every model
//! sabotage rejected by the engine.  (`conform` itself is run on every brick in `test_conform`.)

mod common;
use brick_proofs::bricks;
use brick_proofs::kit::{self, BrickProof, Role};
use common::*;
use hw_proof::BrickKind;

/// `(name, [(params, module, role, has an exhaustive row)])` for every brick of the slice.
#[allow(clippy::type_complexity)]
fn expected() -> Vec<(&'static str, Vec<(&'static str, &'static str, Role, bool)>)> {
    vec![
        (
            "decoder",
            vec![
                ("bits=4", "decoder_s4", Role::Real, true),
                ("bits=2", "decoder_s2", Role::Twin, true),
            ],
        ),
        (
            "decrementer",
            vec![
                ("width=8", "decrementer_w8", Role::Real, true),
                ("width=2", "decrementer_w2", Role::Twin, true),
            ],
        ),
        (
            "equal",
            vec![
                ("width=8", "equal_w8", Role::Real, true),
                ("width=5", "equal_w5", Role::Twin, true),
            ],
        ),
        (
            "full-adder",
            vec![("form=instance", "full_adder", Role::Real, true)],
        ),
        (
            "incrementer",
            vec![
                ("width=8", "incrementer_w8", Role::Real, true),
                ("width=2", "incrementer_w2", Role::Twin, true),
            ],
        ),
        (
            "is-zero",
            vec![
                ("width=8", "is_zero_w8", Role::Real, true),
                ("width=5", "is_zero_w5", Role::Twin, true),
            ],
        ),
        (
            "mux-tree",
            vec![
                ("n=8;w=4", "mux_tree_n8_w4", Role::Real, false),
                ("n=4;w=2", "mux_tree_n4_w2", Role::Twin, true),
            ],
        ),
        (
            "ripple-adder",
            vec![
                ("width=4", "ripple_adder_w4", Role::Real, true),
                ("width=2", "ripple_adder_w2", Role::Twin, true),
                ("width=8", "ripple_adder_w8", Role::Real, true),
            ],
        ),
        (
            "subtractor",
            vec![
                ("width=8", "subtractor_w8", Role::Real, true),
                ("width=2", "subtractor_w2", Role::Twin, true),
            ],
        ),
    ]
}

fn brick(name: &str) -> Box<dyn BrickProof> {
    bricks::all()
        .into_iter()
        .find(|b| b.name() == name)
        .unwrap_or_else(|| panic!("{name} is registered"))
}

#[test]
fn every_brick_of_the_slice_registers_the_expected_sets() {
    for (name, sets) in expected() {
        let b = brick(name);
        assert_eq!((b.version(), b.kind()), (1, BrickKind::Comb), "{name}");
        assert!(b.invariants().is_empty(), "{name}");
        assert!(!b.time_dependent(), "{name}: combinational");
        let got = b.sets();
        assert_eq!(got.len(), sets.len(), "{name}");
        for (g, (params, module, role, exhaustive)) in got.iter().zip(&sets) {
            assert_eq!(
                (g.params.as_str(), g.module.as_str(), g.role),
                (*params, *module, *role),
                "{name}"
            );
            assert_eq!(
                g.obligations.iter().any(|o| o == "exhaustive"),
                *exhaustive,
                "{name} {params}"
            );
            assert!(g.obligations.iter().any(|o| o == "miter"), "{name}");
            // no brick of the slice narrows its claims: no constrained equivalent is expected
            assert_eq!(b.constrained_equivalents(params), None, "{name} {params}");
        }
        assert!(got.iter().any(|s| s.role == Role::Real), "{name}");
        // row 6: a twin, unless the brick declares it has no size parameter (the full adder),
        // in which case it has exactly one set and it is real
        if b.no_size_parameter() {
            assert_eq!((name, got.len()), ("full-adder", 1));
        } else {
            assert!(got.iter().any(|s| s.role == Role::Twin), "{name}");
        }
        // the registry accepts it (grammar, slug and module-name injectivity)
        assert!(kit::registry(&[b.as_ref()]).is_ok(), "{name}");
    }
}

#[test]
fn all_bricks_register_together_without_a_collision() {
    let all = bricks::all();
    let refs: Vec<&dyn BrickProof> = all.iter().map(|b| b.as_ref()).collect();
    assert_eq!(refs.len(), 15);
    assert!(kit::registry(&refs).is_ok());
}

#[test]
fn every_registered_set_builds_the_module_it_names_and_hostile_strings_are_refused() {
    for (name, _) in expected() {
        let b = brick(name);
        for s in b.sets() {
            let net = b.build(&s.params).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(net.top, s.module, "{name}");
            assert!(kit::module_digest(&net)
                .unwrap()
                .starts_with("hnlf-sha256:"));
        }
        assert!(!b.hostile().is_empty(), "{name}: a hostile corpus");
        for h in b.hostile() {
            assert!(b.build(&h).is_err(), "{name}: {h:?} must be refused");
        }
        // an unlisted but well-formed string of another family is refused too
        assert!(b.build("depth=3").is_err(), "{name}");
    }
}

#[test]
fn width_bricks_accept_their_documented_range_only() {
    for name in [
        "incrementer",
        "decrementer",
        "subtractor",
        "equal",
        "is-zero",
    ] {
        let b = brick(name);
        assert!(b.build("width=1").is_ok(), "{name}");
        assert!(b.build("width=32").is_ok(), "{name}");
        assert!(b.build("width=0").is_err(), "{name}");
        assert!(b.build("width=33").is_err(), "{name}");
        assert!(b.build("width=08").is_err(), "{name}: not canonical");
    }
    let d = brick("decoder");
    assert!(d.build("bits=1").is_ok());
    assert!(d.build("bits=6").is_ok());
    assert!(d.build("bits=0").is_err());
    assert!(d.build("bits=7").is_err());
    let m = brick("mux-tree");
    assert!(m.build("n=2;w=1").is_ok());
    assert!(m.build("n=16;w=16").is_ok());
    // only powers of two: the clamp the builder documents is not the tree's behaviour for n = 6
    assert!(m.build("n=6;w=1").is_err());
    assert!(m.build("n=3;w=1").is_err());
    assert!(m.build("n=1;w=1").is_err());
    assert!(m.build("n=32;w=1").is_err());
    let f = brick("full-adder");
    assert!(f.build("form=instance").is_ok());
    assert!(f.build("variant=twin").is_err(), "no copy is registered");
    assert!(f.build("form=Instance").is_err());
}

#[test]
fn each_receipt_is_the_engines_and_files_the_promised_rows() {
    for (name, sets) in expected() {
        let b = brick(name);
        let text = kit::receipt(b.as_ref(), None).unwrap_or_else(|e| panic!("{name}: {e}"));
        let rows = |suffix: &str| {
            text.lines()
                .filter(|l| l.starts_with("claim ") && l.contains(&format!("/{suffix} ")))
                .count()
        };
        assert_eq!(rows("miter"), sets.len(), "{name}");
        assert_eq!(
            rows("exhaustive"),
            sets.iter().filter(|s| s.3).count(),
            "{name}"
        );
        assert_eq!(
            text.lines()
                .filter(|l| l.starts_with("brick-claim "))
                .count(),
            sets.len(),
            "{name}"
        );
        // the labels stay on the ladder: no row says proved
        assert!(
            !text.contains("proved") && !text.contains("verified"),
            "{name}"
        );
        // and it is the committed receipt
        let committed =
            std::fs::read_to_string(program_dir().join(format!("receipts/{name}.txt"))).unwrap();
        assert_eq!(text, committed, "{name}: receipts/{name}.txt is stale");
    }
}

#[test]
fn every_model_sabotage_is_rejected_by_a_counterexample() {
    for (name, _) in expected() {
        let b = brick(name);
        let n = b.sabotages().len();
        assert!(n >= 2, "{name} lists at least two model sabotages");
        for i in 0..n {
            // a counterexample, not a refusal, a budget or a build error
            match kit::receipt(b.as_ref(), Some(i)) {
                Err(hw_proof::Failure::Counterexample(_)) => {}
                other => panic!("{name} sabotage {i}: expected a counterexample, got {other:?}"),
            }
        }
        let e = kit::receipt(b.as_ref(), Some(n)).unwrap_err().to_string();
        assert!(e.contains("no such model sabotage"), "{name}: {e}");
    }
}

/// VER18 6.6: a miter that the encoder folded to a constant is no independent evidence.  Every
/// `/miter` row of every registered brick **that declares no collapse** must say `collapsed no`.
/// (A brick of wiring and registers cannot help collapsing; it declares it, and conform row 6c
/// holds it to other evidence: see `test_conform`.)
#[test]
fn no_miter_row_of_an_undeclaring_brick_collapses() {
    for b in bricks::all().iter().filter(|b| {
        b.sets()
            .iter()
            .all(|s| b.collapsed_miter_reason(&s.params).is_none())
    }) {
        let text = kit::receipt(b.as_ref(), None).unwrap();
        let miters: Vec<&str> = text
            .lines()
            .filter(|l| {
                l.strip_prefix("claim ")
                    .and_then(|r| r.split(' ').next())
                    .is_some_and(|id| id.ends_with("/miter"))
            })
            .collect();
        assert!(!miters.is_empty(), "{}", b.name());
        for l in miters {
            assert!(l.contains(" collapsed no "), "{}: {l}", b.name());
        }
    }
}

#[test]
fn the_contracts_and_the_lock_exist_for_every_brick() {
    let lock = std::fs::read_to_string(program_dir().join("brick-versions.lock")).unwrap();
    for (name, sets) in expected() {
        let c = std::fs::read_to_string(program_dir().join(format!("contracts/{name}.md")))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            c.contains("## Guarantees") && c.contains("## Provenance"),
            "{name}"
        );
        for (params, ..) in &sets {
            assert!(
                lock.contains(&format!("brick-version {name} v1 params {params} ")),
                "{name} {params}"
            );
        }
    }
}

/// The size-less exception of row 6 is a short allowlist: over **every** registered brick (not
/// only this slice's), exactly the full adder declares it.
#[test]
fn only_the_full_adder_declares_no_size_parameter() {
    let mut names: Vec<String> = bricks::all()
        .iter()
        .filter(|b| b.no_size_parameter())
        .map(|b| b.name().to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["full-adder"]);
}

/// The collapsed-miter exception of row 6c is a short allowlist: over every registered brick,
/// exactly `input-sync` declares it, for each of its sets.
#[test]
fn only_input_sync_declares_a_collapsed_miter() {
    let mut declared: Vec<(String, String)> = Vec::new();
    for b in bricks::all() {
        for s in b.sets() {
            if b.collapsed_miter_reason(&s.params).is_some() {
                declared.push((b.name().to_string(), s.params));
            }
        }
    }
    declared.sort();
    let want = ["width=3", "width=4"].map(|p| ("input-sync".to_string(), p.to_string()));
    assert_eq!(declared, want);
}

//! `NetlistBuilder::define_once` (#23056): define a module once, and reuse a module of that
//! name only if it is the same circuit.  Every way it can be unable to tell records an error.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use hnl_builder::{BuildError, Limits, NetlistBuilder};

/// A module `name` computing NOT, or (the impostor) a plain copy with the same ports.
fn gate(b: &mut NetlistBuilder, name: &str, invert: bool) {
    b.define_module(name, |m| {
        let a = m.input_bit("a");
        let y = if invert { m.not(a) } else { m.buf(a) };
        m.output_sig("y", y);
    });
}

fn inverter(b: &mut NetlistBuilder) -> bool {
    b.define_once("inv", |b| gate(b, "inv", true))
}

/// A block that instantiates `inv`: a dependency defined by the same build.
fn pair(b: &mut NetlistBuilder) -> bool {
    b.define_once("pair", |b| {
        inverter(b);
        b.define_module("pair", |m| {
            let a = vec![m.input_bit("a")];
            let first = m.instance("u0", "inv", &[("a", &a)]);
            let mid = m.out_bus(&first, "y");
            let second = m.instance("u1", "inv", &[("a", &mid)]);
            let y = m.out_sig(&second, "y");
            m.output_sig("y", y);
        });
    })
}

fn exists(name: &str) -> BuildError {
    BuildError::ModuleExists(name.to_string())
}

#[test]
fn the_genuine_module_is_reused_here_and_from_a_child_scope() {
    let mut b = NetlistBuilder::new("top");
    assert!(pair(&mut b) && pair(&mut b) && inverter(&mut b));
    b.define_module("wrapper", |m| {
        assert!(pair(m) && inverter(m));
    });
    let nl = b.finish().expect("reuse builds");
    assert_eq!(nl.modules.len(), 4, "inv, pair, wrapper, top");
}

#[test]
fn a_foreign_body_is_refused_for_the_module_and_for_its_dependency() {
    // the module itself
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "inv", false);
    assert!(!inverter(&mut b));
    assert_eq!(b.finish().unwrap_err(), exists("inv"));

    // the dependency, with the block not yet defined ...
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "inv", false);
    assert!(!pair(&mut b));
    assert_eq!(b.error(), Some(&exists("inv")));

    // ... and the block's name already taken by another circuit
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "pair", false);
    assert!(!pair(&mut b));
    assert_eq!(b.error(), Some(&exists("pair")));
}

#[test]
fn a_reference_build_that_fails_is_an_error_never_a_silent_reuse() {
    // The name is taken and the build of the comparison body records an error.
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "inv", true);
    let broken = BuildError::BadParameter("no reference".to_string());
    assert!(!b.define_once("inv", |r| r.fail(broken.clone())));
    assert_eq!(b.error(), Some(&broken));
    assert_eq!(b.finish().unwrap_err(), broken);
}

#[test]
fn the_reference_build_uses_the_callers_limits() {
    let mut b = NetlistBuilder::with_limits(
        "top",
        Limits {
            max_cells: 2,
            ..Limits::DEFAULT
        },
    );
    gate(&mut b, "big", true);
    assert!(b.is_ok());
    let built = b.define_once("big", |r| {
        r.define_module("big", |m| {
            let mut s = m.input_bit("a");
            for _ in 0..3 {
                s = m.not(s);
            }
            m.output_sig("y", s);
        });
    });
    assert!(!built);
    assert_eq!(b.error(), Some(&BuildError::TooManyCells { limit: 2 }));
}

#[test]
fn a_build_that_does_not_define_the_name_is_an_error() {
    let mut b = NetlistBuilder::new("top");
    assert!(!b.define_once("inv", |_| {}));
    assert_eq!(
        b.error(),
        Some(&BuildError::UnknownModule("inv".to_string()))
    );

    // taken: there is nothing to compare with, so the module there is not vouched for
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "inv", true);
    assert!(!b.define_once("inv", |_| {}));
    assert_eq!(b.error(), Some(&exists("inv")));
}

#[test]
fn nothing_runs_after_an_earlier_error_or_for_an_invalid_name() {
    let mut b = NetlistBuilder::new("top");
    b.fail(BuildError::Poisoned);
    assert!(!b.define_once("inv", |_| panic!("must not run")));
    assert_eq!(b.error(), Some(&BuildError::Poisoned));

    let mut b = NetlistBuilder::new("top");
    assert!(!b.define_once("1bad", |_| panic!("must not run")));
    assert_eq!(
        b.error(),
        Some(&BuildError::InvalidName("1bad".to_string()))
    );
}

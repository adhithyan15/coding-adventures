//! `NetlistBuilder::define_once` (#23056): define a module once, and reuse a module of that
//! name only if it is the same circuit.  Every way it can be unable to tell records an error, and
//! what the check costs is bounded.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use hnl_builder::{BuildError, Limits, NetlistBuilder};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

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

// ---------------------------------------------------------------------------------------------
// Reuse is charged.  A reference build stores nothing in the netlist, so without its own meter
// these two patterns run for as long as the caller likes (about 15 s and 2^k leaf builds).
// ---------------------------------------------------------------------------------------------

/// A small storage limit, so that a refusal (which arrives when the reuse meter reaches four
/// times it) takes a few milliseconds even in a debug build.
const SMALL: usize = 1024 * 1024;

fn small() -> NetlistBuilder {
    NetlistBuilder::with_limits(
        "top",
        Limits {
            max_stored_bytes: SMALL,
            ..Limits::DEFAULT
        },
    )
}

/// Far above what a refusal takes, far below what an unmetered run takes.
const QUICK: Duration = Duration::from_secs(20);

fn refused_for_reuse() -> BuildError {
    BuildError::TooMuchReuseWork { limit: 4 * SMALL }
}

fn chain(b: &mut NetlistBuilder) -> bool {
    b.define_once("chain", |b| {
        b.define_module("chain", |m| {
            let mut s = m.input_bit("a");
            for _ in 0..200 {
                s = m.not(s);
            }
            m.output_sig("y", s);
        });
    })
}

#[test]
fn repeated_requests_for_a_taken_name_run_out_of_reuse_work() {
    let start = Instant::now();
    let mut b = small();
    assert!(chain(&mut b));
    let once = b.usage();
    assert!(chain(&mut b));
    assert_eq!(b.usage(), once, "reuse stores nothing in the netlist");
    let accepted = (0..100_000).take_while(|_| chain(&mut b)).count();
    assert!(accepted > 0 && accepted < 1_000, "{accepted}");
    assert_eq!(b.finish().unwrap_err(), refused_for_reuse());
    assert!(start.elapsed() < QUICK, "{:?}", start.elapsed());
}

/// Level `k` asks for level `k - 1` twice: the second request rebuilds it, and so on down.
fn twice(b: &mut NetlistBuilder, k: u32) {
    b.define_once(&format!("level{k}"), |b| {
        if k > 0 {
            twice(b, k - 1);
            twice(b, k - 1);
        }
        b.define_module(&format!("level{k}"), |m| {
            let a = m.input_bit("a");
            m.output_sig("y", a);
        });
    });
}

#[test]
fn nested_double_requests_run_out_of_reuse_work() {
    let start = Instant::now();
    let mut b = small();
    twice(&mut b, 30);
    assert_eq!(b.finish().unwrap_err(), refused_for_reuse());
    assert!(start.elapsed() < QUICK, "{:?}", start.elapsed());

    // a few levels of the same shape are ordinary reuse
    let mut b = small();
    twice(&mut b, 6);
    assert_eq!(b.finish().expect("small tower").modules.len(), 8);
}

/// Each suspended reference holds its modules while the next one runs, so their sum is capped at
/// one storage ledger, long before the work meter (four of them) would stop it.
#[test]
fn references_alive_at_once_hold_at_most_one_storage_ledger() {
    fn big(b: &mut NetlistBuilder, name: &str) {
        b.define_module(name, |m| {
            let mut s = m.input_bit("a");
            for _ in 0..900 {
                s = m.not(s);
            }
            m.output_sig("y", s);
        });
    }
    // between a third and a half of the limit each
    fn inner(b: &mut NetlistBuilder) {
        b.define_once("inner", |b| big(b, "inner"));
    }
    fn outer(b: &mut NetlistBuilder) {
        b.define_once("outer", |b| {
            big(b, "outer");
            inner(b);
            inner(b); // taken: a reference inside the reference
        });
    }
    let limits = Limits {
        max_stored_bytes: 2 * SMALL,
        ..Limits::DEFAULT
    };
    let mut b = NetlistBuilder::with_limits("top", limits);
    outer(&mut b);
    assert!(b.is_ok(), "{:?}", b.error());
    let one = b.usage().stored_bytes / 2;
    assert!(
        2 * one < 2 * SMALL as u64 && 3 * one > 2 * SMALL as u64,
        "{one}"
    );
    // the request for `outer` again: its reference holds `outer` and `inner`, and the nested
    // reference for `inner` would be a third
    outer(&mut b);
    assert_eq!(
        b.error(),
        Some(&BuildError::TooMuchReuseWork { limit: 2 * SMALL })
    );
}

// ---------------------------------------------------------------------------------------------
// Re-entry and nesting
// ---------------------------------------------------------------------------------------------

fn selfref(b: &mut NetlistBuilder) {
    b.define_once("A", selfref);
}

fn recursive(name: &str) -> BuildError {
    BuildError::RecursiveDefinition(name.to_string())
}

#[test]
fn a_definition_in_terms_of_itself_is_an_error_not_a_stack_overflow() {
    // directly
    let mut b = NetlistBuilder::new("top");
    assert!(!b.define_once("A", selfref));
    assert_eq!(b.finish().unwrap_err(), recursive("A"));

    // through a second name and a child module
    let mut b = NetlistBuilder::new("top");
    b.define_once("A", |b| {
        b.define_module("child", |m| {
            m.define_once("B", |m| {
                m.define_once("A", selfref);
            });
        });
    });
    assert_eq!(b.error(), Some(&recursive("A")));

    // during a reference build: the name is taken, and the rebuild asks for it again
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "A", true);
    assert!(!b.define_once("A", selfref));
    assert_eq!(b.error(), Some(&recursive("A")));
}

#[test]
fn nesting_of_define_once_is_bounded_by_the_module_depth_limit() {
    fn endless(b: &mut NetlistBuilder, k: u32) {
        b.define_once(&format!("n{k}"), |b| endless(b, k + 1));
    }
    let mut b = NetlistBuilder::new("top");
    endless(&mut b, 0);
    let limit = Limits::DEFAULT.max_module_depth;
    assert_eq!(b.finish().unwrap_err(), BuildError::ModuleDepth { limit });
}

#[test]
fn a_finished_request_leaves_no_name_in_progress() {
    // after a panic the caller catches, the name can be asked for again
    let mut b = NetlistBuilder::new("top");
    let caught = catch_unwind(AssertUnwindSafe(|| {
        b.define_once("inv", |_| panic!("build"));
    }));
    assert!(caught.is_err());
    assert!(inverter(&mut b) && inverter(&mut b));
}

// ---------------------------------------------------------------------------------------------
// The reference stands where the caller stands
// ---------------------------------------------------------------------------------------------

/// Defines `inv`, plus a helper called `helper`.
fn inverter_and(b: &mut NetlistBuilder, helper: &str) -> bool {
    b.define_once("inv", |b| {
        gate(b, helper, false);
        gate(b, "inv", true);
    })
}

#[test]
fn the_reference_build_keeps_the_callers_name_and_ancestors() {
    // a helper named like the top module
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "inv", true);
    assert!(!inverter_and(&mut b, "top"));
    assert_eq!(
        b.error(),
        Some(&BuildError::DuplicateName("top".to_string()))
    );

    // ... like the module being defined around the request, or one further out
    for helper in ["inner", "outer"] {
        let mut b = NetlistBuilder::new("top");
        gate(&mut b, "inv", true);
        b.define_module("outer", |o| {
            o.define_module("inner", |m| {
                assert!(!inverter_and(m, helper));
            });
        });
        assert_eq!(
            b.error(),
            Some(&BuildError::DuplicateName(helper.to_string()))
        );
    }
}

#[test]
fn the_reference_build_keeps_the_callers_depth() {
    let mut b = NetlistBuilder::with_limits(
        "top",
        Limits {
            max_module_depth: 1,
            ..Limits::DEFAULT
        },
    );
    gate(&mut b, "inv", true);
    b.define_module("wrapper", |m| {
        assert!(!inverter(m));
    });
    assert_eq!(b.error(), Some(&BuildError::ModuleDepth { limit: 1 }));
}

#[test]
fn a_reference_build_that_replaces_its_builder_is_refused() {
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "inv", true);
    assert!(!b.define_once("inv", |r| {
        *r = NetlistBuilder::new("other");
        gate(r, "inv", true);
    }));
    assert!(matches!(b.error(), Some(BuildError::BadParameter(_))));
}

#[test]
fn modules_the_build_does_not_create_are_kept_and_not_compared() {
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "bystander", false);
    assert!(inverter(&mut b) && inverter(&mut b));
    assert!(b.has_module("bystander"));
}

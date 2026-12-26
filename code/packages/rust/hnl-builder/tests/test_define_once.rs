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
fn a_panic_poisons_the_builder_and_leaves_no_name_in_progress() {
    // first build, then reference build: the panic is caught, the builder is poisoned
    for taken in [false, true] {
        let mut b = NetlistBuilder::new("top");
        if taken {
            assert!(inverter(&mut b));
        }
        let caught = catch_unwind(AssertUnwindSafe(|| {
            b.define_once("inv", |_| panic!("build"));
        }));
        assert!(caught.is_err());
        assert_eq!(b.error(), Some(&BuildError::Poisoned), "taken {taken}");
        assert!(!inverter(&mut b));
        assert_eq!(b.finish().unwrap_err(), BuildError::Poisoned);
        // the thread's stack is clean: the name can be asked for again
        let mut b = NetlistBuilder::new("top");
        assert!(inverter(&mut b) && inverter(&mut b));
    }

    // a panic after the build changed the builder directly
    let mut b = NetlistBuilder::new("top");
    let caught = catch_unwind(AssertUnwindSafe(|| {
        b.define_once("p", |c| {
            let x = c.input_bit("leak");
            let _ = c.not(x);
            panic!("build");
        });
    }));
    assert!(caught.is_err());
    assert_eq!(b.finish().unwrap_err(), BuildError::Poisoned);
}

// ---------------------------------------------------------------------------------------------
// A closure can replace its builder, which forgets what the builder knew
// ---------------------------------------------------------------------------------------------

fn replace_and_ask_again(b: &mut NetlistBuilder) {
    *b = NetlistBuilder::new("top");
    b.define_once("A", replace_and_ask_again);
}

#[test]
fn replacing_the_builder_does_not_escape_the_reentry_guard() {
    // on the first build
    let mut b = NetlistBuilder::new("top");
    assert!(!b.define_once("A", replace_and_ask_again));
    assert_eq!(b.finish().unwrap_err(), recursive("A"));

    // on a reference build (the outer request then reports the replacement)
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "A", true);
    assert!(!b.define_once("A", replace_and_ask_again));
    assert!(matches!(b.error(), Some(BuildError::BadParameter(_))));
}

#[test]
fn replacing_the_builder_does_not_escape_the_depth_limit() {
    fn endless(b: &mut NetlistBuilder, k: u32) {
        *b = NetlistBuilder::new("top");
        b.define_once(&format!("n{k}"), |b| endless(b, k + 1));
    }
    let mut b = NetlistBuilder::new("top");
    assert!(!b.define_once("start", |b| endless(b, 0)));
    let limit = Limits::DEFAULT.max_module_depth;
    assert_eq!(b.finish().unwrap_err(), BuildError::ModuleDepth { limit });
}

fn replace_and_define_module(m: &mut NetlistBuilder, seen: &mut Option<BuildError>) {
    *m = NetlistBuilder::new("t");
    m.define_module("X", |inner| replace_and_define_module(inner, seen));
    if seen.is_none() {
        *seen = m.error().cloned();
    }
}

#[test]
fn define_module_recursion_through_a_replaced_builder_is_refused() {
    let mut seen = None;
    let mut b = NetlistBuilder::new("top");
    b.define_module("X", |m| replace_and_define_module(m, &mut seen));
    assert_eq!(seen, Some(recursive("X")));
    assert!(matches!(b.error(), Some(BuildError::BadParameter(_))));

    // fresh names at every level stop at the depth limit
    fn endless(m: &mut NetlistBuilder, k: u32, seen: &mut Option<BuildError>) {
        *m = NetlistBuilder::new("t");
        m.define_module(&format!("n{k}"), |inner| endless(inner, k + 1, seen));
        if seen.is_none() {
            *seen = m.error().cloned();
        }
    }
    let mut seen = None;
    let mut b = NetlistBuilder::new("top");
    b.define_module("start", |m| endless(m, 0, &mut seen));
    let limit = Limits::DEFAULT.max_module_depth;
    assert_eq!(seen, Some(BuildError::ModuleDepth { limit }));

    // the thread's stack is clean again, also after a panic inside a closure
    let caught = catch_unwind(AssertUnwindSafe(|| {
        NetlistBuilder::new("top").define_module("X", |_| panic!("child"));
    }));
    assert!(caught.is_err());
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "X", true);
    assert!(b.is_ok(), "{:?}", b.error());
}

#[test]
fn a_first_build_that_replaces_its_builder_is_refused() {
    let mut b = NetlistBuilder::new("top");
    assert!(!b.define_once("inv", |r| {
        *r = NetlistBuilder::new("other");
        gate(r, "inv", true);
    }));
    assert!(matches!(b.error(), Some(BuildError::BadParameter(_))));
}

// ---------------------------------------------------------------------------------------------
// The reference may instantiate what was defined before
// ---------------------------------------------------------------------------------------------

/// A block that instantiates `inv` and leaves defining it to the caller.
fn user(b: &mut NetlistBuilder) -> bool {
    b.define_once("user", |b| {
        b.define_module("user", |m| {
            let a = vec![m.input_bit("a")];
            let i = m.instance("u0", "inv", &[("a", &a)]);
            let y = m.out_sig(&i, "y");
            m.output_sig("y", y);
        });
    })
}

#[test]
fn a_block_that_instantiates_an_earlier_module_can_be_reused() {
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "inv", true);
    assert!(user(&mut b) && user(&mut b), "{:?}", b.error());
    // from a child scope, and from inside another request's reference build
    b.define_module("wrapper", |m| assert!(user(m)));
    let outer = |b: &mut NetlistBuilder| {
        b.define_once("outer", |b| {
            assert!(user(b) && user(b));
            gate(b, "outer", true);
        })
    };
    assert!(outer(&mut b) && outer(&mut b), "{:?}", b.error());
    let nl = b.finish().expect("reuse builds");
    assert_eq!(nl.modules.len(), 5, "inv, user, wrapper, outer, top");
}

#[test]
fn looking_a_module_up_does_not_weaken_the_comparison() {
    // the block's name is held by another circuit over the same dependency
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "inv", true);
    gate(&mut b, "user", true);
    assert!(!user(&mut b));
    assert_eq!(b.error(), Some(&exists("user")));

    // the dependency the build needs is absent
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "user", true);
    assert!(!user(&mut b));
    assert_eq!(
        b.error(),
        Some(&BuildError::UnknownModule("inv".to_string()))
    );

    // a dependency defined only when the name is free is still built and compared
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "inv", false);
    gate(&mut b, "pair", true);
    assert!(!b.define_once("pair", |b| {
        if !b.has_module("inv") {
            gate(b, "inv", true);
        }
        gate(b, "pair", true);
    }));
    assert_eq!(b.error(), Some(&exists("inv")));

    // the name being checked cannot be instantiated before the build defines it
    let mut b = NetlistBuilder::new("top");
    gate(&mut b, "self_", true);
    assert!(!b.define_once("self_", |b| {
        let a = vec![b.input_bit("a")];
        b.instance("u0", "self_", &[("a", &a)]);
        gate(b, "self_", true);
    }));
    assert_eq!(
        b.error(),
        Some(&BuildError::UnknownModule("self_".to_string()))
    );
}

// ---------------------------------------------------------------------------------------------
// Builders a build creates for itself are charged to the netlist's meter
// ---------------------------------------------------------------------------------------------

#[test]
fn builders_created_inside_a_build_share_the_netlists_reuse_meter() {
    let start = Instant::now();
    let mut b = small();
    let outer = |c: &mut NetlistBuilder| gate(c, "outer", true);
    assert!(b.define_once("outer", outer));
    let mut inner_error = None;
    let mut accepted = 0usize;
    for _ in 0..1_000 {
        let ok = b.define_once("outer", |c| {
            outer(c);
            // A builder of its own, with far more generous limits.
            let mut own = NetlistBuilder::new("own");
            assert!(chain(&mut own) || !own.is_ok());
            accepted += (0..100_000).take_while(|_| chain(&mut own)).count();
            if inner_error.is_none() {
                inner_error = own.error().cloned();
            }
        });
        if !ok {
            break;
        }
    }
    assert_eq!(inner_error, Some(refused_for_reuse()));
    assert_eq!(b.error(), Some(&refused_for_reuse()));
    assert!(accepted < 1_000, "{accepted}");
    assert!(start.elapsed() < QUICK, "{:?}", start.elapsed());

    // afterwards a new builder is on its own again
    let mut fresh = NetlistBuilder::new("top");
    assert!(chain(&mut fresh) && chain(&mut fresh));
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

/// The per-thread stack cannot tell a side builder from a replaced one, so neither may ask for a
/// name whose definition is in progress around it.
#[test]
fn a_side_builder_may_not_ask_for_a_name_being_defined_around_it() {
    let mut b = NetlistBuilder::new("top");
    let mut seen = None;
    assert!(b.define_once("inv", |c| {
        let mut own = NetlistBuilder::new("own");
        inverter(&mut own);
        seen = own.error().cloned();
        gate(c, "inv", true);
    }));
    assert_eq!(seen, Some(recursive("inv")));
}

// ---------------------------------------------------------------------------------------------
// Nested reuse.  Every reference, however deep, compares against every module visible to it, so
// a reuse never accepts what a first build at that point would refuse.
// ---------------------------------------------------------------------------------------------

/// The modules the nested builds define, outermost first.
const LEVELS: [&str; 4] = ["a", "n1", "n2", "n3"];

#[derive(Clone, Copy, Debug)]
struct Nest {
    /// How many `define_once` calls are nested inside the build of `a`.
    depth: usize,
    /// The body of `x` the netlist already has (`true`: inverter).
    top_x: Option<bool>,
    /// `(level, inverter)`: the build at that level defines `x` itself before nesting.
    mid_x: Option<(usize, bool)>,
    /// The body of `x` the innermost build defines.
    inner_x: bool,
    /// Ask from inside a `define_module` closure.
    in_child: bool,
}

/// The build of `LEVELS[level]`.  It defines the next level's module and then asks for it with
/// `define_once`, so the inner build runs in a reference builder.
fn nest(b: &mut NetlistBuilder, n: Nest, level: usize) {
    if let Some((at, invert)) = n.mid_x {
        if at == level {
            gate(b, "x", invert);
        }
    }
    if level == n.depth {
        gate(b, "x", n.inner_x);
    } else {
        let next = LEVELS[level + 1];
        gate(b, next, true);
        b.define_once(next, |b| nest(b, n, level + 1));
    }
    gate(b, LEVELS[level], true);
}

/// The error of asking for `a`, which is free (a first build) or already taken (a reuse).
fn ask_for_a(n: Nest, taken: bool) -> Option<BuildError> {
    let mut b = NetlistBuilder::new("top");
    if let Some(invert) = n.top_x {
        gate(&mut b, "x", invert);
    }
    if taken {
        gate(&mut b, "a", true);
    }
    assert!(b.is_ok());
    if n.in_child {
        b.define_module("wrapper", |m| {
            m.define_once("a", |m| nest(m, n, 0));
        });
    } else {
        b.define_once("a", |b| nest(b, n, 0));
    }
    b.error().cloned()
}

fn agree(n: Nest, expected: Option<BuildError>) {
    for in_child in [false, true] {
        let n = Nest { in_child, ..n };
        assert_eq!(ask_for_a(n, false), expected, "first build {n:?}");
        assert_eq!(ask_for_a(n, true), expected, "reuse {n:?}");
    }
}

#[test]
fn a_nested_reference_is_compared_with_the_netlists_modules() {
    // The case that used to be accepted on reuse: `a` defines `b` and then asks for it again
    // with a build that also makes a different `x` than the netlist's.  The second build also
    // makes `b`; the third makes only `x`.
    for (taken, makes_b) in [(false, true), (true, true), (false, false), (true, false)] {
        let mut b = NetlistBuilder::new("top");
        gate(&mut b, "x", false);
        if taken {
            gate(&mut b, "a", true);
        }
        b.define_once("a", |a| {
            gate(a, "b", true);
            a.define_once("b", |inner| {
                gate(inner, "x", true);
                if makes_b {
                    gate(inner, "b", true);
                }
            });
            gate(a, "a", true);
        });
        assert_eq!(
            b.error(),
            Some(&exists("x")),
            "taken: {taken}, b: {makes_b}"
        );
    }
    for depth in 1..=3 {
        let n = Nest {
            depth,
            top_x: Some(false),
            mid_x: None,
            inner_x: true,
            in_child: false,
        };
        agree(n, Some(exists("x")));
        // the same body is accepted
        agree(
            Nest {
                inner_x: false,
                ..n
            },
            None,
        );
    }
}

#[test]
fn a_nested_reference_is_compared_with_every_enclosing_build() {
    for depth in 1..=3 {
        for level in 0..depth {
            let n = Nest {
                depth,
                top_x: None,
                mid_x: Some((level, false)),
                inner_x: true,
                in_child: false,
            };
            agree(n, Some(exists("x")));
            agree(
                Nest {
                    inner_x: false,
                    ..n
                },
                None,
            );
        }
        // The innermost build agrees with an enclosing reference that itself differs from the
        // netlist: that reference's own comparison refuses it.
        for level in 1..depth {
            let n = Nest {
                depth,
                top_x: Some(false),
                mid_x: Some((level, true)),
                inner_x: true,
                in_child: false,
            };
            agree(n, Some(exists("x")));
        }
    }
}

#[test]
fn a_panicking_reuse_build_leaves_the_builder_its_modules() {
    fn boom(b: &mut NetlistBuilder, depth: usize) {
        if depth == 0 {
            panic!("boom");
        }
        let name = LEVELS[depth];
        gate(b, name, true);
        b.define_once(name, |b| boom(b, depth - 1));
    }
    for depth in 0..3 {
        let mut b = NetlistBuilder::new("top");
        gate(&mut b, "inv", true);
        gate(&mut b, "other", false);
        let used = b.usage();
        let caught = catch_unwind(AssertUnwindSafe(|| {
            b.define_once("inv", |r| boom(r, depth));
        }));
        assert!(caught.is_err());
        assert!(b.has_module("inv") && b.has_module("other"));
        assert!(b.module("inv").is_some());
        assert_eq!(b.usage(), used);
        assert_eq!(b.error(), Some(&BuildError::Poisoned));
        assert_eq!(b.finish().unwrap_err(), BuildError::Poisoned);
    }
}

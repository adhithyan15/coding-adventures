//! Direct tests for the PIF reader's optional observation seam.
//!
//! These pin where the real calls are observed and what happens on reader or kernel
//! refusal. They are not a grammar-parser differential and establish no PIF-007 evidence.
#![cfg(feature = "pif-test-observer")]

mod pif_common;

use lean_kernel::env::{DeclKind, ReducibilityHints};
use lean_kernel::expr::{Expr, ExprKind, ExprStore};
use lean_kernel::level::{Level, LevelKind};
use lean_kernel::name::{Name, NamePart};
use lean_kernel::pif::{read, FileClass, GateInputs, Kind, PifError};
use lean_kernel::pif_observer::{read_observed, KernelAttempt};
use lean_kernel::{Environment, KernelError};
use pif_common::{lib, B};

const MAX_EVENTS: usize = 4;
const MAX_PAYLOAD: usize = 256;

/// Only fixed-size snapshots enter the observer log. Names are Arc clones and expressions
/// are handles used later with the successful report's own store, never compared as IDs.
enum Snapshot {
    Declaration {
        name: Name,
        params: usize,
        kind: Kind,
        ty: Expr,
        value: Option<Expr>,
        hint: Option<ReducibilityHints>,
    },
    Inductive {
        level_params: usize,
        num_params: usize,
        types: usize,
        type_name: Option<Name>,
        type_ty: Option<Expr>,
        constructors: usize,
        constructor_name: Option<Name>,
        constructor_ty: Option<Expr>,
    },
}

/// A preallocated bounded event sink. Overflow latches an inconclusive result and does not
/// return from the reader or affect its kernel calls.
struct Trace {
    events: [Option<Snapshot>; MAX_EVENTS],
    count: usize,
    used: usize,
    event_cap: usize,
    payload_cap: usize,
    overflow: bool,
}

impl Trace {
    fn new(event_cap: usize, payload_cap: usize) -> Trace {
        assert!(event_cap <= MAX_EVENTS && payload_cap <= MAX_PAYLOAD);
        Trace {
            events: std::array::from_fn(|_| None),
            count: 0,
            used: 0,
            event_cap,
            payload_cap,
            overflow: false,
        }
    }

    fn record(&mut self, store: &ExprStore, call: KernelAttempt<'_>) {
        if self.count >= self.event_cap {
            self.overflow = true;
            return;
        }
        let units = match &call {
            KernelAttempt::Declaration(d) => store.len().saturating_add(d.level_params.len()),
            KernelAttempt::Inductive(b) => b.types.iter().fold(
                store
                    .len()
                    .saturating_add(b.level_params.len())
                    .saturating_add(b.types.len()),
                |n, t| n.saturating_add(t.ctors.len()),
            ),
        };
        if units > self.payload_cap.saturating_sub(self.used) {
            self.overflow = true;
            return;
        }
        self.used += units;
        let snapshot = match call {
            KernelAttempt::Declaration(d) => {
                let (kind, hint) = match &d.kind {
                    DeclKind::Axiom => (Kind::Axiom, None),
                    DeclKind::Definition { hints, .. } => (Kind::Definition, Some(*hints)),
                    DeclKind::Theorem { .. } => (Kind::Theorem, None),
                    DeclKind::Opaque { .. } => (Kind::Opaque, None),
                    _ => unreachable!("inductives use the block event"),
                };
                Snapshot::Declaration {
                    name: d.name.clone(),
                    params: d.level_params.len(),
                    kind,
                    ty: d.ty,
                    value: d.value(),
                    hint,
                }
            }
            KernelAttempt::Inductive(b) => {
                let first = b.types.first();
                let ctor = first.and_then(|t| t.ctors.first());
                Snapshot::Inductive {
                    level_params: b.level_params.len(),
                    num_params: b.num_params,
                    types: b.types.len(),
                    type_name: first.map(|t| t.name.clone()),
                    type_ty: first.map(|t| t.ty),
                    constructors: first.map_or(0, |t| t.ctors.len()),
                    constructor_name: ctor.map(|c| c.name.clone()),
                    constructor_ty: ctor.map(|c| c.ty),
                }
            }
        };
        self.events[self.count] = Some(snapshot);
        self.count += 1;
    }
}

fn name_is(name: &Name, expected: &[NamePart]) -> bool {
    name.parts() == expected
}

fn same_level(a: &Level, b: &Level) -> bool {
    match (a.kind(), b.kind()) {
        (LevelKind::Zero, LevelKind::Zero) => true,
        (LevelKind::Succ(x), LevelKind::Succ(y)) => same_level(x, y),
        (LevelKind::Max(a, b), LevelKind::Max(c, d))
        | (LevelKind::IMax(a, b), LevelKind::IMax(c, d)) => same_level(a, c) && same_level(b, d),
        (LevelKind::Param(a), LevelKind::Param(b)) => a.parts() == b.parts(),
        _ => false,
    }
}

/// Compare the typed term shape, not store-local expression handles or hashes.
fn same_expr(a: &ExprStore, x: Expr, b: &ExprStore, y: Expr) -> bool {
    match (a.kind(x), b.kind(y)) {
        (ExprKind::BVar(x), ExprKind::BVar(y)) => x == y,
        (ExprKind::FVar(_), ExprKind::FVar(_)) => false,
        (ExprKind::Sort(x), ExprKind::Sort(y)) => same_level(x, y),
        (ExprKind::Const(x, xl), ExprKind::Const(y, yl)) => {
            x.parts() == y.parts()
                && xl.len() == yl.len()
                && xl.iter().zip(yl.iter()).all(|(x, y)| same_level(x, y))
        }
        (ExprKind::App(xf, xa), ExprKind::App(yf, ya)) => {
            same_expr(a, *xf, b, *yf) && same_expr(a, *xa, b, *ya)
        }
        (ExprKind::Lam(_, xt, xb), ExprKind::Lam(_, yt, yb))
        | (ExprKind::Pi(_, xt, xb), ExprKind::Pi(_, yt, yb)) => {
            same_expr(a, *xt, b, *yt) && same_expr(a, *xb, b, *yb)
        }
        (ExprKind::Let(_, xt, xv, xb), ExprKind::Let(_, yt, yv, yb)) => {
            same_expr(a, *xt, b, *yt) && same_expr(a, *xv, b, *yv) && same_expr(a, *xb, b, *yb)
        }
        (ExprKind::Lit(x), ExprKind::Lit(y)) => x == y,
        (ExprKind::Proj(xn, xi, xe), ExprKind::Proj(yn, yi, ye)) => {
            xn.parts() == yn.parts() && xi == yi && same_expr(a, *xe, b, *ye)
        }
        _ => false,
    }
}

fn sort_at(store: &ExprStore, expr: Expr, successors: usize) -> bool {
    let ExprKind::Sort(level) = store.kind(expr) else {
        return false;
    };
    let mut current = level;
    for _ in 0..successors {
        let LevelKind::Succ(next) = current.kind() else {
            return false;
        };
        current = next;
    }
    matches!(current.kind(), LevelKind::Zero)
}

fn expected_unit_block(expected: &mut ExprStore, name: &str) -> (Expr, Expr) {
    let name = Name::from_dotted(name);
    let level = Level::succ(&Level::zero());
    let type_ty = expected.sort(&level);
    let constructor_ty = expected.constant(&name, &[]);
    (type_ty, constructor_ty)
}

#[test]
fn accepted_declaration_and_inductive_attempts_preserve_typed_payloads() {
    let mut b = B::new();
    let d = b.name("D");
    let level_one = b.lsucc(0);
    let ty = b.sort(level_one);
    let value = b.sort(0);
    b.def(d, &[], ty, value, "@regular 2");
    b.unit_type("Unit");

    let mut trace = Trace::new(2, MAX_PAYLOAD);
    let report = read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
        trace.record(store, call)
    })
    .expect("both kernel attempts are accepted");
    assert!(!trace.overflow);
    assert_eq!(trace.count, 2);

    let mut expected = ExprStore::new();
    let expected_ty = expected.sort(&Level::succ(&Level::zero()));
    let expected_value = expected.sort(&Level::zero());
    let (unit_ty, ctor_ty) = expected_unit_block(&mut expected, "Unit");
    let (
        Some(Snapshot::Declaration {
            name,
            params,
            kind,
            ty,
            value,
            hint,
        }),
        Some(Snapshot::Inductive {
            level_params,
            num_params,
            types,
            type_name,
            type_ty,
            constructors,
            constructor_name,
            constructor_ty,
        }),
    ) = (&trace.events[0], &trace.events[1])
    else {
        panic!("wrong event variants or order")
    };

    assert!(name_is(name, &[NamePart::Str("D".into())]));
    assert_eq!(*params, 0);
    assert_eq!(*kind, Kind::Definition);
    assert!(same_expr(&report.env.store, *ty, &expected, expected_ty));
    assert!(value.is_some_and(|v| same_expr(&report.env.store, v, &expected, expected_value)));
    assert_eq!(*hint, Some(ReducibilityHints::Regular(2)));
    assert_eq!(
        (*level_params, *num_params, *types, *constructors),
        (0, 0, 1, 1)
    );
    assert!(name_is(
        type_name.as_ref().unwrap(),
        &[NamePart::Str("Unit".into())]
    ));
    assert!(name_is(
        constructor_name.as_ref().unwrap(),
        &[NamePart::Str("Unit".into()), NamePart::Str("mk".into())]
    ));
    assert!(same_expr(
        &report.env.store,
        type_ty.unwrap(),
        &expected,
        unit_ty
    ));
    assert!(same_expr(
        &report.env.store,
        constructor_ty.unwrap(),
        &expected,
        ctor_ty
    ));
    assert!(sort_at(&report.env.store, *ty, 1));
    assert_eq!(
        report.env.len(),
        4,
        "type, constructor, recursor and definition are present"
    );
}

#[test]
fn rejected_kernel_attempt_is_observed_before_the_kernel_refuses_it() {
    let mut b = B::new();
    let (_, a_type) = b.prop_axiom("A");
    let t = b.name("t");
    b.theorem(t, &[], a_type, a_type);
    let mut trace = Trace::new(2, MAX_PAYLOAD);
    let result = read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
        trace.record(store, call)
    });
    assert!(matches!(
        result,
        Err(PifError::Kernel(KernelError::TypeMismatch { .. }))
    ));
    assert!(!trace.overflow);
    assert_eq!(trace.count, 2);
    assert!(matches!(
        trace.events[1],
        Some(Snapshot::Declaration {
            kind: Kind::Theorem,
            ..
        })
    ));
    let Some(Snapshot::Declaration { name, .. }) = &trace.events[1] else {
        panic!("missing rejected call")
    };
    assert!(name_is(name, &[NamePart::Str("t".into())]));
}

#[test]
fn proofside_goal_refusal_before_dispatch_has_no_event() {
    let mut b = B::new();
    b.line("goal");
    let gate = GateInputs {
        class: FileClass::ProofSide,
        ..GateInputs::default()
    };
    let mut trace = Trace::new(2, MAX_PAYLOAD);
    let result = read_observed(Environment::new(), &b.bytes(), &gate, |store, call| {
        trace.record(store, call)
    });
    assert!(matches!(result, Err(PifError::GoalRecordNotAllowed)));
    assert_eq!(trace.count, 0);
    assert!(!trace.overflow);
}

#[test]
fn late_trailer_error_keeps_the_actual_prefix_without_returning_an_environment() {
    let mut b = B::new();
    b.prop_axiom("A");
    let bytes = b.text().replace("end 4\n", "end 5\n").into_bytes();
    let mut trace = Trace::new(2, MAX_PAYLOAD);
    let result = read_observed(Environment::new(), &bytes, &lib(), |store, call| {
        trace.record(store, call)
    });
    match result {
        Err(error) => assert_eq!(error, PifError::TrailerMismatch),
        Ok(_) => panic!("a bad trailer was accepted"),
    }
    assert_eq!(trace.count, 1);
    let Some(Snapshot::Declaration {
        name,
        kind: Kind::Axiom,
        ..
    }) = &trace.events[0]
    else {
        panic!("missing prefix")
    };
    assert!(name_is(name, &[NamePart::Str("A".into())]));
}

#[test]
fn unsupported_prim_and_quot_add_no_event_and_keep_prior_attempts() {
    for (record, expected) in [("prim fake 1", "prim"), ("quot", "quot")] {
        let mut b = B::new();
        b.prop_axiom("A");
        b.line(record);
        let mut trace = Trace::new(2, MAX_PAYLOAD);
        let result = read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
            trace.record(store, call)
        });
        match expected {
            "prim" => assert!(matches!(result, Err(PifError::Unsupported(_)))),
            _ => assert!(matches!(result, Err(PifError::FeatureNotDeclared))),
        }
        assert_eq!(trace.count, 1, "{expected} adds no call event");
        let Some(Snapshot::Declaration { name, .. }) = &trace.events[0] else {
            panic!("prior call lost")
        };
        assert!(name_is(name, &[NamePart::Str("A".into())]));
    }
}

#[test]
fn ordinary_and_observed_reads_have_the_same_verdict_report_and_environment() {
    let mut b = B::new();
    let d = b.name("D");
    let level_one = b.lsucc(0);
    let ty = b.sort(level_one);
    let value = b.sort(0);
    b.def(d, &[], ty, value, "@regular 2");
    b.unit_type("Unit");
    let bytes = b.bytes();
    let ordinary = read(Environment::new(), &bytes, &lib()).expect("ordinary read");
    let mut trace = Trace::new(2, MAX_PAYLOAD);
    let observed = read_observed(Environment::new(), &bytes, &lib(), |store, call| {
        trace.record(store, call)
    })
    .expect("observed read");
    assert!(!trace.overflow);
    assert_eq!(ordinary.profile, observed.profile);
    assert_eq!(ordinary.goals, observed.goals);
    assert_eq!(ordinary.decls.len(), observed.decls.len());
    assert_eq!(ordinary.env.len(), observed.env.len());
    for (a, b) in ordinary.decls.iter().zip(&observed.decls) {
        assert_eq!(a.name.parts(), b.name.parts());
        assert_eq!(a.kind, b.kind);
        assert!(same_expr(
            &ordinary.env.store,
            a.ty,
            &observed.env.store,
            b.ty
        ));
    }
}

#[test]
fn observer_overflow_is_inconclusive_and_does_not_stop_the_read() {
    let mut b = B::new();
    b.prop_axiom("A");
    b.prop_axiom("B");
    let mut trace = Trace::new(1, MAX_PAYLOAD);
    let report = read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
        trace.record(store, call)
    })
    .expect("observer overflow cannot change the reader verdict");
    assert_eq!(report.decls.len(), 2);
    assert_eq!(report.env.len(), 2);
    assert!(
        trace.overflow,
        "the dropped second diagnostic makes this case inconclusive"
    );
    assert_eq!(trace.count, 1);
}

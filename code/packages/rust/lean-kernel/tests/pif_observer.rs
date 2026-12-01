//! Direct tests for the PIF reader's optional observation seam.
//!
//! The bounded fixture matcher below is not a grammar-parser differential or PIF-007
//! evidence. It compares a deliberately small, explicit typed schema while each call is
//! live; every shape outside that schema is inconclusive.
#![cfg(feature = "pif-test-observer")]

mod pif_common;

use lean_kernel::env::{DeclKind, ReducibilityHints};
use lean_kernel::expr::{Expr, ExprKind, ExprStore};
use lean_kernel::level::{Level, LevelKind};
use lean_kernel::name::{Name, NamePart};
use lean_kernel::pif::{read, FileClass, GateInputs, PifError};
use lean_kernel::pif_observer::{read_observed, KernelAttempt};
use lean_kernel::{Environment, KernelError};
use pif_common::{lib, B};

const MAX_EVENTS: usize = 4;
const MAX_PAYLOAD: usize = 256;

#[derive(Clone)]
enum LevelCase {
    Zero,
    Param(Vec<NamePart>),
    SuccZero,
    SuccParam(Vec<NamePart>),
}

#[derive(Clone)]
enum ExprCase {
    Sort(LevelCase),
    Const(Vec<NamePart>),
    Unsupported,
}

#[derive(Clone, Copy)]
enum DeclCaseKind {
    Axiom,
    Definition(ReducibilityHints),
    Theorem,
    Opaque,
}

struct DeclCase {
    name: Vec<NamePart>,
    params: Vec<Vec<NamePart>>,
    kind: DeclCaseKind,
    ty: ExprCase,
    value: Option<ExprCase>,
}

struct CtorCase {
    name: Vec<NamePart>,
    ty: ExprCase,
}

struct TypeCase {
    name: Vec<NamePart>,
    ty: ExprCase,
    ctors: Vec<CtorCase>,
}

enum AttemptCase {
    Declaration(DeclCase),
    Inductive {
        level_params: Vec<Vec<NamePart>>,
        num_params: usize,
        types: Vec<TypeCase>,
    },
}

fn parts(dotted: &str) -> Vec<NamePart> {
    Name::from_dotted(dotted).parts()
}

fn unit_block(name: &str) -> AttemptCase {
    AttemptCase::Inductive {
        level_params: vec![],
        num_params: 0,
        types: vec![TypeCase {
            name: parts(name),
            ty: ExprCase::Sort(LevelCase::SuccZero),
            ctors: vec![CtorCase {
                name: parts(&format!("{name}.mk")),
                ty: ExprCase::Const(parts(name)),
            }],
        }],
    }
}

fn twin_block() -> AttemptCase {
    AttemptCase::Inductive {
        level_params: vec![],
        num_params: 0,
        types: vec![TypeCase {
            name: parts("Twin"),
            ty: ExprCase::Sort(LevelCase::SuccZero),
            ctors: vec![
                CtorCase {
                    name: parts("Twin.left"),
                    ty: ExprCase::Const(parts("Twin")),
                },
                CtorCase {
                    name: parts("Twin.right"),
                    ty: ExprCase::Const(parts("Twin")),
                },
            ],
        }],
    }
}

impl LevelCase {
    fn cost(&self) -> Option<usize> {
        match self {
            LevelCase::Zero => Some(1),
            LevelCase::Param(name) => name_cost(name)?.checked_add(1),
            LevelCase::SuccZero => Some(2),
            LevelCase::SuccParam(name) => name_cost(name)?.checked_add(2),
        }
    }
}

impl ExprCase {
    fn cost(&self) -> Option<usize> {
        match self {
            ExprCase::Sort(level) => level.cost()?.checked_add(1),
            ExprCase::Const(name) => name_cost(name)?.checked_add(1),
            ExprCase::Unsupported => Some(1),
        }
    }
}

fn name_cost(parts: &[NamePart]) -> Option<usize> {
    parts.iter().try_fold(1usize, |total, part| {
        let bytes = match part {
            NamePart::Str(s) => s.len(),
            NamePart::Num(_) => 0,
        };
        total.checked_add(1)?.checked_add(bytes)
    })
}

impl AttemptCase {
    /// Upper bound on the fixture fields/nodes/expected name bytes the matcher visits.
    fn cost(&self) -> Option<usize> {
        match self {
            AttemptCase::Declaration(d) => {
                let mut total = 6usize;
                total = total.checked_add(name_cost(&d.name)?)?;
                for param in &d.params {
                    total = total.checked_add(name_cost(param)?)?;
                }
                total = total.checked_add(d.ty.cost()?)?;
                if let Some(value) = &d.value {
                    total = total.checked_add(value.cost()?)?;
                }
                Some(total)
            }
            AttemptCase::Inductive {
                level_params,
                types,
                ..
            } => {
                let mut total = 4usize;
                for param in level_params {
                    total = total.checked_add(name_cost(param)?)?;
                }
                for ty in types {
                    total = total.checked_add(3)?;
                    total = total.checked_add(name_cost(&ty.name)?)?;
                    total = total.checked_add(ty.ty.cost()?)?;
                    for ctor in &ty.ctors {
                        total = total.checked_add(2)?;
                        total = total.checked_add(name_cost(&ctor.name)?)?;
                        total = total.checked_add(ctor.ty.cost()?)?;
                    }
                }
                Some(total)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TraceState {
    Clean,
    Mismatch,
    Unsupported,
    Overflow,
}

/// The callback stores only counters and a latched status. It compares a small complete
/// fixture schema against borrowed typed arguments; no event payload or expression handle
/// escapes the callback. Expected names/descriptors are built before the read.
struct Trace<'a> {
    expected: &'a [AttemptCase],
    count: usize,
    used: usize,
    event_cap: usize,
    payload_cap: usize,
    state: TraceState,
}

impl<'a> Trace<'a> {
    fn new(expected: &'a [AttemptCase], event_cap: usize, payload_cap: usize) -> Trace<'a> {
        assert!(event_cap <= MAX_EVENTS && payload_cap <= MAX_PAYLOAD);
        assert!(expected.len() <= MAX_EVENTS);
        let expected_units = expected
            .iter()
            .try_fold(0usize, |used, case| used.checked_add(case.cost()?));
        assert!(expected_units.is_some_and(|used| used <= MAX_PAYLOAD));
        Trace {
            expected,
            count: 0,
            used: 0,
            event_cap,
            payload_cap,
            state: TraceState::Clean,
        }
    }

    fn record(&mut self, store: &ExprStore, call: KernelAttempt<'_>) {
        if self.state != TraceState::Clean {
            return;
        }
        if self.count == self.event_cap {
            self.state = TraceState::Overflow;
            return;
        }
        let Some(case) = self.expected.get(self.count) else {
            self.state = TraceState::Mismatch;
            return;
        };
        let Some(units) = case.cost() else {
            self.state = TraceState::Overflow;
            return;
        };
        let Some(total) = self.used.checked_add(units) else {
            self.state = TraceState::Overflow;
            return;
        };
        if total > self.payload_cap {
            self.state = TraceState::Overflow;
            return;
        }
        self.used = total;
        self.count += 1;
        self.state = match matches_case(store, call, case) {
            Match::Yes => TraceState::Clean,
            Match::No => TraceState::Mismatch,
            Match::Unsupported => TraceState::Unsupported,
        };
    }

    fn finish(&mut self) {
        if self.state == TraceState::Clean && self.count != self.expected.len() {
            self.state = TraceState::Mismatch;
        }
    }
}

#[derive(Clone, Copy)]
enum Match {
    Yes,
    No,
    Unsupported,
}

fn name_matches(actual: &Name, expected: &[NamePart]) -> bool {
    actual.matches_parts(expected)
}

fn bool_match(equal: bool) -> Match {
    if equal {
        Match::Yes
    } else {
        Match::No
    }
}

fn level_matches(actual: &Level, expected: &LevelCase) -> Match {
    match (actual.kind(), expected) {
        (LevelKind::Zero, LevelCase::Zero) => Match::Yes,
        (LevelKind::Zero, _) => Match::No,
        (LevelKind::Param(name), LevelCase::Param(parts)) => bool_match(name_matches(name, parts)),
        (LevelKind::Param(_), _) => Match::No,
        (LevelKind::Succ(next), LevelCase::SuccZero) => match next.kind() {
            LevelKind::Zero => Match::Yes,
            LevelKind::Param(_) => Match::No,
            LevelKind::Succ(_) | LevelKind::Max(_, _) | LevelKind::IMax(_, _) => Match::Unsupported,
        },
        (LevelKind::Succ(next), LevelCase::SuccParam(parts)) => match next.kind() {
            LevelKind::Param(name) => bool_match(name_matches(name, parts)),
            LevelKind::Zero => Match::No,
            LevelKind::Succ(_) | LevelKind::Max(_, _) | LevelKind::IMax(_, _) => Match::Unsupported,
        },
        (LevelKind::Succ(_), _) => Match::No,
        (LevelKind::Max(_, _) | LevelKind::IMax(_, _), _) => Match::Unsupported,
    }
}

fn expr_matches(store: &ExprStore, actual: Expr, expected: &ExprCase) -> Match {
    match (store.kind(actual), expected) {
        (ExprKind::Sort(level), ExprCase::Sort(case)) => level_matches(level, case),
        (ExprKind::Const(name, levels), ExprCase::Const(parts)) => {
            if levels.is_empty() {
                bool_match(name_matches(name, parts))
            } else {
                Match::Unsupported
            }
        }
        (ExprKind::Sort(_) | ExprKind::Const(_, _), ExprCase::Unsupported) => Match::Unsupported,
        (ExprKind::Sort(_) | ExprKind::Const(_, _), _) => Match::No,
        _ => Match::Unsupported,
    }
}

fn params_match(actual: &[Name], expected: &[Vec<NamePart>]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(name, parts)| name_matches(name, parts))
}

fn matches_case(store: &ExprStore, call: KernelAttempt<'_>, case: &AttemptCase) -> Match {
    match (call, case) {
        (KernelAttempt::Declaration(actual), AttemptCase::Declaration(expected)) => {
            let (kind, hint) = match &actual.kind {
                DeclKind::Axiom => (Some(DeclCaseKind::Axiom), None),
                DeclKind::Definition { hints, .. } => {
                    (Some(DeclCaseKind::Definition(*hints)), Some(*hints))
                }
                DeclKind::Theorem { .. } => (Some(DeclCaseKind::Theorem), None),
                DeclKind::Opaque { .. } => (Some(DeclCaseKind::Opaque), None),
                DeclKind::Inductive(_) | DeclKind::Constructor(_) | DeclKind::Recursor(_) => {
                    return Match::Unsupported;
                }
            };
            let kind_matches = match (kind, expected.kind) {
                (Some(DeclCaseKind::Axiom), DeclCaseKind::Axiom)
                | (Some(DeclCaseKind::Theorem), DeclCaseKind::Theorem)
                | (Some(DeclCaseKind::Opaque), DeclCaseKind::Opaque) => true,
                (Some(DeclCaseKind::Definition(a)), DeclCaseKind::Definition(b)) => a == b,
                _ => false,
            };
            let value = actual.value();
            let value_matches = match (value, &expected.value) {
                (None, None) => Match::Yes,
                (Some(value), Some(shape)) => expr_matches(store, value, shape),
                _ => Match::No,
            };
            if !kind_matches
                || hint != expected_hint(expected.kind)
                || !name_matches(&actual.name, &expected.name)
                || !params_match(&actual.level_params, &expected.params)
            {
                return Match::No;
            }
            let ty_matches = expr_matches(store, actual.ty, &expected.ty);
            if !matches!(ty_matches, Match::Yes) {
                return ty_matches;
            }
            value_matches
        }
        (
            KernelAttempt::Inductive(actual),
            AttemptCase::Inductive {
                level_params,
                num_params,
                types,
            },
        ) => {
            if actual.level_params.len() != level_params.len()
                || actual.num_params != *num_params
                || actual.types.len() != types.len()
                || !params_match(&actual.level_params, level_params)
            {
                return Match::No;
            }
            for (actual_type, expected_type) in actual.types.iter().zip(types) {
                if actual_type.ctors.len() != expected_type.ctors.len()
                    || !name_matches(&actual_type.name, &expected_type.name)
                {
                    return Match::No;
                }
                let ty = expr_matches(store, actual_type.ty, &expected_type.ty);
                if !matches!(ty, Match::Yes) {
                    return ty;
                }
                for (actual_ctor, expected_ctor) in
                    actual_type.ctors.iter().zip(&expected_type.ctors)
                {
                    if !name_matches(&actual_ctor.name, &expected_ctor.name) {
                        return Match::No;
                    }
                    let ty = expr_matches(store, actual_ctor.ty, &expected_ctor.ty);
                    if !matches!(ty, Match::Yes) {
                        return ty;
                    }
                }
            }
            Match::Yes
        }
        _ => Match::No,
    }
}

fn expected_hint(kind: DeclCaseKind) -> Option<ReducibilityHints> {
    match kind {
        DeclCaseKind::Definition(hint) => Some(hint),
        DeclCaseKind::Axiom | DeclCaseKind::Theorem | DeclCaseKind::Opaque => None,
    }
}

fn axiom_case(name: &str) -> AttemptCase {
    AttemptCase::Declaration(DeclCase {
        name: parts(name),
        params: vec![],
        kind: DeclCaseKind::Axiom,
        ty: ExprCase::Sort(LevelCase::Zero),
        value: None,
    })
}

fn one(expected: AttemptCase) -> [AttemptCase; 1] {
    [expected]
}

#[test]
fn accepted_declaration_and_inductive_attempts_match_complete_fixture_fields() {
    let mut b = B::new();
    let d = b.name("D");
    let u_name = b.name("u");
    let u = b.lparam(u_name);
    let succ_u = b.lsucc(u);
    let ty = b.sort(succ_u);
    let value = b.sort(u);
    b.def(d, &[u_name], ty, value, "@regular 2");
    b.unit_type("Unit");

    let expected = [
        AttemptCase::Declaration(DeclCase {
            name: parts("D"),
            params: vec![parts("u")],
            kind: DeclCaseKind::Definition(ReducibilityHints::Regular(2)),
            ty: ExprCase::Sort(LevelCase::SuccParam(parts("u"))),
            value: Some(ExprCase::Sort(LevelCase::Param(parts("u")))),
        }),
        unit_block("Unit"),
    ];
    let mut trace = Trace::new(&expected, 2, MAX_PAYLOAD);
    let report = read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
        trace.record(store, call)
    })
    .expect("both kernel attempts are accepted");
    trace.finish();
    assert_eq!(trace.state, TraceState::Clean);
    assert_eq!(trace.count, 2);
    assert_eq!(report.env.len(), 4);
    let rec = report.env.get(&Name::from_dotted("Unit.rec")).unwrap();
    assert!(matches!(rec.kind, DeclKind::Recursor(_)));
}

#[test]
fn rejected_kernel_attempt_is_observed_and_its_typed_payload_is_checked() {
    let mut b = B::new();
    let (_, a_type) = b.prop_axiom("A");
    let t = b.name("t");
    let false_value = b.sort(0);
    b.theorem(t, &[], a_type, false_value);
    let expected = [
        axiom_case("A"),
        AttemptCase::Declaration(DeclCase {
            name: parts("t"),
            params: vec![],
            kind: DeclCaseKind::Theorem,
            ty: ExprCase::Const(parts("A")),
            value: Some(ExprCase::Sort(LevelCase::Zero)),
        }),
    ];
    let mut trace = Trace::new(&expected, 2, MAX_PAYLOAD);
    let result = read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
        trace.record(store, call)
    });
    assert!(matches!(
        result,
        Err(PifError::Kernel(KernelError::TypeMismatch { .. }))
    ));
    trace.finish();
    assert_eq!(trace.state, TraceState::Clean);
    assert_eq!(trace.count, 2, "the rejected theorem attempt is included");
}

#[test]
fn proofside_goal_refusal_before_dispatch_has_no_event() {
    let mut b = B::new();
    b.line("goal");
    let gate = GateInputs {
        class: FileClass::ProofSide,
        ..GateInputs::default()
    };
    let mut trace = Trace::new(&[], 2, MAX_PAYLOAD);
    let result = read_observed(Environment::new(), &b.bytes(), &gate, |store, call| {
        trace.record(store, call)
    });
    assert!(matches!(result, Err(PifError::GoalRecordNotAllowed)));
    trace.finish();
    assert_eq!(trace.count, 0);
    assert_eq!(trace.state, TraceState::Clean);
}

#[test]
fn late_trailer_error_keeps_only_the_checked_actual_prefix() {
    let mut b = B::new();
    b.prop_axiom("A");
    let bytes = b.text().replace("end 4\n", "end 5\n").into_bytes();
    let expected = one(axiom_case("A"));
    let mut trace = Trace::new(&expected, 2, MAX_PAYLOAD);
    let result = read_observed(Environment::new(), &bytes, &lib(), |store, call| {
        trace.record(store, call)
    });
    assert!(matches!(result, Err(PifError::TrailerMismatch)));
    trace.finish();
    assert_eq!(trace.count, 1);
    assert_eq!(trace.state, TraceState::Clean);
}

#[test]
fn unsupported_prim_and_quot_keep_prior_attempts_without_inventing_events() {
    for (record, is_prim) in [("prim fake 1", true), ("quot", false)] {
        let mut b = B::new();
        b.prop_axiom("A");
        b.line(record);
        let expected = one(axiom_case("A"));
        let mut trace = Trace::new(&expected, 2, MAX_PAYLOAD);
        let result = read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
            trace.record(store, call)
        });
        match (is_prim, result) {
            (true, Err(PifError::Unsupported(_))) | (false, Err(PifError::FeatureNotDeclared)) => {}
            _ => panic!("unexpected result for {record}"),
        }
        trace.finish();
        assert_eq!(trace.count, 1);
        assert_eq!(trace.state, TraceState::Clean);
    }
}

#[test]
fn ordinary_and_observed_reads_match_report_headers_and_environment_size() {
    // This seam-only equality check is deliberately bounded to the report header and
    // fixture shape. Full resulting-environment parity belongs to the later PIF-007 work.
    let mut b = B::new();
    let d = b.name("D");
    let u_name = b.name("u");
    let u = b.lparam(u_name);
    let succ_u = b.lsucc(u);
    let ty = b.sort(succ_u);
    let value = b.sort(u);
    b.def(d, &[u_name], ty, value, "@regular 2");
    b.unit_type("Unit");
    let bytes = b.bytes();
    let ordinary = read(Environment::new(), &bytes, &lib()).expect("ordinary read");
    let expected = [
        AttemptCase::Declaration(DeclCase {
            name: parts("D"),
            params: vec![parts("u")],
            kind: DeclCaseKind::Definition(ReducibilityHints::Regular(2)),
            ty: ExprCase::Sort(LevelCase::SuccParam(parts("u"))),
            value: Some(ExprCase::Sort(LevelCase::Param(parts("u")))),
        }),
        unit_block("Unit"),
    ];
    let mut trace = Trace::new(&expected, 2, MAX_PAYLOAD);
    let observed = read_observed(Environment::new(), &bytes, &lib(), |store, call| {
        trace.record(store, call)
    })
    .expect("observed read");
    trace.finish();
    assert_eq!(trace.state, TraceState::Clean);
    assert_eq!(ordinary.profile, observed.profile);
    assert_eq!(ordinary.goals, observed.goals);
    assert_eq!(ordinary.decls.len(), observed.decls.len());
    assert_eq!(ordinary.env.len(), observed.env.len());
    for ((left, right), name) in ordinary
        .decls
        .iter()
        .zip(&observed.decls)
        .zip(["D", "Unit", "Unit.mk", "Unit.rec"])
    {
        assert_eq!(left.kind, right.kind);
        let expected_name = parts(name);
        assert!(left.name.matches_parts(&expected_name));
        assert!(right.name.matches_parts(&expected_name));
    }
    assert!(matches!(
        ordinary
            .env
            .get(&Name::from_dotted("Unit.rec"))
            .unwrap()
            .kind,
        DeclKind::Recursor(_)
    ));
    assert!(matches!(
        observed
            .env
            .get(&Name::from_dotted("Unit.rec"))
            .unwrap()
            .kind,
        DeclKind::Recursor(_)
    ));
}

#[test]
fn observer_overflow_is_inconclusive_and_does_not_stop_the_read() {
    let mut b = B::new();
    b.prop_axiom("A");
    b.prop_axiom("B");
    let expected = one(axiom_case("A"));
    let mut trace = Trace::new(&expected, 1, MAX_PAYLOAD);
    let report = read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
        trace.record(store, call)
    })
    .expect("observer overflow cannot change the reader verdict");
    assert_eq!(report.decls.len(), 2);
    assert_eq!(report.env.len(), 2);
    assert_eq!(trace.state, TraceState::Overflow);
    assert_eq!(trace.count, 1);
}

#[test]
fn payload_budget_accepts_exact_fill_and_marks_first_excess_inconclusive() {
    let mut b = B::new();
    b.prop_axiom("A");
    let expected = one(axiom_case("A"));
    let exact = expected[0].cost().unwrap();
    let mut trace = Trace::new(&expected, 1, exact);
    assert!(
        read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
            trace.record(store, call)
        })
        .is_ok()
    );
    trace.finish();
    assert_eq!(trace.state, TraceState::Clean);
    assert_eq!(trace.used, exact);

    let mut trace = Trace::new(&expected, 1, exact - 1);
    assert!(
        read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
            trace.record(store, call)
        })
        .is_ok()
    );
    assert_eq!(trace.state, TraceState::Overflow);
    assert_eq!(trace.count, 0);
}

#[test]
fn every_ordered_constructor_in_the_block_is_compared() {
    let mut b = B::new();
    let ty = b.name("Twin");
    let left = b.nstr(ty, "left");
    let right = b.nstr(ty, "right");
    let one_level = b.lsucc(0);
    let type_ty = b.sort(one_level);
    let type_value = b.cnst(ty, &[]);
    b.line("inductive [] 0 1");
    b.line(&format!("itype {ty} {type_ty} 2"));
    b.line(&format!("ictor {left} {type_value}"));
    b.line(&format!("ictor {right} {type_value}"));
    let expected = one(twin_block());
    let mut trace = Trace::new(&expected, 1, MAX_PAYLOAD);
    assert!(
        read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
            trace.record(store, call)
        })
        .is_ok()
    );
    trace.finish();
    assert_eq!(trace.state, TraceState::Clean);
    assert_eq!(trace.count, 1);
}

#[test]
fn unsupported_expression_shapes_are_explicitly_inconclusive() {
    let mut b = B::new();
    let (_, a) = b.prop_axiom("A");
    let id = b.name("id");
    let binder = b.name("x");
    let pi = b.pi(binder, a, a);
    let zero = b.var(0);
    let lam = b.lam(binder, a, zero);
    b.def(id, &[], pi, lam, "@regular 2");
    let expected = [
        axiom_case("A"),
        AttemptCase::Declaration(DeclCase {
            name: parts("id"),
            params: vec![],
            kind: DeclCaseKind::Definition(ReducibilityHints::Regular(2)),
            ty: ExprCase::Unsupported,
            value: Some(ExprCase::Unsupported),
        }),
    ];
    let mut trace = Trace::new(&expected, 2, MAX_PAYLOAD);
    assert!(
        read_observed(Environment::new(), &b.bytes(), &lib(), |store, call| {
            trace.record(store, call)
        })
        .is_ok()
    );
    assert_eq!(trace.state, TraceState::Unsupported);
    assert_eq!(trace.count, 2);
}

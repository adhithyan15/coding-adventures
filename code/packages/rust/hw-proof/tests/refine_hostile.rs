//! Hostile and flaky inputs to the `refine` claim: a specification machine or a predicate that
//! lies about its shape, misuses the domain, grows without bound, or changes its answer
//! between the builds of the same claim. Every one is a refusal; none is a pass.

mod common;
use common::toy::*;
use common::*;
use hw_proof::{
    AbsMap, BvDomain, Claim, Code, Failure, FieldDef, Limits, Machine, Pred, Refinement, Report,
    SpecIo,
};
use std::cell::Cell;

const INV: &str = "gate/toy/inv";
const RESET2: &str = "gate/toy/reset2";
const REFINE: &str = "gate/toy/refine";

// ------------------------------------------------------------------ a hostile machine --

/// How the machine misbehaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
enum Shape {
    /// `fields()` is empty.
    NoFields,
    /// A field 0 bits wide.
    ZeroWidth,
    /// Two fields with one name.
    DupNames,
    /// One 1-bit field (leaving every other state bit unmapped).
    OneField,
    /// Three fields (more than the abs map names).
    MoreFieldsThanMapped,
    /// `done_1` is 2 bits wide.
    DoneWide,
    /// `Init_A` is 2 bits wide.
    InitWide,
    /// `step_A` returns one field.
    StepCount,
    /// `step_A` returns a field of the wrong width.
    StepWidth,
    /// `ext` has another shape at clock 2.
    ExtShape,
    /// `obs` returns one value.
    ObsCount,
    /// `obs` returns a value of the wrong width.
    ObsWidth,
    /// A class predicate 2 bits wide.
    CaseWide,
    /// `step_A` adds values of different widths (a domain fault).
    FaultStep,
    /// `obs` grows the graph past its budget.
    Huge,
}

struct Hostile {
    inner: ToyIsa,
    shape: Shape,
    cases: bool,
}

impl Hostile {
    fn new(shape: Shape) -> Hostile {
        Hostile {
            inner: ToyIsa::good(),
            shape,
            cases: shape == Shape::CaseWide,
        }
    }
}

impl Machine for Hostile {
    fn fields(&self) -> Vec<FieldDef> {
        match self.shape {
            Shape::NoFields => Vec::new(),
            Shape::ZeroWidth => vec![FieldDef::new("pc", 0), FieldDef::new("acc", 3)],
            Shape::DupNames => vec![FieldDef::new("pc", 3), FieldDef::new("pc", 3)],
            Shape::OneField => vec![FieldDef::new("pc", 1)],
            Shape::MoreFieldsThanMapped => vec![
                FieldDef::new("pc", 3),
                FieldDef::new("acc", 3),
                FieldDef::new("extra", 1),
            ],
            _ => Machine::fields(&self.inner),
        }
    }

    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        let mut v = self.inner.step(d, a, e)?;
        match self.shape {
            Shape::StepCount => {
                v.pop();
            }
            Shape::StepWidth => {
                let wide = d.constant(4, 0);
                v[0] = wide;
            }
            Shape::FaultStep => {
                let narrow = d.constant(2, 0);
                v[0] = d.add(&v[0], &narrow);
            }
            _ => {}
        }
        Ok(v)
    }

    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        if self.shape == Shape::InitWide {
            return Ok(d.constant(2, 3));
        }
        self.inner.init(d, a)
    }

    fn ext<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        let mut v = self.inner.ext(d, k, ins)?;
        if self.shape == Shape::ExtShape && k == 2 {
            v.pop();
        }
        Ok(v)
    }

    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        if self.shape == Shape::DoneWide && k == 1 {
            return Ok(d.constant(2, 1));
        }
        self.inner.done(d, k, a, ins)
    }

    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        let mut v = self.inner.obs(d, k, a, ins)?;
        match self.shape {
            Shape::ObsCount => {
                v.pop();
            }
            Shape::ObsWidth => {
                v[0] = d.constant(5, 0);
            }
            Shape::Huge => {
                // A 3000-bit value from the three pc bits, added to itself: ~15,000 AND nodes
                // each time. A few of them pass any small budget.
                let mut w = d.concat(&a[0], &a[1]);
                let mut u = d.concat(&a[1], &a[0]);
                for _ in 0..9 {
                    w = d.concat(&w, &w);
                    u = d.concat(&u, &u);
                }
                for _ in 0..6 {
                    w = d.add(&w, &u);
                }
                let low = d.slice(&w, 2, 0);
                v[0] = low;
            }
            _ => {}
        }
        Ok(v)
    }

    // `cases` and `case` are the trait defaults unless `CaseWide` asks for a class.
    fn cases(&self) -> Vec<String> {
        if self.cases {
            vec!["all".to_string()]
        } else {
            Vec::new()
        }
    }

    fn case<D: BvDomain>(
        &self,
        d: &mut D,
        _j: usize,
        _a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        Ok(d.constant(2, 3))
    }
}

/// A machine that keeps the trait's default `cases` and `case`.
struct Plain(ToyIsa);

impl Machine for Plain {
    fn fields(&self) -> Vec<FieldDef> {
        Machine::fields(&self.0)
    }
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        self.0.step(d, a, e)
    }
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        self.0.init(d, a)
    }
    fn ext<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        self.0.ext(d, k, ins)
    }
    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        self.0.done(d, k, a, ins)
    }
    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        self.0.obs(d, k, a, ins)
    }
}

fn refinement_of<'a>(m: &'a impl Machine, p: &'a ToyParts) -> Refinement<'a> {
    Refinement::new(m, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .control_input("rst")
}

fn run_with(
    net: &hnl_flat::FlatNetlist,
    r: &Refinement<'_>,
    limits: &Limits,
    second: bool,
) -> Result<Report, Failure> {
    let claim = if second {
        Claim::reset_second_form_of(RESET2, r)
    } else {
        Claim::refine(REFINE, r, INV, RESET2)
    };
    prove(&claim, net, limits)
}

fn expect(r: Result<Report, Failure>, code: Code, needle: &str) {
    match r {
        Err(Failure::Finding { code: c, message }) => {
            assert_eq!(c, code, "{message}");
            assert!(message.contains(needle), "{message:?} lacks {needle:?}");
        }
        other => panic!("expected {code:?} mentioning {needle:?}, got {other:?}"),
    }
}

#[test]
fn the_trait_defaults_and_the_accessors_work() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let plain = Plain(ToyIsa::good());
    let r = refinement_of(&plain, &p);
    assert_eq!(r.k(), 2);
    assert!(r.observes_memory());
    assert!(run_with(&net, &r, &Limits::default(), false).is_ok());
    let none = Refinement::new(&plain, TOY_SRC, 2)
        .observe("addr")
        .ignore_output("ph");
    assert!(!none.observes_memory());
}

#[test]
fn a_machine_that_lies_about_its_shape_is_hw10() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let l = Limits::default();
    let table: [(Shape, &str); 12] = [
        (Shape::NoFields, "0 fields"),
        (Shape::ZeroWidth, "0 bits wide"),
        (Shape::DupNames, "same name"),
        (
            Shape::MoreFieldsThanMapped,
            "specification field extra is not mapped",
        ),
        (Shape::DoneWide, "done_k is 2 bits wide"),
        (Shape::StepCount, "step_A does not have the shape"),
        (Shape::StepWidth, "step_A does not have the shape"),
        (Shape::ExtShape, "ext does not have the shape"),
        (Shape::ObsCount, "obs_k does not have the shape"),
        (Shape::ObsWidth, "obs_k does not have the shape"),
        (Shape::CaseWide, "a class predicate is 2 bits wide"),
        (Shape::FaultStep, "misused an operation"),
    ];
    for (shape, needle) in table {
        let m = Hostile::new(shape);
        let r = refinement_of(&m, &p);
        let res = run_with(&net, &r, &l, false);
        expect(res, Code::Hw10, needle);
    }
    // `Init_A` is the second form's own function.
    let m = Hostile::new(Shape::InitWide);
    let r = refinement_of(&m, &p);
    expect(
        run_with(&net, &r, &l, true),
        Code::Hw10,
        "Init_A is 2 bits wide",
    );
    // One field leaves every other state bit unmapped: a long list is cut with "...".
    let m = Hostile::new(Shape::OneField);
    let r = Refinement::new(&m, TOY_SRC, 2)
        .abs(AbsMap::new().field("pc", &[6]))
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .control_input("rst");
    expect(run_with(&net, &r, &l, false), Code::Hw10, "...");
}

#[test]
fn a_function_that_grows_the_graph_without_bound_is_hw01() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let m = Hostile::new(Shape::Huge);
    let r = refinement_of(&m, &p);
    let l = Limits {
        max_refine_ands: 30_000,
        ..Limits::default()
    };
    expect(run_with(&net, &r, &l, false), Code::Hw01, "size budget");
}

#[test]
fn the_state_and_conjunct_limits_are_hw01() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let few_bits = Limits {
        max_state_bits: 4,
        ..Limits::default()
    };
    expect(
        run_with(&net, &r, &few_bits, false),
        Code::Hw01,
        "state bits",
    );
    let one_conj = Limits {
        max_conjuncts: 1,
        ..Limits::default()
    };
    expect(
        run_with(&net, &r, &one_conj, false),
        Code::Hw01,
        "conjuncts",
    );
    // No candidate edit at all: no control, so no row.
    let no_candidates = Limits {
        max_candidates: 0,
        ..Limits::default()
    };
    expect(
        run_with(&net, &r, &no_candidates, false),
        Code::Hw06,
        "no control",
    );
}

#[test]
fn a_map_that_maps_one_field_twice_or_declares_too_many_data_inputs_is_hw10() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let l = Limits::default();
    // Two entries, as many as the machine has fields, but `acc` is never mapped and `pc`
    // twice: the duplicate is found first.
    let abs = AbsMap::new()
        .field_range("pc", 6, 3)
        .field_range("pc", 6, 3)
        .control(&[0, 1, 2, 3, 4, 5, 9, 10]);
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(abs)
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .control_input("rst");
    expect(run_with(&net, &r, &l, false), Code::Hw10, "mapped twice");
    // More data inputs declared than the netlist has input ports.
    let r = p
        .refinement()
        .data_input("rom")
        .data_input("clk")
        .data_input("rst");
    expect(
        run_with(&net, &r, &l, false),
        Code::Hw10,
        "more data input declarations",
    );
}

// -------------------------------------------------------------------------- flaky --

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flake {
    /// The 1-bit result is inverted from the nth call on.
    Negate,
    /// The result is 2 bits wide.
    Wide,
    /// The result is the sum of mismatched widths (a domain fault).
    Fault,
}

fn flake<D: BvDomain>(d: &mut D, v: D::V, mode: Flake) -> D::V {
    match mode {
        Flake::Negate => d.not(&v),
        Flake::Wide => d.concat(&v, &v),
        Flake::Fault => {
            let wide = d.constant(2, 0);
            d.add(&v, &wide)
        }
    }
}

/// A predicate that answers like `inner` for the first `after` calls and then flakes.
struct FlakyPred<'a, P: Pred> {
    inner: &'a P,
    calls: Cell<usize>,
    after: usize,
    mode: Flake,
}

impl<P: Pred> Pred for FlakyPred<'_, P> {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let n = self.calls.get();
        self.calls.set(n + 1);
        let v = self.inner.eval(d, io);
        if n < self.after {
            v
        } else {
            flake(d, v, self.mode)
        }
    }
}

/// A machine that delegates to the toy ISA, and from the nth call of any function on flakes
/// `done_k`.
struct FlakyMachine {
    inner: ToyIsa,
    calls: Cell<usize>,
    after: usize,
    mode: Flake,
}

impl FlakyMachine {
    fn tick(&self) -> bool {
        let n = self.calls.get();
        self.calls.set(n + 1);
        n >= self.after
    }
}

impl Machine for FlakyMachine {
    fn fields(&self) -> Vec<FieldDef> {
        Machine::fields(&self.inner)
    }
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        self.tick();
        self.inner.step(d, a, e)
    }
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        let v = self.inner.init(d, a)?;
        Ok(if self.tick() {
            flake(d, v, self.mode)
        } else {
            v
        })
    }
    fn ext<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        self.tick();
        self.inner.ext(d, k, ins)
    }
    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        let v = self.inner.done(d, k, a, ins)?;
        Ok(if self.tick() {
            flake(d, v, self.mode)
        } else {
            v
        })
    }
    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        let mut v = self.inner.obs(d, k, a, ins)?;
        if self.tick() && self.mode == Flake::Negate {
            // Another address from the nth call on.
            let one = d.constant(3, 1);
            v[0] = d.add(&v[0], &one);
        }
        Ok(v)
    }
}

/// One run of the correct claim with something flaky; the message of the failure, if any.
fn outcome(r: &Result<Report, Failure>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(f) => f.to_string(),
    }
}

/// One sweep: every predicate and the machine, in every flaking mode, from every call number
/// in a range. The messages of every outcome, in order.
fn sweep(net: &hnl_flat::FlatNetlist, p: &ToyParts, second: bool) -> Vec<String> {
    let l = Limits::default();
    let mut seen: Vec<String> = Vec::new();
    let env = Const(true);
    for which in 0..4usize {
        for after in (0..26usize).chain([usize::MAX]) {
            for mode in [Flake::Negate, Flake::Wide, Flake::Fault] {
                if mode != Flake::Negate && after > 6 && after != usize::MAX {
                    continue;
                }
                let pick = |w: usize| if w == which { after } else { usize::MAX };
                let f_env = FlakyPred {
                    inner: &env,
                    calls: Cell::new(0),
                    after: pick(0),
                    mode,
                };
                let f_bnd = FlakyPred {
                    inner: &p.phase0,
                    calls: Cell::new(0),
                    after: pick(1),
                    mode,
                };
                let f_inv = FlakyPred {
                    inner: &p.lat_clear,
                    calls: Cell::new(0),
                    after: pick(2),
                    mode,
                };
                let f_rst = FlakyPred {
                    inner: &p.rst,
                    calls: Cell::new(0),
                    after: pick(3),
                    mode,
                };
                let r = Refinement::new(&p.isa, TOY_SRC, 2)
                    .abs(toy_abs())
                    .boundary("phase0", &f_bnd)
                    .inv(&p.zlow)
                    .inv(&f_inv)
                    .rst(&f_rst)
                    .env("gate/toy/env", &f_env)
                    .observe_memory("addr")
                    .observe("acc")
                    .ignore_output("ph")
                    .data_input("rom")
                    .control_input("rst");
                let res = run_with(net, &r, &l, second);
                if let Ok(rep) = &res {
                    assert_eq!(rep.rows.len(), 1);
                }
                seen.push(outcome(&res));
            }
        }
    }
    for mode in [Flake::Negate, Flake::Wide, Flake::Fault] {
        for after in (0..(if mode == Flake::Negate { 40 } else { 8 })).chain([usize::MAX]) {
            let m = FlakyMachine {
                inner: ToyIsa::good(),
                calls: Cell::new(0),
                after,
                mode,
            };
            let r = refinement_of(&m, p);
            seen.push(outcome(&run_with(net, &r, &l, second)));
        }
    }
    seen
}

/// A flaky component is never a pass that says more than the claim: every outcome is a
/// refusal or the one correct row, and across the sweeps the defensive refusals all occur.
#[test]
fn a_predicate_or_machine_that_changes_between_builds_is_never_a_wrong_pass() {
    let p = ToyParts::good();
    let mut seen: Vec<String> = Vec::new();
    for second in [false, true] {
        seen.extend(sweep(&toy_cpu(ToyNet::Good), &p, second));
    }
    // On a design the claim does not hold for, the real obligation is SAT, and a flaky
    // component makes the model fail to replay.
    seen.extend(sweep(&toy_cpu(ToyNet::AddrZero), &p, false));
    let any = |needle: &str| seen.iter().any(|m| m.contains(needle));
    assert!(any("changed between two builds"), "{seen:#?}");
    assert!(
        any("the solver's counterexample does not replay"),
        "{seen:#?}"
    );
    assert!(
        any("does not satisfy the constraints when replayed"),
        "{seen:#?}"
    );
    assert!(
        any("the control is SAT but its model does not replay"),
        "{seen:#?}"
    );
    assert!(seen.iter().any(|m| m == "ok"), "the unflaked runs pass");
}

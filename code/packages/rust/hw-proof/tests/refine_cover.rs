//! The remaining refusals of the refine engine, each reached by a hostile claim: a machine
//! with more fields than the netlist has state bits, a field as wide as a range says, a state
//! bit with two roles, an unrolling over the budget, a claim that cites the wrong things, and
//! a specification that means one thing to the solver's graph and another to the concrete
//! engines. The last is the two-engine replay doing its job: the replay is armed after `n`
//! concrete evaluations, so that every point of the proof (the witnesses, the real
//! obligation, the controls) is hit.

mod common;
use common::toy::*;
use common::*;
use hw_proof::{
    prove, AbsMap, BvDomain, Claim, Code, Failure, FieldDef, Limits, Machine, Pred, Refinement,
    SpecIo,
};
use std::cell::Cell;

const INV: &str = "gate/toy/inv";
const RESET2: &str = "gate/toy/reset2";
const REFINE: &str = "gate/toy/refine";

fn concrete<D>() -> bool {
    std::any::type_name::<D>().contains("Concrete")
}

/// The toy machine with its field list replaced.
struct Fields(ToyIsa, Vec<FieldDef>);

impl Machine for Fields {
    fn fields(&self) -> Vec<FieldDef> {
        self.1.clone()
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

fn claim_with<'a, M: Machine>(m: &'a M, p: &'a ToyParts, abs: AbsMap) -> Refinement<'a> {
    Refinement::new(m, TOY_SRC, 2)
        .abs(abs)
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

fn refuse(r: &Refinement<'_>, net: &hnl_flat::FlatNetlist, l: &Limits) -> Failure {
    prove(&Claim::refine(REFINE, r, INV, RESET2), net, l).unwrap_err()
}

#[test]
fn a_machine_with_more_fields_than_the_netlist_has_state_bits_is_hw10() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // The toy has 11 state bits.
    let many: Vec<FieldDef> = (0..12)
        .map(|k| FieldDef::new(&format!("f{k}"), 1))
        .collect();
    let m = Fields(ToyIsa::good(), many);
    let r = claim_with(&m, &p, toy_abs());
    let e = refuse(&r, &net, &Limits::default());
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("11 state bits"), "{e}");
}

#[test]
fn a_field_wider_than_the_netlist_is_refused_before_its_bits_are_listed() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let m = Fields(
        ToyIsa::good(),
        vec![FieldDef::new("pc", 1 << 40), FieldDef::new("acc", 3)],
    );
    let abs = AbsMap::new()
        .field_range("pc", 0, 1 << 40)
        .field_range("acc", 0, 3);
    let r = claim_with(&m, &p, abs);
    let e = refuse(&r, &net, &Limits::default());
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("wider than the netlist's"), "{e}");
}

#[test]
fn a_state_bit_with_two_roles_is_hw10_and_names_the_roles() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // Bit 6 is in `pc` and in the control set.
    let abs = AbsMap::new()
        .field_range("pc", 6, 3)
        .field_range("acc", 0, 3)
        .control(&[3, 4, 5, 9, 10, 6]);
    let r = claim_with(&p.isa, &p, abs);
    let e = refuse(&r, &net, &Limits::default());
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("two roles"), "{e}");
    // Bit 3 is in the control set and the don't-care set.
    let abs = AbsMap::new()
        .field_range("pc", 6, 3)
        .field_range("acc", 0, 3)
        .dont_care(&[3])
        .control(&[3, 4, 5, 9, 10]);
    let r = claim_with(&p.isa, &p, abs);
    let e = refuse(&r, &net, &Limits::default());
    assert!(e.to_string().contains("two roles"), "{e}");
}

/// The unrolling of `K` clocks is checked against the budget before each copy of the netlist:
/// a budget that holds the netlist but not two copies is refused, naming the unrolling.
#[test]
fn an_unrolling_over_the_budget_is_hw01_before_the_copy_is_made() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let mut seen = Vec::new();
    for budget in (200..6000).step_by(100) {
        let e = prove(
            &Claim::refine(REFINE, &r, INV, RESET2),
            &net,
            &Limits {
                max_refine_ands: budget,
                ..Limits::default()
            },
        );
        if let Err(e) = e {
            seen.push(e.to_string());
        }
    }
    assert!(
        seen.iter().any(|m| m.contains("unrolling")),
        "no budget produced the unrolling refusal: {seen:#?}"
    );
}

/// Every output port ignored: nothing is observed, and the row says so (no `obs` part).
#[test]
fn a_claim_that_observes_no_port_has_no_obs_part() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .ignore_output("addr")
        .ignore_output("acc")
        .ignore_output("ph")
        .data_input("rom")
        .control_input("rst");
    let res = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    );
    match res {
        Ok(rep) => {
            let iface = rep.rows[0].iface.clone().unwrap();
            assert!(!iface.contains("obs="), "{iface}");
        }
        // Whether the engine accepts a claim with nothing to observe is a policy of the
        // client rows; either way no `obs` part is invented.
        Err(e) => assert!(e.code().is_some(), "{e}"),
    }
}

/// The second form cites nothing, and a refine claim cites both.
#[test]
fn a_second_form_that_cites_an_invariant_is_refused() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let c = Claim::reset_second_form_of(RESET2, &r).with_inv(INV, "gate/toy/other", &p.zlow);
    let e = prove(&c, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("cites"), "{e}");
}

// ---------------------------------------------------------- the two engines disagree --

/// A predicate that is `inner` in the graph and, in the concrete domain, from the `after`th
/// concrete evaluation on, its negation.
struct ConcreteNot<'a, P: Pred> {
    inner: &'a P,
    calls: Cell<usize>,
    after: usize,
}

impl<P: Pred> Pred for ConcreteNot<'_, P> {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let v = self.inner.eval(d, io);
        if concrete::<D>() {
            let n = self.calls.get();
            self.calls.set(n + 1);
            if n >= self.after {
                return d.not(&v);
            }
        }
        v
    }
}

/// The toy machine whose `step_A` misuses an operation in the concrete domain only, from the
/// `after`th concrete call on.
struct ConcreteFault {
    inner: ToyIsa,
    calls: Cell<usize>,
    after: usize,
}

impl Machine for ConcreteFault {
    fn fields(&self) -> Vec<FieldDef> {
        Machine::fields(&self.inner)
    }
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        let mut v = self.inner.step(d, a, e)?;
        if concrete::<D>() {
            let n = self.calls.get();
            self.calls.set(n + 1);
            if n >= self.after {
                let narrow = d.constant(2, 0);
                v[0] = d.add(&v[0], &narrow);
            }
        }
        Ok(v)
    }
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        self.inner.init(d, a)
    }
    fn ext<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        self.inner.ext(d, k, ins)
    }
    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        self.inner.done(d, k, a, ins)
    }
    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        self.inner.obs(d, k, a, ins)
    }
}

fn outcomes_armed_env(net: &hnl_flat::FlatNetlist, second: bool, range: usize) -> Vec<String> {
    let p = ToyParts::good();
    let yes = Const(true);
    let mut seen = Vec::new();
    for after in 0..range {
        let env = ConcreteNot {
            inner: &yes,
            calls: Cell::new(0),
            after,
        };
        let r = Refinement::new(&p.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &p.phase0)
            .inv(&p.zlow)
            .inv(&p.lat_clear)
            .rst(&p.rst)
            .env("gate/toy/env", &env)
            .observe_memory("addr")
            .observe("acc")
            .ignore_output("ph")
            .data_input("rom")
            .control_input("rst");
        let claim = if second {
            Claim::reset_second_form_of(RESET2, &r)
        } else {
            Claim::refine(REFINE, &r, INV, RESET2)
        };
        let res = prove(&claim, net, &Limits::default());
        seen.push(match res {
            Ok(_) => "ok".to_string(),
            Err(f) => f.to_string(),
        });
    }
    seen
}

/// A constraint the concrete predicates read differently from the graph is caught wherever it
/// first matters: in a witness, in the real obligation's model, or in a control's model. Never
/// a pass that rests on one engine's reading.
#[test]
fn a_constraint_that_the_two_engines_read_differently_is_never_a_pass() {
    let mut seen = Vec::new();
    for second in [false, true] {
        seen.extend(outcomes_armed_env(&toy_cpu(ToyNet::Good), second, 40));
    }
    seen.extend(outcomes_armed_env(&toy_cpu(ToyNet::AddrZero), false, 30));
    let any = |needle: &str| seen.iter().any(|m| m.contains(needle));
    assert!(any("non-vacuity model does not satisfy"), "{seen:#?}");
    assert!(
        any("the solver's counterexample does not replay"),
        "{seen:#?}"
    );
    assert!(
        any("the control is SAT but its model does not replay"),
        "{seen:#?}"
    );
    // Armed late enough, nothing is reached: the proof is the real one.
    assert!(seen.iter().any(|m| m == "ok"), "{seen:#?}");
}

/// A specification function that faults only in the concrete domain: an internal error
/// wherever the replay first runs it, never a pass.
#[test]
fn a_machine_that_faults_only_in_the_concrete_domain_is_an_internal_error() {
    let p = ToyParts::good();
    let mut seen = Vec::new();
    for net in [toy_cpu(ToyNet::Good), toy_cpu(ToyNet::AddrZero)] {
        for after in 0..24 {
            let m = ConcreteFault {
                inner: ToyIsa::good(),
                calls: Cell::new(0),
                after,
            };
            let r = claim_with(&m, &p, toy_abs());
            let res = prove(
                &Claim::refine(REFINE, &r, INV, RESET2),
                &net,
                &Limits::default(),
            );
            match res {
                Ok(_) => seen.push("ok".to_string()),
                Err(Failure::Internal(m)) => seen.push(m),
                // Armed after the point where the replay runs, the result is the real one.
                Err(Failure::Counterexample(_)) => seen.push("counterexample".to_string()),
                Err(other) => panic!("after {after}: {other}"),
            }
        }
    }
    assert!(
        seen.iter()
            .any(|m| m.contains("misused an operation in the concrete domain")),
        "{seen:#?}"
    );
}

//! # A hand-built `TransitionSystem` (VER04y 7.2, slice 6a)
//!
//! The refine driver runs over a [`TransitionSystem`], and a netlist is only one of them. This
//! file builds one that is **not** a netlist: a graph made edge by edge, with its own
//! initial-state predicate, its own sabotage candidates and its own replay engine (a plain
//! Rust simulator that shares no code with the graph). It must come out `checked`, and each
//! way of getting it wrong must come out as a confirmed, replayed counterexample that names
//! the obligation that failed (the shape of a W0818).
//!
//! ## The toy: a saturating counter whose step takes one clock or two
//!
//! ```text
//!   spec machine A    v (2 bits)      step(v, e) = v + e   unless v >= 2 (then v)
//!                     init: v = 0     inv: v /= 3          e = i_1.en
//!                     done_1 = (en = 0)     done_2 = true     K = 2
//!                     obs_1 = 0, obs_2 = 1                    (the phase pin, one bit)
//!
//!   system I          state (v0, v1, ph)    input (en)    output (ph)
//!
//!       ph' = en and not ph          bump = ph and not v1
//!       v0' = v0 xor bump            v1' = v1 or (bump and v0)           o = ph
//!
//!   boundary B(s) = (ph = 0) and (v /= 3)            no Inv: the claim says inv=none
//!   I.init(s)     = (ph = 0) and (v = 0)             there is no reset pin
//! ```
//!
//! The two-clock picture, and the truth table of which clock count the spec selects
//! (VER04y 6.3, `done_2 = true`):
//!
//! ```text
//!   en = 0:  s0 --i1--> s1                 c = 1, B(s1), abs(s1) = step(a, 0) = a
//!   en = 1:  s0 --i1--> s1 --i2--> s2      c = 2, not B(s1) (ph = 1), B(s2), abs(s2) = step(a, 1)
//! ```
//!
//! | `done_1` (`en = 0`) | `done_2` | `c` | on `s_1` | on `s_2` |
//! |---|---|---|---|---|
//! | true | true | 1 | `B(s_1)`, square at `s_1`, `out(s_0) = obs_1` | none |
//! | false | true | 2 | `not B(s_1)`, `out(s_1) = obs_2` | `B(s_2)`, square at `s_2` |
//!
//! Both clock counts are selected (the driver's per-clock witnesses are satisfiable), so the
//! claim is not vacuous. The sabotage list at the bottom of the file is each way to get the
//! toy wrong, and the obligation that must say so.

use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::BitVec;
use coding_adventures_sha256::sha256_hex;
use hnl_aig::Port;
use hw_proof::{
    prove, prove_system, rung_of, rungs, AbsMap, BvDomain, Claim, Code, Control, ControlScope,
    Failure, FieldDef, Form, Limits, Machine, NetlistSystem, Pred, Refinement, Replay, Row,
    RowKind, Rung, Spec, SpecIo, SpecOut, SystemDescription, SystemIdentity, SystemRules,
    Transition, TransitionParts, TransitionSystem,
};

// ----------------------------------------------------------------- the machine --

/// The specification machine. `excluded` is the value its invariant refuses (3 in the good
/// claim; 2 makes the invariant stronger than the boundary can promise, obligation (e)).
struct ToyMachine {
    excluded: u128,
}

impl Machine for ToyMachine {
    fn fields(&self) -> Vec<FieldDef> {
        vec![FieldDef::new("v", 2)]
    }

    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        let v = &a[0];
        let v1 = d.bit(v, 1);
        let zero = d.constant(1, 0);
        let e2 = d.concat(&zero, &e[0]);
        let sum = d.add(v, &e2);
        // Saturating: from 2 (binary 10) the counter stays.
        Ok(vec![d.mux(&v1, v, &sum)])
    }

    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        let zero = d.constant(2, 0);
        Ok(d.eq(&a[0], &zero))
    }

    fn ext<D: BvDomain>(
        &self,
        _: &mut D,
        _: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(vec![ins[0].inputs[0].clone()])
    }

    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        _: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        Ok(if k == 1 {
            d.not(&ins[0].inputs[0])
        } else {
            d.constant(1, 1)
        })
    }

    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        _: &[D::V],
        _: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(vec![d.constant(1, (k - 1) as u128)])
    }

    /// `excluded == 10`: a machine with no invariant at all.
    fn has_inv(&self) -> bool {
        self.excluded != 10
    }

    /// `excluded == 9`: an invariant that is constant true (the boundary implies it).
    fn inv<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        if self.excluded == 9 {
            return Ok(d.constant(1, 1));
        }
        let x = d.constant(2, self.excluded);
        let hit = d.eq(&a[0], &x);
        Ok(d.not(&hit))
    }
}

/// `ph = 0`.
struct Phase0;
impl Pred for Phase0 {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let ph = d.bit(&io.state, 2);
        d.not(&ph)
    }
}

/// `v /= 3`.
struct VOk;
impl Pred for VOk {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let v = d.slice(&io.state, 1, 0);
        let three = d.constant(2, 3);
        let hit = d.eq(&v, &three);
        d.not(&hit)
    }
}

/// A constant true predicate (to state what a system with no reset pin must not state).
struct One;
impl Pred for One {
    fn eval<D: BvDomain>(&self, d: &mut D, _: &SpecIo<D::V>) -> D::V {
        d.constant(1, 1)
    }
}

/// The good claim over `m`, with `k` clocks.
fn refinement<'a>(m: &'a ToyMachine, k: u32, p0: &'a Phase0, vok: &'a VOk) -> Refinement<'a> {
    Refinement::new(m, "toy-source", k)
        .abs(AbsMap::new().field("v", &[0, 1]).control(&[2]))
        .boundary("phase0", p0)
        .boundary("v_ok", vok)
        .observe("ph")
}

// ------------------------------------------------------------------- the system --

/// What is wrong with a toy (or `None`): also the catalogue of its sabotage controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bug {
    None,
    /// The adding clock does nothing: (c).
    NoAdd,
    /// The counter does not saturate: `v = 2` steps to 3, so `v /= 3` is not inductive.
    NoSaturate,
    /// The phase pin never rises: (b') and (d).
    StuckPhase,
    /// The output is the phase inverted: (d).
    WrongOut,
    /// `I.init` lets any `v` start: `A.init` in the init row.
    InitLoose,
    /// `I.init` lets `ph = 1` start: the boundary in the init row.
    InitOffBoundary,
    /// `I.init` is never true: vacuity.
    InitFalse,
    /// The system has no `I.init`.
    NoInit,
    /// One more state bit than the original: not a sabotage of it, a different interface.
    ExtraState,
}

/// How the second engine lies (it must be caught, never trusted and never a panic).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lie {
    None,
    /// A wrong next state on the first clock.
    WrongNext,
    /// Fewer states than clocks.
    Short,
    /// States of the wrong width.
    Narrow,
    /// A wrong output value on the first clock.
    WrongOutput,
    /// Fewer output vectors than clocks.
    ShortOuts,
    /// Output vectors of the wrong width.
    NarrowOuts,
    /// `I.init` answered the wrong way round.
    WrongInit,
}

struct Toy {
    lie: Lie,
    t: Transition,
    bug: Bug,
    with_replay: bool,
    /// The candidate controls it offers (a system may offer none).
    controls: bool,
    identity: SystemIdentity,
}

fn graph(bug: Bug) -> Transition {
    let mut g = Aig::new();
    // Variables: the input first, then the state, in creation order.
    let en = g.input();
    let (v0, v1, ph) = (g.input(), g.input(), g.input());
    let ph_next = if bug == Bug::StuckPhase {
        Edge::FALSE
    } else {
        g.and(!ph, en)
    };
    let bump = if bug == Bug::NoAdd {
        Edge::FALSE
    } else if bug == Bug::NoSaturate {
        ph
    } else {
        g.and(ph, !v1)
    };
    let v0n = g.xor(v0, bump);
    let carry = g.and(bump, v0);
    let v1n = g.or(v1, carry);
    let out = if bug == Bug::WrongOut { !ph } else { ph };
    let extra = (bug == Bug::ExtraState).then(|| g.input());
    let zero_v = g.and(!v0, !v1);
    let init = match bug {
        Bug::InitLoose => Some(!ph),
        Bug::InitOffBoundary => Some(zero_v),
        Bug::InitFalse => Some(Edge::FALSE),
        Bug::NoInit => None,
        _ => Some(g.and(!ph, zero_v)),
    };
    let port = |name: &str, e: Edge| Port {
        name: name.to_string(),
        bits: BitVec { bits: vec![e] },
        clock_bit: None,
    };
    Transition::from_parts(TransitionParts {
        aig: g,
        i: vec![en],
        s: [vec![v0, v1, ph], extra.into_iter().collect()].concat(),
        d: [vec![v0n, v1n, ph_next], extra.into_iter().collect()].concat(),
        o: vec![out],
        input_ports: vec![port("en", en)],
        output_ports: vec![port("ph", out)],
        init,
    })
    .expect("the toy graph is well formed")
}

impl Toy {
    fn with(bug: Bug, with_replay: bool, controls: bool) -> Toy {
        let digest = format!("warrant:{}", sha256_hex(b"toy-saturating-counter"));
        Toy {
            lie: Lie::None,
            t: graph(bug),
            bug,
            with_replay,
            controls,
            identity: SystemIdentity {
                netlist: digest.clone(),
                module: "toy".to_string(),
                module_sha: digest,
            },
        }
    }

    fn new(bug: Bug) -> Toy {
        Toy::with(bug, true, true)
    }

    /// A toy whose second engine lies (and whose controls' copies lie in the same way).
    fn lying(lie: Lie) -> Toy {
        let mut t = Toy::new(Bug::None);
        t.lie = lie;
        t
    }
}

impl TransitionSystem for Toy {
    fn transition(&self) -> &Transition {
        &self.t
    }

    fn identity(&self) -> Result<SystemIdentity, Failure> {
        Ok(self.identity.clone())
    }

    fn rules(&self) -> SystemRules {
        SystemRules {
            requires_reset: false,
        }
    }

    /// Sabotage candidates, in the order they are tried. The first two do not touch what the
    /// `refine` row compares and are survivors there; the third is the first kill. For the
    /// `init` row the order is the same and the first is the first kill.
    fn controls<'s>(&'s self, scope: &ControlScope<'_>) -> Vec<Control<'s>> {
        if !self.controls {
            return Vec::new();
        }
        let order: &[Bug] = match scope.form {
            Form::Init => &[Bug::InitLoose, Bug::InitOffBoundary, Bug::NoAdd],
            Form::InvStep => &[Bug::InitLoose, Bug::NoSaturate],
            _ => &[Bug::InitLoose, Bug::NoAdd, Bug::StuckPhase, Bug::WrongOut],
        };
        let lie = self.lie;
        order
            .iter()
            .map(|&b| Control {
                id: "M-toy".to_string(),
                description: format!("toy {b:?}"),
                reset_network: false,
                make: Box::new(move || {
                    let mut t = Toy::with(b, true, false);
                    t.lie = lie;
                    Ok(Box::new(t) as Box<dyn TransitionSystem>)
                }),
            })
            .collect()
    }

    fn replay(&self) -> Option<&dyn Replay> {
        self.with_replay.then_some(self as &dyn Replay)
    }
}

/// The second engine: the toy written out in plain Rust, sharing nothing with the graph.
impl Replay for Toy {
    fn run(
        &self,
        s: &[bool],
        is: &[Vec<bool>],
    ) -> Result<(Vec<Vec<bool>>, Vec<Vec<bool>>), Failure> {
        let bug = self.bug;
        let (mut v0, mut v1, mut ph) = (s[0], s[1], s[2]);
        let (mut states, mut outs) = (Vec::new(), Vec::new());
        for i in is {
            let en = i[0];
            outs.push(vec![if bug == Bug::WrongOut { !ph } else { ph }]);
            let bump = bug != Bug::NoAdd && ph && (bug == Bug::NoSaturate || !v1);
            let ph_next = bug != Bug::StuckPhase && !ph && en;
            let (n0, n1) = (v0 ^ bump, v1 || (bump && v0));
            (v0, v1, ph) = (n0, n1, ph_next);
            states.push(vec![v0, v1, ph]);
        }
        match self.lie {
            Lie::None | Lie::WrongInit => {}
            Lie::WrongOutput => {
                if let Some(first) = outs.first_mut() {
                    first[0] = !first[0];
                }
            }
            Lie::ShortOuts => {
                outs.pop();
            }
            Lie::NarrowOuts => {
                for o in &mut outs {
                    o.pop();
                }
            }
            Lie::WrongNext => {
                if let Some(first) = states.first_mut() {
                    first[0] = !first[0];
                }
            }
            Lie::Short => {
                states.pop();
            }
            Lie::Narrow => {
                for st in &mut states {
                    st.pop();
                }
            }
        }
        Ok((states, outs))
    }

    fn name(&self) -> &str {
        "the toy's plain-Rust engine"
    }

    fn init(&self, s: &[bool]) -> Result<bool, Failure> {
        let zero_v = !s[0] && !s[1];
        let honest = match self.bug {
            Bug::InitLoose => !s[2],
            Bug::InitOffBoundary => zero_v,
            Bug::InitFalse => false,
            _ => !s[2] && zero_v,
        };
        Ok(honest != (self.lie == Lie::WrongInit))
    }
}

/// `v /= bad`, and `v = 0` when `bad` is `None`.
struct VNot(Option<u128>);
impl Pred for VNot {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let v = d.slice(&io.state, 1, 0);
        let x = d.constant(2, self.0.unwrap_or(0));
        let hit = d.eq(&v, &x);
        match self.0 {
            Some(_) => d.not(&hit),
            None => hit,
        }
    }
}

fn claim<'a>(r: &'a Refinement<'a>) -> Claim<'a> {
    Claim::refine_of_system("gate/toy/acc", r)
}

const INIT: &str = "gate/toy/acc/init";
const REFINE: &str = "gate/toy/acc/refine";

fn finding(r: Result<hw_proof::Report, Failure>, code: Code, needle: &str) {
    match r {
        Err(Failure::Finding { code: c, message }) => {
            assert_eq!(c, code, "{message}");
            assert!(message.contains(needle), "{message:?} lacks {needle:?}");
        }
        other => panic!("expected {code:?} mentioning {needle:?}, got {other:?}"),
    }
}

fn cex(r: Result<hw_proof::Report, Failure>) -> hw_proof::Counterexample {
    match r {
        Err(Failure::Counterexample(c)) => *c,
        other => panic!("expected a counterexample, got {other:?}"),
    }
}

// ---------------------------------------------------------------------- checked --

#[test]
fn the_toy_system_comes_out_checked_with_an_init_row_and_a_refine_row_that_cites_it() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let rep = prove_system(&claim(&r), &Toy::new(Bug::None), &Limits::default()).unwrap();

    let ids: Vec<&str> = rep.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, [INIT, REFINE]);
    let (init, refine) = (&rep.rows[0], &rep.rows[1]);
    assert_eq!(init.kind, Some(RowKind::Init));
    assert_eq!(refine.kind, Some(RowKind::Refine));
    // The refine row rests on the init row, and states no inv or reset claim.
    assert_eq!(refine.cites, [INIT]);
    assert!(init.cites.is_empty());
    assert!(refine.inv.is_none() && refine.reset.is_none());
    // What the rows are about: not a netlist.
    assert!(init.netlist.starts_with("warrant:"));
    assert_eq!(init.netlist, refine.netlist);
    assert_eq!(init.k, None);
    assert_eq!(refine.k, Some(2));
    assert_eq!(init.label, hw_proof::labels::LABEL_INIT_SYSTEM);
    assert_eq!(refine.label, hw_proof::labels::LABEL_REFINE_SYSTEM);
    // Every conjunct had a control that fired: (a), 2 boundary, (b'), (c), (d), (e) and, for
    // init, 2 boundary, A.init, A.inv.
    assert_eq!(refine.conj_controls, Some((7, 7)));
    assert_eq!(init.conj_controls, Some((4, 4)));
    // The rung: checked, alone and with the citation resolved.
    assert_eq!(rung_of(init), Rung::Checked);
    // Read alone, the refine row rests on a row it cannot see: tested.
    assert_eq!(rung_of(refine), Rung::Tested);
    assert_eq!(rungs(&rep.rows), [Rung::Checked, Rung::Checked]);
    // The rows print and carry no forbidden word.
    for row in &rep.rows {
        let text = row.render().unwrap();
        assert!(text.contains(&format!(" kind {}", row.kind.unwrap().as_str())));
        for w in hw_proof::labels::FORBIDDEN_WORDS {
            assert!(!text.to_ascii_lowercase().contains(w), "{text}");
        }
    }
    // The evidence: one entry per row, and the first-kill control that was found. For the
    // `refine` row the first candidate (a sabotage of `I.init`) is a survivor, as the
    // candidate does not touch what the row compares; for `init` it is the first kill.
    assert_eq!(rep.uncommitted.rows.len(), 2);
    assert_eq!(rep.uncommitted.rows[0].survivors.len(), 0);
    assert_eq!(rep.uncommitted.rows[1].survivors.len(), 1);
    assert!(rep.uncommitted.rows[1].control.contains("NoAdd"));
    assert_eq!(refine.control_index, Some(1));
    assert_eq!(init.control_index, Some(0));
}

#[test]
fn the_second_engine_is_optional_and_does_not_change_a_row() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let with = prove_system(&claim(&r), &Toy::new(Bug::None), &Limits::default()).unwrap();
    let without = prove_system(
        &claim(&r),
        &Toy::with(Bug::None, false, true),
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(with.rows, without.rows);
}

#[test]
fn a_netlist_system_through_prove_system_is_the_netlist_path() {
    // The existing netlist path and the generalised entry are one driver: the same rows.
    let net = {
        use hnl_builder::NetlistBuilder;
        let mut b = NetlistBuilder::new("hold");
        let clk = b.input_bit("clk");
        let a = b.input_bit("a");
        let q = b.wire("q");
        let n = b.and(q, a);
        b.dff_into(n, clk, q);
        b.output_sig("o", q);
        hnl_flat::from_netlist(&b.finish().unwrap()).unwrap()
    };
    struct Holder;
    impl Machine for Holder {
        fn fields(&self) -> Vec<FieldDef> {
            vec![FieldDef::new("x", 1)]
        }
        fn step<D: BvDomain>(
            &self,
            d: &mut D,
            a: &[D::V],
            e: &[D::V],
        ) -> Result<Vec<D::V>, String> {
            Ok(vec![d.and(&a[0], &e[0])])
        }
        fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
            let z = d.constant(1, 0);
            Ok(d.eq(&a[0], &z))
        }
        fn ext<D: BvDomain>(
            &self,
            _: &mut D,
            _: usize,
            ins: &[SpecIo<D::V>],
        ) -> Result<Vec<D::V>, String> {
            // `a` is input port 1 (port 0 is the clock).
            Ok(vec![ins[0].inputs[1].clone()])
        }
        fn done<D: BvDomain>(
            &self,
            d: &mut D,
            _: usize,
            _: &[D::V],
            _: &[SpecIo<D::V>],
        ) -> Result<D::V, String> {
            Ok(d.constant(1, 1))
        }
        fn obs<D: BvDomain>(
            &self,
            _: &mut D,
            _: usize,
            _: &[D::V],
            _: &[SpecIo<D::V>],
        ) -> Result<Vec<D::V>, String> {
            Ok(Vec::new())
        }
    }
    let (h, one, rst) = (Holder, One, RstA);
    let r = Refinement::new(&h, "hold", 1)
        .abs(AbsMap::new().field("x", &[0]))
        .boundary("b", &one)
        .inv(&one)
        .rst(&rst)
        .ignore_output("o");
    let c = Claim::refine("gate/h/refine", &r, "gate/h/inv", "gate/h/reset");
    let lim = Limits::default();
    let direct = prove(&c, &net, &lim);
    let sys = NetlistSystem::new(&net).unwrap();
    let general = prove_system(&c, &sys, &lim);
    match (direct, general) {
        (Ok(a), Ok(b)) => {
            assert_eq!(a.rows, b.rows);
            assert_eq!(a.rows[0].label, hw_proof::labels::LABEL_REFINE_NO_OBS);
        }
        (a, b) => panic!("the two entries disagree: {a:?} / {b:?}"),
    }
    // A netlist claim states Rst, cites its two claims and has no init row: over the toy
    // (no reset pin) the same claim is refused, and the toy's claim is refused over a netlist.
    let toy = Toy::new(Bug::None);
    finding(prove_system(&c, &toy, &lim), Code::Hw10, "cites no claim");
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let tr = refinement(&m, 2, &p0, &vok);
    finding(
        prove_system(&claim(&tr), &sys, &lim),
        Code::Hw10,
        "cites an invariant claim",
    );
}

/// `Rst = a` over the input port `a` (only to build a netlist claim in the test above).
struct RstA;
impl Pred for RstA {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let z = d.constant(1, 0);
        d.eq(&io.inputs[1], &z)
    }
}

// --------------------------------------------------------------------- sabotage --

/// The toy's state and the inputs of a counterexample, run on the plain-Rust simulator of a
/// toy with `bug`: the independent confirmation that the model the driver reported is real.
fn run_toy(bug: Bug, c: &hw_proof::Counterexample) -> (Vec<Vec<bool>>, Vec<Vec<bool>>) {
    let is: Vec<Vec<bool>> = c.i.iter().map(|&b| vec![b]).collect();
    Toy::new(bug).run(&c.s, &is).unwrap()
}

#[test]
fn a_sabotaged_toy_is_a_confirmed_counterexample_that_names_the_failing_obligation() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let c = claim(&r);
    let lim = Limits::default();

    // (c): the adding clock does nothing. The model has en = 1 and v < 2, and the simulator
    // agrees that v did not move although the spec's step says it must.
    let x = cex(prove_system(&c, &Toy::new(Bug::NoAdd), &lim));
    assert_eq!(x.claim, REFINE);
    assert!(
        x.groups.iter().any(|g| g.starts_with("(c) abs field v")),
        "{:?}",
        x.groups
    );
    assert_eq!((x.s.len(), x.i.len()), (3, 2));
    let (states, _) = run_toy(Bug::NoAdd, &x);
    let v = |s: &[bool]| u8::from(s[0]) + 2 * u8::from(s[1]);
    assert!(x.i[0], "the instruction takes two clocks");
    assert!(v(&x.s) < 2);
    assert_eq!(v(&states[1]), v(&x.s), "the toy did not add");
    assert_ne!(v(&states[1]), v(&x.s) + 1, "but the spec says it must");

    // (b') and (d): the phase pin never rises, so the mid state looks like a boundary.
    let x = cex(prove_system(&c, &Toy::new(Bug::StuckPhase), &lim));
    assert!(
        x.groups.iter().any(|g| g.starts_with("(b') a mid state")),
        "{:?}",
        x.groups
    );
    let (states, outs) = run_toy(Bug::StuckPhase, &x);
    assert!(!states[0][2], "the replay agrees: ph never rose");
    assert!(x.i[0], "en = 1, so the instruction is a two-clock one");
    assert_eq!(
        outs[1],
        vec![false],
        "and out(s_1).ph = 0 where the spec says 1"
    );

    // (d): the output is the phase inverted.
    let x = cex(prove_system(&c, &Toy::new(Bug::WrongOut), &lim));
    assert!(
        x.groups
            .iter()
            .any(|g| g.starts_with("(d) observed port ph")),
        "{:?}",
        x.groups
    );
    let (_, outs) = run_toy(Bug::WrongOut, &x);
    assert_eq!(outs[0], vec![!x.s[2]]);
}

#[test]
fn a_sabotaged_init_is_found_on_the_init_row_and_the_refine_row_is_never_reported() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let c = claim(&r);
    let lim = Limits::default();

    // A.init(abs(s)) fails: any v may start.
    let x = cex(prove_system(&c, &Toy::new(Bug::InitLoose), &lim));
    assert_eq!(x.claim, INIT);
    assert!(
        x.groups
            .contains(&"init: A.init holds at every initial state".to_string()),
        "{:?}",
        x.groups
    );
    assert!(x.i.len() == 1 && x.s.len() == 3);
    let s = &x.s;
    assert!(!s[2], "I.init holds at the model");
    assert!(s[0] || s[1], "and v /= 0, which A.init refuses");

    // Boundary(phase0) fails: the system may start in the middle of an instruction.
    let x = cex(prove_system(&c, &Toy::new(Bug::InitOffBoundary), &lim));
    assert_eq!(x.claim, INIT);
    assert_eq!(
        x.groups,
        ["init: Boundary conjunct phase0 holds at every initial state"]
    );
    assert!(x.s[2]);
}

#[test]
fn an_invariant_the_boundary_does_not_imply_is_obligation_e() {
    // The spec's own invariant says v /= 2; the boundary only says v /= 3. Obligation (e) is
    // a conclusion about the states the claim starts from, never an assumption, so the claim
    // is refused: the spec's step would be relied on at a state where it has no meaning.
    let (m, p0, vok) = (ToyMachine { excluded: 2 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let x = cex(prove_system(
        &claim(&r),
        &Toy::new(Bug::None),
        &Limits::default(),
    ));
    // (The init row passes: v = 0 starts, and 0 /= 2.)
    assert_eq!(x.claim, REFINE);
    assert_eq!(
        x.groups,
        ["(e) the specification's own invariant A.inv holds"]
    );
    assert_eq!(u8::from(x.s[0]) + 2 * u8::from(x.s[1]), 2);
}

// --------------------------------------------------------------------- refusals --

#[test]
fn a_claim_that_states_what_a_system_with_no_reset_pin_cannot_have_is_refused() {
    let (m, p0, vok, one) = (ToyMachine { excluded: 3 }, Phase0, VOk, One);
    let lim = Limits::default();
    let toy = Toy::new(Bug::None);

    // Rst: there is no reset pin.
    let r = refinement(&m, 2, &p0, &vok).rst(&one);
    finding(
        prove_system(&claim(&r), &toy, &lim),
        Code::Hw10,
        "no reset pin",
    );

    // A constant-true Inv conjunct: no sabotage of the system can make its rows fail, so
    // the rows would be vacuous and the claim is refused.
    let r = refinement(&m, 2, &p0, &vok).inv(&one);
    finding(
        prove_system(&claim(&r), &toy, &lim),
        Code::Hw06,
        "no control",
    );

    // Citations: a netlist claim's inv and reset ids.
    let r = refinement(&m, 2, &p0, &vok);
    let c = Claim::refine("gate/toy/acc", &r, "gate/toy/inv", "gate/toy/reset");
    finding(prove_system(&c, &toy, &lim), Code::Hw10, "cites no claim");

    // The second form of reset belongs to a system with a reset pin.
    let c = Claim::reset_second_form_of("gate/toy/acc", &r);
    finding(prove_system(&c, &toy, &lim), Code::Hw10, "second form");
    // ... and a claim with no refinement attached has nothing to prove.
    let c = Claim::reset_second_form("gate/toy/acc", "src");
    finding(
        prove_system(&c, &toy, &lim),
        Code::Hw10,
        "edges of a refinement",
    );

    // A claim that is not a refine claim at all.
    struct Nop;
    impl Spec for Nop {
        fn eval<D: BvDomain>(&self, _: &mut D, _: &SpecIo<D::V>) -> SpecOut<D::V> {
            SpecOut {
                outputs: Vec::new(),
                next: None,
            }
        }
    }
    let nop = Nop;
    let c = Claim::comb("gate/toy/nop", "nop", &nop);
    finding(prove_system(&c, &toy, &lim), Code::Hw10, "refine claims");
}

#[test]
fn what_a_system_with_no_reset_pin_cannot_state_is_refused() {
    let (m, p0, vok, one) = (ToyMachine { excluded: 3 }, Phase0, VOk, One);
    let lim = Limits::default();
    let toy = Toy::new(Bug::None);
    // (d) is mandatory for every output (VER04y 6.1): no output may be ignored ...
    let r = Refinement::new(&m, "toy-source", 2)
        .abs(AbsMap::new().field("v", &[0, 1]).control(&[2]))
        .boundary("phase0", &p0)
        .boundary("v_ok", &vok)
        .ignore_output("ph");
    finding(prove_system(&claim(&r), &toy, &lim), Code::Hw10, "ignored");
    // ... and the premises are Boundary and Inv only: no Env.
    let r = refinement(&m, 2, &p0, &vok).env("env", &one);
    finding(prove_system(&claim(&r), &toy, &lim), Code::Hw10, "no Env");
    // A claim id so long that the refine row's id (not the init row's) is over the limit.
    let r = refinement(&m, 2, &p0, &vok);
    let long = format!("gate/toy/{}", "a".repeat(241));
    let c = Claim::refine_of_system(&long, &r);
    // (The refusal is HW10 and comes before any row is proved: no solver ran.)
    finding(prove_system(&c, &toy, &lim), Code::Hw10, "256");
    let ok = format!("gate/toy/{}", "a".repeat(30));
    assert!(prove_system(&Claim::refine_of_system(&ok, &r), &toy, &lim).is_ok());
}

#[test]
fn a_second_engine_that_lies_is_caught_and_never_trusted() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let lim = Limits::default();
    // Every lie ends in a refusal: never Ok and never a panic. A lie about the state or the
    // output of a clock is met first by a control's model replay, which then differs from the
    // graph, or by the driver's own cross-check; both are a disagreement, whichever of the two
    // engines' answers is read first.
    for lie in [Lie::WrongNext, Lie::WrongOutput, Lie::WrongInit] {
        let e = prove_system(&claim(&r), &Toy::lying(lie), &lim).unwrap_err();
        match &e {
            Failure::Disagreement { code, message } => {
                // The kind is new; the code and the words are what they were.
                assert_eq!(e.code(), *code);
                let want = code.map_or("internal error".to_string(), |c| c.to_string());
                assert_eq!(e.to_string(), format!("{want}: {message}"));
            }
            other => panic!("not a disagreement: {other}"),
        }
    }
    // Too few states or outputs, or ones of the wrong width: an internal error, not a panic.
    for lie in [Lie::Short, Lie::Narrow, Lie::ShortOuts, Lie::NarrowOuts] {
        let e = prove_system(&claim(&r), &Toy::lying(lie), &lim).unwrap_err();
        assert!(
            matches!(&e, Failure::Internal(m) if m.contains("wrong shape")),
            "{e}"
        );
    }
}

#[test]
fn a_machine_invariant_has_a_digest_in_the_row_and_only_then() {
    let (p0, vok) = (Phase0, VOk);
    let lim = Limits::default();
    let ainv = |excluded: u128| -> (Option<String>, Option<String>, String) {
        let m = ToyMachine { excluded };
        let r = refinement(&m, 2, &p0, &vok);
        let rep = prove_system(&claim(&r), &Toy::new(Bug::None), &lim).unwrap();
        let part = |row: &Row, n: &str| {
            row.iface
                .as_ref()
                .and_then(|i| {
                    i.split(',')
                        .find_map(|p| p.strip_prefix(n)?.strip_prefix('='))
                })
                .map(str::to_string)
        };
        // I.init has a digest on the init row only.
        assert!(part(&rep.rows[0], "iinit").is_some());
        assert!(part(&rep.rows[1], "iinit").is_none());
        for row in &rep.rows {
            row.render().unwrap();
        }
        (
            part(&rep.rows[0], "ainv"),
            part(&rep.rows[0], "mach"),
            rep.rows[1].spec.clone(),
        )
    };
    let (a3, m3, _) = ainv(3);
    let (a9, m9, _) = ainv(9);
    let (a10, m10, _) = ainv(10);
    // Two machines that differ only in A.inv now differ in the row; one without says nothing.
    assert!(a3.is_some() && a9.is_some() && a3 != a9);
    assert_eq!(m3, m9);
    assert_eq!(m3, m10);
    assert!(a10.is_none());
}

#[test]
fn a_vacuous_claim_is_reported_before_any_refutation() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let lim = Limits::default();

    // K = 3: the third clock count is never selected (done_2 is constant true): HW07, the
    // W0820 of the Warrant claim. A netlist claim keeps accepting a larger K (tests/refine.rs).
    let r = refinement(&m, 3, &p0, &vok);
    finding(
        prove_system(&claim(&r), &Toy::new(Bug::None), &lim),
        Code::Hw07,
        "clock count 3 is never selected",
    );

    // I.init is unsatisfiable: no initial state, so the init row would hold vacuously.
    let r = refinement(&m, 2, &p0, &vok);
    finding(
        prove_system(&claim(&r), &Toy::new(Bug::InitFalse), &lim),
        Code::Hw07,
        "I.init is unsatisfiable",
    );
}

#[test]
fn a_system_without_what_a_row_needs_is_refused() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let c = claim(&r);
    let lim = Limits::default();

    // No I.init: the init row has nothing to be about.
    finding(
        prove_system(&c, &Toy::new(Bug::NoInit), &lim),
        Code::Hw10,
        "initial-state predicate",
    );

    // No controls: a row nobody could sabotage is not evidence (VER18 7).
    finding(
        prove_system(&c, &Toy::with(Bug::None, true, false), &lim),
        Code::Hw06,
        "no control",
    );

    // An identity that is not a digest.
    struct BadId(Toy);
    impl TransitionSystem for BadId {
        fn transition(&self) -> &Transition {
            self.0.transition()
        }
        fn identity(&self) -> Result<SystemIdentity, Failure> {
            Ok(SystemIdentity {
                netlist: "toy".to_string(),
                module: "toy".to_string(),
                module_sha: "toy".to_string(),
            })
        }
        fn rules(&self) -> SystemRules {
            self.0.rules()
        }
        fn controls<'s>(&'s self, s: &ControlScope<'_>) -> Vec<Control<'s>> {
            self.0.controls(s)
        }
    }
    // The driver judges the identity up front, not when the first row is printed.
    finding(
        prove_system(&c, &BadId(Toy::new(Bug::None)), &lim),
        Code::Hw10,
        "netlist digest",
    );

    // A control that changes the interface is an engine fault, not a candidate left out.
    struct Rogue(Toy);
    impl TransitionSystem for Rogue {
        fn transition(&self) -> &Transition {
            self.0.transition()
        }
        fn identity(&self) -> Result<SystemIdentity, Failure> {
            self.0.identity()
        }
        fn rules(&self) -> SystemRules {
            self.0.rules()
        }
        fn controls<'s>(&'s self, _: &ControlScope<'_>) -> Vec<Control<'s>> {
            vec![Control {
                id: "M-toy".to_string(),
                description: "toy ExtraState".to_string(),
                reset_network: false,
                make: Box::new(|| {
                    Ok(Box::new(Toy::new(Bug::ExtraState)) as Box<dyn TransitionSystem>)
                }),
            }]
        }
    }
    let e = prove_system(&c, &Rogue(Toy::new(Bug::None)), &lim).unwrap_err();
    assert!(
        matches!(&e, Failure::Internal(m) if m.contains("changed the interface")),
        "{e}"
    );

    // The solve budget is refused before the first solve.
    let tight = Limits {
        max_refine_solves: 3,
        ..Limits::default()
    };
    let e = prove_system(&c, &Toy::new(Bug::None), &tight).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
}

// -------------------------------------------------------------- the transition --

/// Every shape `Transition::from_parts` refuses: a graph the driver would misread.
#[test]
fn a_transition_that_is_not_well_formed_is_refused() {
    fn parts() -> TransitionParts {
        let mut g = Aig::new();
        let (i, s) = (g.input(), g.input());
        let port = Port {
            name: "i".to_string(),
            bits: BitVec { bits: vec![i] },
            clock_bit: None,
        };
        TransitionParts {
            aig: g,
            i: vec![i],
            s: vec![s],
            d: vec![s],
            o: vec![s],
            input_ports: vec![port.clone()],
            output_ports: vec![Port {
                name: "o".to_string(),
                bits: BitVec { bits: vec![s] },
                clock_bit: None,
            }],
            init: None,
        }
    }
    assert!(Transition::from_parts(parts()).is_ok());
    let refused = |what: &str, f: &dyn Fn(&mut TransitionParts)| {
        let mut p = parts();
        f(&mut p);
        match Transition::from_parts(p) {
            Err(Failure::Finding {
                code: Code::Hw10, ..
            }) => {}
            other => panic!("{what}: expected HW10, got {:?}", other.err()),
        }
    };
    refused("an extra variable", &|p| {
        p.aig.input();
    });
    refused("inputs and state swapped", &|p| p.i = vec![p.s[0]]);
    refused("a missing next-state edge", &|p| p.d.clear());
    refused("an output edge too many", &|p| p.o.push(Edge::FALSE));
    refused("a next-state edge off the graph", &|p| {
        let mut other = Aig::new();
        let (a, b) = (other.input(), other.input());
        let c = other.and(a, b);
        p.d = vec![c];
    });
    refused("a port that is not the input edge", &|p| {
        p.input_ports[0].bits = BitVec {
            bits: vec![Edge::FALSE],
        }
    });
    refused("I.init reading an input", &|p| p.init = Some(p.i[0]));
    refused("two outputs with one name", &|p| {
        let q = p.output_ports[0].clone();
        p.output_ports.push(q);
        p.o.push(p.s[0]);
    });
    refused("two inputs with one name", &|p| {
        let q = p.input_ports[0].clone();
        p.input_ports.push(q);
    });
    refused("an input and an output with one name", &|p| {
        p.output_ports[0].name = "i".to_string()
    });
    refused("an output port that is not its slice of o", &|p| {
        p.output_ports[0].bits = BitVec {
            bits: vec![!p.s[0]],
        }
    });
    // I.init reading the state is what it is for.
    let mut p = parts();
    p.init = Some(p.s[0]);
    let t = Transition::from_parts(p).unwrap();
    assert!(t.init_edge().is_some());
}

// ------------------------------------------------------------------------- rows --

#[test]
fn a_row_that_misstates_its_citation_does_not_pass_the_audit() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let rep = prove_system(&claim(&r), &Toy::new(Bug::None), &Limits::default()).unwrap();
    let rows: Vec<Row> = rep.rows.clone();
    assert_eq!(rungs(&rows), [Rung::Checked, Rung::Checked]);

    // The refine row cites a row that is not its sibling.
    let mut bad = rows.clone();
    bad[1].cites = vec!["gate/toy/other/init".to_string()];
    assert!(bad[1].render().is_err());
    assert_eq!(rungs(&bad)[1], Rung::Tested);

    // The init row is gone: the citation does not resolve.
    assert_eq!(rungs(&rows[1..])[0], Rung::Tested);

    // The cited row is not an init row.
    let mut bad = rows.clone();
    bad[0].kind = Some(RowKind::Refine);
    assert_eq!(rungs(&bad)[1], Rung::Tested);

    // The cited row is about another claim: another abs, or another iface part.
    let mut bad = rows.clone();
    bad[0].abs = Some(sha256_hex(b"another map"));
    assert_eq!(rungs(&bad)[1], Rung::Tested);
    for part in ["boundary", "bonly", "inv", "abs", "init", "mach", "ainv"] {
        let mut bad = rows.clone();
        let i = bad[0].iface.take().unwrap();
        let h = sha256_hex(part.as_bytes());
        bad[0].iface = Some(
            i.split(',')
                .map(|p| match p.split_once('=') {
                    Some((n, _)) if n == part => format!("{n}={h}"),
                    _ => p.to_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
        );
        assert_eq!(rungs(&bad)[1], Rung::Tested, "{part}");
    }

    // The cited row is about another system.
    let mut bad = rows.clone();
    bad[0].module_sha = format!("warrant:{}", sha256_hex(b"another"));
    assert_eq!(rungs(&bad)[1], Rung::Tested);

    // An init row with a k, or one that cites, is not an init row.
    let mut bad = rows[0].clone();
    bad.k = Some(1);
    assert!(bad.render().is_err());
    let mut bad = rows[0].clone();
    bad.cites = vec![REFINE.to_string()];
    assert!(bad.render().is_err());

    // The row-level mirror of what a system claim may not state: an Env, an ignored output.
    let mut bad = rows[1].clone();
    bad.env = Some("env".to_string());
    assert!(bad.render().is_err());
    assert_eq!(rungs(&[rows[0].clone(), bad])[1], Rung::Tested);
    let with_iface = |f: &dyn Fn(&str) -> String| {
        let mut bad = rows[1].clone();
        bad.iface = Some(f(bad.iface.as_deref().unwrap()));
        assert!(bad.render().is_err());
        assert_eq!(rungs(&[rows[0].clone(), bad])[1], Rung::Tested);
    };
    with_iface(&|i| format!("{i},env={}", sha256_hex(b"e")));
    with_iface(&|i| i.replace("ignored=,", "ignored=ph,"));
    // iinit is the init row's, and the init row has it.
    let mut bad = rows[1].clone();
    bad.iface = Some(format!(
        "{},iinit={}",
        bad.iface.as_deref().unwrap(),
        sha256_hex(b"i")
    ));
    assert!(bad.render().is_err());
    let mut bad = rows[0].clone();
    let i = bad.iface.take().unwrap();
    bad.iface = Some(
        i.split(',')
            .filter(|p| !p.starts_with("iinit="))
            .collect::<Vec<_>>()
            .join(","),
    );
    assert!(bad.render().is_err());

    // A system label on a row of another kind is refused (no spoofing through the other arms).
    let sys_label = hw_proof::labels::LABEL_REFINE_SYSTEM.to_string();
    let init_label = hw_proof::labels::LABEL_INIT_SYSTEM.to_string();
    for kind in [
        None,
        Some(RowKind::Reset),
        Some(RowKind::ResetSecondForm),
        Some(RowKind::InvariantBase),
        Some(RowKind::InvariantStep),
        Some(RowKind::Bmc),
        Some(RowKind::StepEquiv),
        Some(RowKind::Refine),
    ] {
        for label in [&sys_label, &init_label] {
            for base in [&rows[0], &rows[1]] {
                let mut bad = base.clone();
                bad.kind = kind;
                bad.label = label.clone();
                // (A refine row with the refine label is the one legitimate case.)
                let legit =
                    kind == Some(RowKind::Refine) && *label == sys_label && base.id == REFINE;
                if !legit {
                    assert!(bad.render().is_err(), "{kind:?} {label}");
                }
            }
        }
    }
    // A netlist id on a system row: a forged row for a netlist (which always has a reset pin).
    for row in &rows[..2] {
        let mut bad = row.clone();
        bad.netlist = format!("hnlf-sha256:{}", sha256_hex(b"n"));
        bad.module_sha = bad.netlist.clone();
        assert!(bad.render().is_err());
    }
    // ... and the audit behind `rungs` refuses the same forgery, not only `render`: a pair of
    // hand-built system rows that both name one `hnlf-sha256:` netlist (consistent with each
    // other in every bound field) ranks Tested, never Checked.
    let netlist = format!("hnlf-sha256:{}", sha256_hex(b"n"));
    let forged: Vec<Row> = rows[..2]
        .iter()
        .map(|row| {
            let mut bad = row.clone();
            bad.netlist = netlist.clone();
            bad.module_sha = netlist.clone();
            bad
        })
        .collect();
    assert_eq!(rungs(&forged), [Rung::Tested, Rung::Tested]);

    // The labels belong to their kinds.
    let mut bad = rows[0].clone();
    bad.label = hw_proof::labels::LABEL_REFINE_SYSTEM.to_string();
    assert!(bad.render().is_err());
    let mut bad = rows[1].clone();
    bad.label = hw_proof::labels::LABEL_INIT_SYSTEM.to_string();
    assert!(bad.render().is_err());

    // A row of a system is not a basis for an ISA-equivalence claim (it is no netlist row).
    assert!(!rows[1].supports_isa_equivalence(&["a"], &["b"], &["c"]));
}

#[test]
fn a_system_with_no_reset_pin_may_not_be_a_netlist_by_identity() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let mut toy = Toy::new(Bug::None);
    toy.identity.netlist = format!("hnlf-sha256:{}", sha256_hex(b"n"));
    toy.identity.module_sha = toy.identity.netlist.clone();
    finding(
        prove_system(&claim(&r), &toy, &Limits::default()),
        Code::Hw10,
        "warrant:",
    );
}

#[test]
fn a_replay_engine_that_names_nothing_gets_the_default_name() {
    struct Bare;
    impl Replay for Bare {
        fn run(
            &self,
            _: &[bool],
            _: &[Vec<bool>],
        ) -> Result<(Vec<Vec<bool>>, Vec<Vec<bool>>), Failure> {
            Ok((Vec::new(), Vec::new()))
        }
        fn init(&self, _: &[bool]) -> Result<bool, Failure> {
            Ok(true)
        }
    }
    assert_eq!(Bare.name(), "the system's own replay engine");
    assert!(Bare.run(&[], &[]).is_ok() && Bare.init(&[]).unwrap());
    assert_eq!(
        Toy::new(Bug::None).replay().unwrap().name(),
        "the toy's plain-Rust engine"
    );
}

// ---------------------------------------------------------------- invariant rows --

const BASE: &str = "gate/toy/acc/inv/base";
const STEP: &str = "gate/toy/acc/inv/step";

/// The toy, described as a system built from a document of machines (VER04y 7.1).
struct Described(Toy, SystemDescription);

impl Described {
    fn new(shared: &[&str]) -> Described {
        Described(
            Toy::new(Bug::None),
            SystemDescription {
                impl_machine: "ToyImpl".to_string(),
                spec_machine: "ToySpec".to_string(),
                layout: sha256_hex(b"layout"),
                shared: shared.iter().map(|s| s.to_string()).collect(),
            },
        )
    }
}

impl TransitionSystem for Described {
    fn transition(&self) -> &Transition {
        self.0.transition()
    }
    fn identity(&self) -> Result<SystemIdentity, Failure> {
        self.0.identity()
    }
    fn rules(&self) -> SystemRules {
        self.0.rules()
    }
    fn controls<'s>(&'s self, scope: &ControlScope<'_>) -> Vec<Control<'s>> {
        self.0.controls(scope)
    }
    fn replay(&self) -> Option<&dyn Replay> {
        self.0.replay()
    }
    fn description(&self) -> Option<SystemDescription> {
        Some(self.1.clone())
    }
}

#[test]
fn a_system_claim_with_an_invariant_proves_base_and_step_and_cites_them() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let inv = VNot(Some(3));
    let r = refinement(&m, 2, &p0, &vok).inv(&inv);
    let rep = prove_system(&claim(&r), &Toy::new(Bug::None), &Limits::default()).unwrap();
    let ids: Vec<&str> = rep.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, [BASE, STEP, INIT, REFINE]);
    assert_eq!(rungs(&rep.rows), [Rung::Checked; 4]);
    assert_eq!(rep.rows[3].cites, [INIT, BASE, STEP]);
    assert_eq!(rep.rows[0].kind, Some(RowKind::InvariantBase));
    assert_eq!(rep.rows[1].kind, Some(RowKind::InvariantStep));
    for row in &rep.rows {
        let line = row.render().unwrap();
        assert!(!line.contains("inv=none"), "{line}");
    }
    assert_eq!(rep.rows[0].label, hw_proof::labels::LABEL_INDUCTION_SYSTEM);

    // Without the cited rows, or with one about another claim, the refine row is only tested.
    assert_eq!(rungs(&rep.rows[2..]), [Rung::Checked, Rung::Tested]);
    let mut bad = rep.rows.clone();
    bad[0].abs = Some(sha256_hex(b"another map"));
    assert_eq!(rungs(&bad)[3], Rung::Tested);
    let mut bad = rep.rows.clone();
    bad[1].kind = Some(RowKind::InvariantBase);
    assert_eq!(rungs(&bad)[3], Rung::Tested);
    let mut bad = rep.rows[3].clone();
    bad.cites = vec![INIT.to_string()];
    assert!(bad.render().is_err(), "an invariant must be cited");
    // An invariant row's iface has no `iinit` and no `K` but 1, and the parts of a system
    // belong to no other row.
    let mut bad = rep.rows[0].clone();
    bad.iface = Some(format!(
        "{},iinit={}",
        bad.iface.as_deref().unwrap(),
        sha256_hex(b"i")
    ));
    assert!(bad.render().is_err());
    let mut bad = rep.rows[0].clone();
    bad.iface = Some(bad.iface.unwrap().replacen("K=1,", "K=2,", 1));
    assert!(bad.render().is_err());
    let mut bad = rep.rows[2].clone();
    bad.kind = None;
    bad.label = hw_proof::labels::LABEL_SAT_DRAT.to_string();
    assert!(bad.render().is_err());
    // The system induction label is for system invariant rows only.
    let mut bad = rep.rows[2].clone();
    bad.label = hw_proof::labels::LABEL_INDUCTION_SYSTEM.to_string();
    assert!(bad.render().is_err());
    let mut bad = rep.rows[0].clone();
    bad.label = hw_proof::labels::LABEL_INDUCTION.to_string();
    assert!(bad.render().is_err());
}

#[test]
fn a_false_or_non_inductive_invariant_is_a_counterexample_on_its_own_row() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let lim = Limits::default();
    // `v = 0` holds at every initial state and is not kept by the adding clock.
    let inv = VNot(None);
    let r = refinement(&m, 2, &p0, &vok).inv(&inv);
    let x = cex(prove_system(&claim(&r), &Toy::new(Bug::None), &lim));
    assert_eq!(x.claim, STEP);
    assert_eq!(x.groups, ["inv/step: Inv conjunct 0 is kept by one clock"]);
    // `v /= 0` is false at the initial state.
    let inv = VNot(Some(0));
    let r = refinement(&m, 2, &p0, &vok).inv(&inv);
    let got = prove_system(&claim(&r), &Toy::new(Bug::None), &lim);
    // (`v = 1` satisfies every premise of `init`, so vacuity passes and the row is refuted.)
    let x = cex(got);
    assert_eq!(x.claim, BASE);
    assert_eq!(
        x.groups,
        ["inv/base: Inv conjunct 0 holds at every initial state"]
    );
}

#[test]
fn a_described_system_carries_the_warrant_labels_and_iface_parts() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let r = refinement(&m, 2, &p0, &vok);
    let lim = Limits::default();
    for shared in [&[][..], &["alu_add", "carry"][..]] {
        let rep = prove_system(&claim(&r), &Described::new(shared), &lim).unwrap();
        assert_eq!(rungs(&rep.rows), [Rung::Checked, Rung::Checked]);
        let row = &rep.rows[1];
        assert_eq!(row.label, hw_proof::labels::label_warrant(true, shared));
        let iface = row.iface.as_deref().unwrap();
        let tail = if shared.is_empty() {
            "shared=none"
        } else {
            "shared=alu_add+carry"
        };
        assert!(
            iface.contains("impl=ToyImpl,spec=ToySpec,layout="),
            "{iface}"
        );
        assert!(iface.contains("inv=none"), "{iface}");
        assert!(iface.ends_with(tail), "{iface}");
        row.render().unwrap();
        // The label is bound to the iface: it may not drop or add the shared sentence.
        let mut bad = row.clone();
        bad.label = if shared.is_empty() {
            hw_proof::labels::label_warrant(true, &["x"])
        } else {
            hw_proof::labels::LABEL_WARRANT_OBSERVED.to_string()
        };
        assert!(bad.render().is_err());
        let mut bad = row.clone();
        bad.label = hw_proof::labels::LABEL_REFINE_SYSTEM.to_string();
        assert!(bad.render().is_err());
    }
    // Names that are not identifiers cannot enter a row.
    for bad in [&["b", "a"][..], &["a-b"][..], &["a,b"][..]] {
        let e = prove_system(&claim(&r), &Described::new(bad), &lim).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    }
    let mut d = Described::new(&[]);
    d.1.layout = "short".to_string();
    let e = prove_system(&claim(&r), &d, &lim).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

#[test]
fn the_warrant_labels_are_exactly_the_two_and_their_shared_forms() {
    use hw_proof::labels::*;
    assert!(is_warrant_label(LABEL_WARRANT_OBSERVED));
    assert!(is_warrant_label(LABEL_WARRANT_NO_OUT));
    assert_eq!(label_warrant::<&str>(false, &[]), LABEL_WARRANT_NO_OUT);
    assert!(is_warrant_label(&label_warrant(false, &["a", "b"])));
    for bad in [
        format!("{LABEL_WARRANT_NO_OUT} and more"),
        label_warrant(true, &["a b"]),
        label_warrant(true, &[""]),
        String::new(),
    ] {
        assert!(!is_warrant_label(&bad), "{bad}");
    }
    for l in [
        LABEL_WARRANT_OBSERVED,
        LABEL_WARRANT_NO_OUT,
        LABEL_INDUCTION_SYSTEM,
        &label_warrant(true, &["a"]),
    ] {
        assert_eq!(forbidden_word_in(l), None, "{l}");
    }
}

/// Two audit checks of system rows that no other check stands in front of: the message says
/// which one refused.
#[test]
fn an_init_row_and_an_invariant_row_are_refused_for_what_is_theirs_alone() {
    let (m, p0, vok) = (ToyMachine { excluded: 3 }, Phase0, VOk);
    let inv = VNot(Some(3));
    let r = refinement(&m, 2, &p0, &vok).inv(&inv);
    let rep = prove_system(&claim(&r), &Toy::new(Bug::None), &Limits::default()).unwrap();
    let refused = |row: &Row, needle: &str| {
        let e = row.render().unwrap_err().to_string();
        assert!(e.contains(needle), "{e}");
    };

    // An init row under another exact label (one no earlier check refuses).
    let mut bad = rep.rows[2].clone();
    bad.label = hw_proof::labels::LABEL_SAT_DRAT.to_string();
    refused(&bad, "the init label belongs to an init row");

    // An invariant row (base and step) carrying the group of parts only a refine row has,
    // where the iface grammar allows that group: after `mach` and `ainv`.
    let refine = rep.rows[3].iface.as_deref().unwrap();
    let group: Vec<&str> = refine
        .split(',')
        .skip_while(|p| !p.starts_with("ext="))
        .scan(false, |done, p| {
            let keep = !*done;
            *done |= p.starts_with("mem=");
            keep.then_some(p)
        })
        .collect();
    assert!(group.len() >= 8, "{group:?}");
    for row in &rep.rows[..2] {
        let iface = row.iface.as_deref().unwrap();
        let mut bad = row.clone();
        bad.iface = Some(format!("{iface},{}", group.join(",")));
        refused(&bad, "without its ext, done, obs and mem parts");
    }
}

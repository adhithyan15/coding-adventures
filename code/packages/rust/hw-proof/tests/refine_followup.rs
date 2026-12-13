//! Follow-ups of the slice-3 re-review, one test per finding.

mod common;
use common::toy::*;
use common::*;
use hnl_builder::NetlistBuilder;
use hw_proof::labels::CollapseReason;
use hw_proof::receipt::Collapsed;
use hw_proof::{
    prove, AbsMap, BvDomain, Claim, FieldDef, Limits, Machine, Pred, Refinement, SpecIo,
};

struct True;
impl Pred for True {
    fn eval<D: BvDomain>(&self, d: &mut D, _io: &SpecIo<D::V>) -> D::V {
        d.constant(1, 1)
    }
}

/// `x <- x & in`, observed through the output `o = x`: the specification is built from the
/// same recipe as the netlist, so the miter folds.
struct Same;
impl Machine for Same {
    fn fields(&self) -> Vec<FieldDef> {
        vec![FieldDef::new("x", 1)]
    }
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        Ok(vec![d.and(&a[0], &e[0])])
    }
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        Ok(d.not(&a[0]))
    }
    fn ext<D: BvDomain>(
        &self,
        _d: &mut D,
        _k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(vec![ins[0].inputs[2].clone()])
    }
    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        _k: usize,
        _a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        Ok(d.constant(1, 1))
    }
    fn obs<D: BvDomain>(
        &self,
        _d: &mut D,
        _k: usize,
        a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(vec![a[0].clone()])
    }
}

fn tiny() -> hnl_flat::FlatNetlist {
    let mut b = NetlistBuilder::new("tiny");
    let clk = b.input_bit("clk");
    let _rst = b.input_bit("rst");
    let inp = b.input_bit("in");
    let q = b.wire("q");
    let nx = b.and(q, inp);
    b.dff_into(nx, clk, q);
    b.output_sig("o", q);
    flat(b.finish().unwrap())
}

/// N1: a refine obligation whose `Bad` folds to the constant false is labelled as folded
/// (VER18 6.6), and a folded row is no basis for an ISA-equivalence argument.
#[test]
fn a_refine_bad_that_folds_is_labelled_constant_fold() {
    let net = tiny();
    let (t, rstp, m) = (True, RstInput, Same);
    let r = Refinement::new(&m, "same", 1)
        .abs(AbsMap::new().field("x", &[0]))
        .boundary("t", &t)
        .inv(&t)
        .rst(&rstp)
        .observe_memory("o")
        .data_input("in")
        .reset_input("rst");
    let claim = Claim::refine("gate/t/refine", &r, "gate/t/inv", "gate/t/reset2");
    let rep = prove(&claim, &net, &Limits::default()).expect("the claim holds");
    let row = &rep.rows[0];
    assert_eq!(
        row.collapsed,
        Collapsed::Reason(CollapseReason::ConstantFold),
        "{row:?}"
    );
    // (A standalone `prove` row cites nothing, so it is no basis whatever its collapse; the
    // ConstantFold arm of `supports_isa_equivalence` is tested on a cited row in
    // `refine_review::a_constant_folded_refine_row_is_never_an_isa_basis`.)
    assert!(!row.supports_isa_equivalence(&["o"], &["in"], &["rst"]));
}

/// The toy (a real design) does not fold.
#[test]
fn the_toy_refine_row_does_not_fold() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let rep = prove(
        &Claim::refine("gate/toy/refine", &r, "gate/toy/inv", "gate/toy/reset2"),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert!(!matches!(
        rep.rows[0].collapsed,
        Collapsed::Reason(CollapseReason::ConstantFold)
    ));
}

// ------------------------------------------------------------ the control kind (2) --

/// `!(state[0] & state[1])`.
struct NotBoth;
impl Pred for NotBoth {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let a = d.bit(&io.state, 0);
        let b = d.bit(&io.state, 1);
        let both = d.and(&a, &b);
        d.not(&both)
    }
}

/// Two fields `x0`, `x1`; `Init_A = !(x0 & x1)`.
struct Pair;
impl Machine for Pair {
    fn fields(&self) -> Vec<FieldDef> {
        vec![FieldDef::new("x0", 1), FieldDef::new("x1", 1)]
    }
    fn step<D: BvDomain>(&self, _d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        Ok(vec![e[0].clone(), a[0].clone()])
    }
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        let both = d.and(&a[0], &a[1]);
        Ok(d.not(&both))
    }
    fn ext<D: BvDomain>(
        &self,
        _d: &mut D,
        _k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(vec![ins[0].inputs[2].clone()])
    }
    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        _k: usize,
        _a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        Ok(d.constant(1, 1))
    }
    fn obs<D: BvDomain>(
        &self,
        _d: &mut D,
        _k: usize,
        _a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(Vec::new())
    }
}

/// Two flops that both reset to 0: after the reset clock `!(x0 & x1)` holds even if ONE flop
/// resets to the wrong value, so no single flop edit moves the second form. Only the edit of
/// the whole reset network does, and the row says so.
#[test]
fn a_second_form_whose_first_kill_is_the_reset_network_says_so() {
    use hw_proof::receipt::ControlKind;
    let mut b = NetlistBuilder::new("pair");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let inp = b.input_bit("in");
    let q0 = b.wire("q0");
    let q1 = b.wire("q1");
    b.dff_r_into(inp, clk, rst, q0);
    b.dff_r_into(q0, clk, rst, q1);
    b.output_sig("o", q1);
    let net = flat(b.finish().unwrap());
    let (m, rstp, t) = (Pair, RstInput, NotBoth);
    let r = Refinement::new(&m, "pair", 1)
        .abs(AbsMap::new().field("x0", &[0]).field("x1", &[1]))
        .boundary("t", &True)
        .inv(&t)
        .rst(&rstp)
        .ignore_output("o");
    let rep = prove(
        &Claim::reset_second_form_of("gate/p/reset2", &r),
        &net,
        &Limits::default(),
    )
    .expect("the second form holds");
    assert_eq!(rep.rows[0].control, ControlKind::SatResetNetwork);
    assert!(rep.uncommitted.control.contains("ResetNetwork"));
}

// ------------------------------------------------------- the cone of Bad (S7, 3) --

/// `x <- x & in` with `o = x`, built so that cells that are NOT in the cone of `Bad` come
/// first in catalogue order (cells are ordered by the name of their output wire, so among cells of one kind by creation): `dbg` (an ignored output) and the next-state logic of a
/// don't-care flop `a_dq` (bit 0; `q` is bit 1).
fn cone_design(dbg: bool, dq: bool) -> hnl_flat::FlatNetlist {
    let mut b = NetlistBuilder::new("cone");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let inp = b.input_bit("in");
    let q = b.wire("q");
    if dq {
        let dqq = b.wire("a_dq");
        let nd = b.and(dqq, inp);
        b.dff_into(nd, clk, dqq);
    }
    if dbg {
        let noise = b.and(inp, rst);
        b.output_sig("dbg", noise);
    }
    let nx = b.and(q, inp);
    b.dff_into(nx, clk, q);
    b.output_sig("o", q);
    flat(b.finish().unwrap())
}

fn cone_run(dbg: bool, dq: bool) -> hw_proof::Report {
    let net = cone_design(dbg, dq);
    let (t, rstp, m) = (True, RstInput, Same);
    let (bit, abs) = if dq {
        (1, AbsMap::new().field("x", &[1]).dont_care(&[0]))
    } else {
        (0, AbsMap::new().field("x", &[0]))
    };
    let _ = bit;
    let mut r = Refinement::new(&m, "same", 1)
        .abs(abs)
        .boundary("t", &t)
        .inv(&t)
        .rst(&rstp)
        .observe_memory("o")
        .data_input("in")
        .reset_input("rst");
    if dbg {
        r = r.ignore_output("dbg");
    }
    let claim = Claim::refine("gate/t/refine", &r, "gate/t/inv", "gate/t/reset2");
    prove(&claim, &net, &Limits::default()).expect("the claim holds")
}

/// A cell that only drives an ignored output sorts first in the catalogue; the first kill
/// must still be the first cell of the cone of `Bad`, with no survivor before it.
#[test]
fn a_cell_that_only_drives_an_ignored_output_is_not_a_candidate() {
    let rep = cone_run(true, false);
    assert!(
        rep.uncommitted.survivors.is_empty(),
        "{:?}",
        rep.uncommitted
    );
    assert_eq!(rep.rows[0].control_index, Some(0));
}

/// The next-state logic of a don't-care flop is not in the cone of `Bad` either.
#[test]
fn the_next_state_logic_of_a_dont_care_flop_is_not_a_candidate() {
    let rep = cone_run(false, true);
    assert!(
        rep.uncommitted.survivors.is_empty(),
        "{:?}",
        rep.uncommitted
    );
    assert_eq!(rep.rows[0].control_index, Some(0));
}

// --------------------------------------------- the control builds are the same (N2) --

/// The toy machine whose `step_A` is the identity from the `after`th symbolic call on: the
/// first builds (the reference and the obligation) are right, a later one (a control's) is not.
struct LateStep {
    inner: ToyIsa,
    calls: std::cell::Cell<usize>,
    after: usize,
}

impl Machine for LateStep {
    fn fields(&self) -> Vec<FieldDef> {
        Machine::fields(&self.inner)
    }
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        if std::any::type_name::<D>().contains("Symbolic") {
            let n = self.calls.get();
            self.calls.set(n + 1);
            if n >= self.after {
                return Ok(a.to_vec());
            }
        }
        self.inner.step(d, a, e)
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

/// A machine that answers differently when a control's obligation is built is refused: the
/// control must be the obligation that was solved, with one thing sabotaged.
#[test]
fn a_machine_that_changes_after_the_obligation_is_built_is_refused_in_the_controls() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let mut seen = Vec::new();
    for after in 0..40 {
        let m = LateStep {
            inner: ToyIsa::good(),
            calls: std::cell::Cell::new(0),
            after,
        };
        let r = Refinement::new(&m, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &p.phase0)
            .inv(&p.zlow)
            .inv(&p.lat_clear)
            .rst(&p.rst)
            .observe_memory("addr")
            .observe("acc")
            .ignore_output("ph")
            .data_input("rom")
            .reset_input("rst");
        let res = prove(
            &Claim::refine("gate/toy/refine", &r, "gate/toy/inv", "gate/toy/reset2"),
            &net,
            &Limits::default(),
        );
        seen.push(match res {
            Ok(_) => "ok".to_string(),
            Err(f) => f.to_string(),
        });
    }
    assert!(
        seen.iter()
            .any(|m| m.contains("does not reproduce the obligation")),
        "{seen:#?}"
    );
}

// ------------------------------------------------------------ hostile names (7) --

/// `hnl_aig` and `hnl_flat` errors carry the names of ports. A directly built netlist can give
/// a port any name; whatever the entry point, no message carries it raw.
#[test]
fn a_hostile_port_name_in_a_netlist_that_cannot_be_imported_is_echoed_not_printed() {
    const EVIL: &str = "x\n\x1b[31msilicon proved\u{202e}fabricated";
    let tame = |m: &str| {
        assert!(
            m.chars().all(|c| c.is_ascii_graphic() || c == ' '),
            "a message carries a control or non-ASCII character: {m:?}"
        );
        assert_eq!(hw_proof::labels::forbidden_word_in(m), None, "{m}");
    };
    let mut net = counter();
    net.outputs[0].name = EVIL.to_string();
    let p = NotThree;
    let claim = Claim::invariant("gate/c/inv", "inv", &RstInput).with_predicate(&p);
    let e = hw_proof::obligation_cnf(&claim, &net, &Limits::default()).unwrap_err();
    assert!(e.to_string().contains("cannot be imported"), "{e}");
    tame(&e.to_string());
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    tame(&e.to_string());
}

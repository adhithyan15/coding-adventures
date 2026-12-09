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
        .data_input("in");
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
    assert!(!row.supports_isa_equivalence(&["o"]));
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

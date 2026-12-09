//! The review of slice 3 (the soundness review and the security review), one test per finding.
//! Each test is the reviewer's probe turned into a hostile test: it fails on the engine as it
//! was before the fix, and passes now.
//!
//! * B1   the second form is bound to the machine, to `Init_A` and to the step (the `iface`)
//! * S2   the memory ports a row observed are read from the row, not from its label
//! * S3   a row's label, kind, `K` and `mem` must tell one story
//! * S4   a don't-care bit is read by no Boundary or Inv conjunct

mod common;
use common::toy::*;
use common::*;
use hw_proof::labels::{LABEL_REFINE_NO_OBS, LABEL_REFINE_OBS};
use hw_proof::receipt::{Collapsed, Method};
use hw_proof::{
    closure, rungs, AbsMap, BvDomain, Claim, Code, FieldDef, Job, Limits, Machine, Refinement, Row,
    RowKind, Rung, SpecIo,
};

const INV: &str = "gate/toy/inv";
const RESET2: &str = "gate/toy/reset2";
const REFINE: &str = "gate/toy/refine";

fn inv_job<'a>(net: &'a hnl_flat::FlatNetlist, p: &'a ToyParts) -> Job<'a> {
    Job {
        claim: Claim::invariant(INV, "toy inv", &p.rst)
            .with_conjunct("z_low", &p.zlow)
            .with_conjunct("lat_clear", &p.lat_clear)
            .into(),
        net,
    }
}

fn reset_job<'a>(net: &'a hnl_flat::FlatNetlist, r: &'a Refinement<'a>) -> Job<'a> {
    Job {
        claim: Claim::reset_second_form_of(RESET2, r),
        net,
    }
}

fn refine_job<'a>(net: &'a hnl_flat::FlatNetlist, r: &'a Refinement<'a>) -> Job<'a> {
    Job {
        claim: Claim::refine(REFINE, r, INV, RESET2),
        net,
    }
}

fn row_at(rows: &[Row], id: &str) -> usize {
    rows.iter().position(|r| r.id == id).expect("the row")
}

// ------------------------------------------------------------------------ B1 --

/// The toy machine with one thing replaced: `Init_A`, the step, or neither (a different
/// source text is given to the `Refinement`, not to the machine).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Swap {
    Nothing,
    InitIsTrue,
    StepIsGarbage,
}

struct Swapped(ToyIsa, Swap);

impl Machine for Swapped {
    fn fields(&self) -> Vec<FieldDef> {
        self.0.fields()
    }
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Vec<D::V> {
        if self.1 == Swap::StepIsGarbage {
            let _ = (d, e);
            a.to_vec()
        } else {
            self.0.step(d, a, e)
        }
    }
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> D::V {
        if self.1 == Swap::InitIsTrue {
            d.constant(1, 1)
        } else {
            self.0.init(d, a)
        }
    }
    fn ext<D: BvDomain>(&self, d: &mut D, k: usize, ins: &[SpecIo<D::V>]) -> Vec<D::V> {
        self.0.ext(d, k, ins)
    }
    fn done<D: BvDomain>(&self, d: &mut D, k: usize, a: &[D::V], ins: &[SpecIo<D::V>]) -> D::V {
        self.0.done(d, k, a, ins)
    }
    fn obs<D: BvDomain>(&self, d: &mut D, k: usize, a: &[D::V], ins: &[SpecIo<D::V>]) -> Vec<D::V> {
        self.0.obs(d, k, a, ins)
    }
}

fn refinement_of<'a, M: Machine>(m: &'a M, p: &'a ToyParts, src: &str) -> Refinement<'a> {
    Refinement::new(m, src, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
}

/// A refine claim cites a second-form reset claim built from ANOTHER machine, with the same
/// field layout. Before the fix the row was emitted; now the citation is refused with `HW10`
/// that names the part that differs.
fn second_form_of_another_machine(swap: Swap, src: &str, part: &str) {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let other = Swapped(ToyIsa::good(), swap);
    let r = p.refinement();
    let r_other = refinement_of(&other, &p, src);
    let jobs = vec![
        inv_job(&net, &p),
        reset_job(&net, &r_other),
        refine_job(&net, &r),
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(
        c.emitted.iter().all(|r| r.id != REFINE),
        "the refine row was emitted although its second form is another machine's"
    );
    let why = &c
        .refused
        .iter()
        .find(|r| r.claim == REFINE)
        .unwrap()
        .failure;
    assert_eq!(why.code(), Some(Code::Hw10), "{why}");
    assert!(
        why.to_string().contains(&format!("the {part} digest")),
        "{why}"
    );
    // A strict run refuses the whole list.
    let e = gen("toy", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

#[test]
fn a_second_form_with_another_init_is_refused() {
    second_form_of_another_machine(Swap::InitIsTrue, TOY_SRC, "init");
}

#[test]
fn a_second_form_with_another_step_is_refused() {
    second_form_of_another_machine(Swap::StepIsGarbage, TOY_SRC, "mach");
}

#[test]
fn a_second_form_with_another_source_is_refused() {
    second_form_of_another_machine(Swap::Nothing, "some other model text", "mach");
}

#[test]
fn a_second_form_of_a_wholly_different_machine_is_refused() {
    // The reviewer's probe: same layout, `init` = 1, a garbage step, another source.
    second_form_of_another_machine(Swap::InitIsTrue, "some other model text", "init");
}

#[test]
fn the_same_machine_closes_and_both_ifaces_carry_init_and_mach() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let jobs = vec![inv_job(&net, &p), reset_job(&net, &r), refine_job(&net, &r)];
    let g = gen("toy", &Limits::default(), &jobs).unwrap();
    for id in [REFINE, RESET2] {
        let row = &g.rows[row_at(&g.rows, id)];
        let iface = row.iface.as_deref().unwrap();
        assert!(iface.contains(",init="), "{iface}");
        assert!(iface.contains(",mach="), "{iface}");
    }
    let part = |row: &Row, name: &str| {
        row.iface
            .as_deref()
            .unwrap()
            .split(',')
            .find_map(|p| p.strip_prefix(name).and_then(|r| r.strip_prefix('=')))
            .map(str::to_string)
    };
    let (a, b) = (
        &g.rows[row_at(&g.rows, REFINE)],
        &g.rows[row_at(&g.rows, RESET2)],
    );
    assert_eq!(part(a, "init"), part(b, "init"));
    assert_eq!(part(a, "mach"), part(b, "mach"));
}

#[test]
fn the_machine_digest_does_not_depend_on_k() {
    // K = 3 against a second form built at K = 2: the second form reads clock 1 only, so the
    // machine digest (step at clock 1) is the same, and the claims close on K alone.
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r2 = p.refinement();
    let r3 = Refinement::new(&p.isa, TOY_SRC, 3)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom");
    let a = hw_proof::prove(
        &Claim::reset_second_form_of(RESET2, &r2),
        &net,
        &Limits::default(),
    )
    .unwrap();
    let b = hw_proof::prove(
        &Claim::reset_second_form_of(RESET2, &r3),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(a.rows[0].iface, b.rows[0].iface);
}

// ------------------------------------------------------------------------ S2 --

/// `acc` declared the memory port, the real address output ignored.
struct AccOnly(ToyIsa);

impl Machine for AccOnly {
    fn fields(&self) -> Vec<FieldDef> {
        self.0.fields()
    }
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Vec<D::V> {
        self.0.step(d, a, e)
    }
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> D::V {
        self.0.init(d, a)
    }
    fn ext<D: BvDomain>(&self, d: &mut D, k: usize, ins: &[SpecIo<D::V>]) -> Vec<D::V> {
        self.0.ext(d, k, ins)
    }
    fn done<D: BvDomain>(&self, d: &mut D, k: usize, a: &[D::V], ins: &[SpecIo<D::V>]) -> D::V {
        self.0.done(d, k, a, ins)
    }
    fn obs<D: BvDomain>(
        &self,
        _d: &mut D,
        _k: usize,
        a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Vec<D::V> {
        vec![a[1].clone()]
    }
}

#[test]
fn a_row_that_ignored_the_address_is_not_an_isa_basis_for_the_address() {
    // The netlist ties the address to 0. The claim says `acc` is the memory port and ignores
    // `addr`: it passes, it gets the memory label, and before the fix it was an ISA basis.
    let net = toy_cpu(ToyNet::AddrZero);
    let p = ToyParts::good();
    let m = AccOnly(ToyIsa::good());
    let r = Refinement::new(&m, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("acc")
        .ignore_output("addr")
        .ignore_output("ph")
        .data_input("rom");
    let jobs = vec![inv_job(&net, &p), reset_job(&net, &r), refine_job(&net, &r)];
    let g = gen("toy", &Limits::default(), &jobs).unwrap();
    let row = &g.rows[row_at(&g.rows, REFINE)];
    assert_eq!(row.label, LABEL_REFINE_OBS);
    let iface = row.iface.as_deref().unwrap();
    assert!(
        iface.contains(",memory=acc,optional=,ignored=addr+ph,data=rom,mem=1"),
        "{iface}"
    );
    assert!(
        !row.supports_isa_equivalence(&["addr"]),
        "the address was ignored"
    );
    assert!(row.supports_isa_equivalence(&["acc"]));
    // The honest claim on the same netlist is found out.
    let honest = p.refinement();
    let e = prove(
        &Claim::refine(REFINE, &honest, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert!(matches!(e, hw_proof::Failure::Counterexample(_)), "{e:?}");
}

#[test]
fn the_port_names_of_the_row_are_in_clear_and_sorted() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let jobs = vec![inv_job(&net, &p), reset_job(&net, &r), refine_job(&net, &r)];
    let g = gen("toy", &Limits::default(), &jobs).unwrap();
    let row = &g.rows[row_at(&g.rows, REFINE)];
    let iface = row.iface.as_deref().unwrap();
    assert!(
        iface.ends_with(",memory=addr,optional=acc,ignored=ph,data=rom,mem=1"),
        "{iface}"
    );
    assert!(row.supports_isa_equivalence(&["addr"]));
    assert!(
        !row.supports_isa_equivalence(&["acc"]),
        "acc is optional, not memory"
    );
    assert!(!row.supports_isa_equivalence(&["addr", "acc"]));
}

// ------------------------------------------------------------------------ S3 --

fn good_rows() -> Vec<Row> {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let jobs = vec![inv_job(&net, &p), reset_job(&net, &r), refine_job(&net, &r)];
    gen("toy", &Limits::default(), &jobs).unwrap().rows
}

fn no_obs_rows() -> Vec<Row> {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe("addr")
        .observe("acc")
        .ignore_output("ph");
    let jobs = vec![inv_job(&net, &p), reset_job(&net, &r), refine_job(&net, &r)];
    gen("toy", &Limits::default(), &jobs).unwrap().rows
}

#[test]
fn a_hand_relabelled_no_obs_row_is_not_an_isa_basis_and_not_checked() {
    // The reviewer's probe: the no-observation row given the memory label by hand.
    let mut rows = no_obs_rows();
    let k = row_at(&rows, REFINE);
    assert_eq!(rows[k].label, LABEL_REFINE_NO_OBS);
    rows[k].label = LABEL_REFINE_OBS.to_string();
    assert!(!rows[k].supports_isa_equivalence(&["addr"]));
    assert!(!rows[k].supports_isa_equivalence(&[]));
    assert_eq!(rows[k].render().unwrap_err().code(), Some(Code::Hw10));
    assert_ne!(rungs(&rows)[k], Rung::Checked);
    // And the other way: a row that observed memory with the no-observation label.
    let mut rows = good_rows();
    let k = row_at(&rows, REFINE);
    rows[k].label = LABEL_REFINE_NO_OBS.to_string();
    assert_eq!(rows[k].render().unwrap_err().code(), Some(Code::Hw10));
    assert!(!rows[k].supports_isa_equivalence(&["addr"]));
}

#[test]
fn a_refine_label_on_another_kind_of_row_is_refused() {
    let mut rows = good_rows();
    for id in [RESET2, "gate/toy/inv/z_low/base", "gate/toy/inv/z_low/step"] {
        let j = row_at(&rows, id);
        let was = rows[j].label.clone();
        for label in [LABEL_REFINE_OBS, LABEL_REFINE_NO_OBS] {
            rows[j].label = label.to_string();
            assert_eq!(
                rows[j].render().unwrap_err().code(),
                Some(Code::Hw10),
                "{id}"
            );
            assert_ne!(rungs(&rows)[j], Rung::Checked, "{id}");
        }
        rows[j].label = was;
    }
}

#[test]
fn a_refine_iface_on_another_kind_of_row_is_refused() {
    let mut rows = good_rows();
    let tail = rows[row_at(&rows, REFINE)].iface.clone().unwrap();
    let second = rows[row_at(&rows, RESET2)].iface.clone().unwrap();
    for id in ["gate/toy/inv/z_low/base", "gate/toy/inv/z_low/step"] {
        let j = row_at(&rows, id);
        let was = rows[j].iface.clone();
        for iface in [&tail, &second] {
            rows[j].iface = Some(iface.clone());
            assert_eq!(
                rows[j].render().unwrap_err().code(),
                Some(Code::Hw10),
                "{id}"
            );
        }
        rows[j].iface = was;
    }
}

#[test]
fn the_k_ext_done_and_mem_parts_belong_to_the_right_kind() {
    let rows = good_rows();
    // K of the iface must be the row's k.
    let mut a = rows.clone();
    let k = row_at(&a, REFINE);
    a[k].iface = Some(a[k].iface.clone().unwrap().replacen("K=2", "K=3", 1));
    assert_eq!(a[k].render().unwrap_err().code(), Some(Code::Hw10));
    // A second-form row with a refine tail.
    let mut b = rows.clone();
    let (k, j) = (row_at(&b, REFINE), row_at(&b, RESET2));
    let refine_iface = b[k].iface.clone().unwrap();
    let tail = &refine_iface[refine_iface.find(",ext=").unwrap()..];
    b[j].iface = Some(format!("{}{tail}", b[j].iface.clone().unwrap()));
    assert_eq!(b[j].render().unwrap_err().code(), Some(Code::Hw10));
    // A second-form row whose K is not 1.
    let mut c = rows.clone();
    let j = row_at(&c, RESET2);
    c[j].iface = Some(c[j].iface.clone().unwrap().replacen("K=1", "K=2", 1));
    assert_eq!(c[j].render().unwrap_err().code(), Some(Code::Hw10));
    // A refine row without its tail (the second form's iface, with the refine kind).
    let mut d = rows.clone();
    let (k, j) = (row_at(&d, REFINE), row_at(&d, RESET2));
    d[k].iface = d[j].iface.clone();
    assert_eq!(d[k].render().unwrap_err().code(), Some(Code::Hw10));
    // `mem` that does not count the `memory` names.
    let mut e = rows.clone();
    let k = row_at(&e, REFINE);
    e[k].iface = Some(e[k].iface.clone().unwrap().replace(",mem=1", ",mem=2"));
    assert_eq!(e[k].render().unwrap_err().code(), Some(Code::Hw10));
    // Port names out of order, or repeated.
    let mut f = rows.clone();
    let k = row_at(&f, REFINE);
    for bad in [
        ",memory=addr,optional=acc,ignored=ph,data=rom+rom,mem=1",
        ",memory=addr+addr,optional=acc,ignored=ph,data=rom,mem=1",
        ",memory=addr,optional=acc,ignored=zz+ph,data=rom,mem=1",
        ",memory=addr,optional=acc,ignored=ph,data=rom,mem=1,extra=1",
        ",memory=addr,optional=acc,ignored=ph,mem=1",
    ] {
        let iface = f[k].iface.clone().unwrap();
        let head = &iface[..iface.find(",memory=").unwrap()];
        f[k].iface = Some(format!("{head}{bad}"));
        assert_eq!(f[k].render().unwrap_err().code(), Some(Code::Hw10), "{bad}");
    }
    // The method and the kind.
    let mut g = rows.clone();
    let k = row_at(&g, REFINE);
    g[k].method = Method::Induction;
    assert_eq!(g[k].render().unwrap_err().code(), Some(Code::Hw10));
    assert_eq!(g[k].kind, Some(RowKind::Refine));
}

#[test]
fn a_constant_folded_refine_row_is_never_an_isa_basis() {
    let mut rows = good_rows();
    let k = row_at(&rows, REFINE);
    assert!(rows[k].supports_isa_equivalence(&["addr"]));
    rows[k].collapsed = Collapsed::Reason(hw_proof::labels::CollapseReason::ConstantFold);
    assert!(!rows[k].supports_isa_equivalence(&["addr"]));
    rows[k].collapsed = Collapsed::Reason(hw_proof::labels::CollapseReason::PropagationOnly);
    assert!(rows[k].supports_isa_equivalence(&["addr"]));
}

// ------------------------------------------------------------------------ S4 --

#[test]
fn a_dont_care_bit_read_by_inv_or_boundary_is_refused() {
    // The reviewer's probe: `lat` (3, 4, 5) and `z` (10) declared D although Inv constrains
    // them (lat = 0 at phase 0, z = 0).
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let abs = AbsMap::new()
        .field_range("pc", 6, 3)
        .field_range("acc", 0, 3)
        .control(&[9])
        .dont_care(&[3, 4, 5, 10]);
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(abs)
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom");
    for e in [
        prove(
            &Claim::refine(REFINE, &r, INV, RESET2),
            &net,
            &Limits::default(),
        )
        .unwrap_err(),
        prove(
            &Claim::reset_second_form_of(RESET2, &r),
            &net,
            &Limits::default(),
        )
        .unwrap_err(),
    ] {
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
        assert!(e.to_string().contains("don't-care"), "{e}");
    }
    // The Boundary reads a D bit: `phase` is bit 9.
    let abs = AbsMap::new()
        .field_range("pc", 6, 3)
        .field_range("acc", 0, 3)
        .control(&[3, 4, 5, 10])
        .dont_care(&[9]);
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(abs)
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom");
    let e = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(
        e.to_string().contains("Boundary") && e.to_string().contains("don't-care"),
        "{e}"
    );
}

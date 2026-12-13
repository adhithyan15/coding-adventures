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
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        if self.1 == Swap::StepIsGarbage {
            let _ = (d, e);
            Ok(a.to_vec())
        } else {
            self.0.step(d, a, e)
        }
    }
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        if self.1 == Swap::InitIsTrue {
            Ok(d.constant(1, 1))
        } else {
            self.0.init(d, a)
        }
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
        .reset_input("rst")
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
        .data_input("rom")
        .reset_input("rst");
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
        _d: &mut D,
        _k: usize,
        a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(vec![a[1].clone()])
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
        .data_input("rom")
        .reset_input("rst");
    let jobs = vec![inv_job(&net, &p), reset_job(&net, &r), refine_job(&net, &r)];
    let g = gen("toy", &Limits::default(), &jobs).unwrap();
    let row = &g.rows[row_at(&g.rows, REFINE)];
    assert_eq!(row.label, LABEL_REFINE_OBS);
    let iface = row.iface.as_deref().unwrap();
    assert!(
        iface.contains(",memory=acc,optional=,ignored=addr+ph,data=rom,reset=rst,mem=1"),
        "{iface}"
    );
    assert!(
        !row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]),
        "the address was ignored"
    );
    assert!(row.supports_isa_equivalence(&["acc"], &["rom"], &["rst"]));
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
        iface.ends_with(",memory=addr,optional=acc,ignored=ph,data=rom,reset=rst,mem=1"),
        "{iface}"
    );
    assert!(row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    assert!(
        !row.supports_isa_equivalence(&["acc"], &["rom"], &["rst"]),
        "acc is optional, not memory"
    );
    assert!(!row.supports_isa_equivalence(&["addr", "acc"], &["rom"], &["rst"]));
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
    assert!(!rows[k].supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    assert!(!rows[k].supports_isa_equivalence(&[], &["rom"], &["rst"]));
    assert_eq!(rows[k].render().unwrap_err().code(), Some(Code::Hw10));
    assert_ne!(rungs(&rows)[k], Rung::Checked);
    // And the other way: a row that observed memory with the no-observation label.
    let mut rows = good_rows();
    let k = row_at(&rows, REFINE);
    rows[k].label = LABEL_REFINE_NO_OBS.to_string();
    assert_eq!(rows[k].render().unwrap_err().code(), Some(Code::Hw10));
    assert!(!rows[k].supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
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
        ",memory=addr,optional=acc,ignored=ph,data=rom+rom,reset=rst,mem=1",
        ",memory=addr+addr,optional=acc,ignored=ph,data=rom,reset=rst,mem=1",
        ",memory=addr,optional=acc,ignored=zz+ph,data=rom,reset=rst,mem=1",
        ",memory=addr,optional=acc,ignored=ph,data=rom,reset=rst,mem=1,extra=1",
        ",memory=addr,optional=acc,ignored=ph,reset=rst,mem=1",
        // The reset inputs are part of the grammar: absent, repeated or out of order is refused.
        ",memory=addr,optional=acc,ignored=ph,data=rom,mem=1",
        ",memory=addr,optional=acc,ignored=ph,data=rom,reset=rst+rst,mem=1",
        ",memory=addr,optional=acc,ignored=ph,reset=rst,data=rom,mem=1",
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
    assert!(rows[k].supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    rows[k].collapsed = Collapsed::Reason(hw_proof::labels::CollapseReason::ConstantFold);
    assert!(!rows[k].supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    rows[k].collapsed = Collapsed::Reason(hw_proof::labels::CollapseReason::PropagationOnly);
    assert!(rows[k].supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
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
        .data_input("rom")
        .reset_input("rst");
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
        .data_input("rom")
        .reset_input("rst");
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

// ------------------------------------------------------------------------ S5 --

fn cex_of(r: Result<hw_proof::Report, hw_proof::Failure>) -> hw_proof::Counterexample {
    match r {
        Err(hw_proof::Failure::Counterexample(c)) => *c,
        other => panic!("expected a counterexample, got {other:?}"),
    }
}

/// (M2) Obligation (d) is guarded by `c >= k` (the instruction has not ended before clock
/// `k`), not by `c = k`: an optional pin wrong at clock 1 of a 2-byte instruction is a
/// violation although the instruction ends at clock 2.
#[test]
fn an_observed_pin_wrong_only_at_clock_one_of_a_two_byte_instruction_is_found() {
    let net = toy_cpu(ToyNet::AccOutGlitch);
    let p = ToyParts::good();
    let r = p.refinement();
    let c = cex_of(prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    ));
    assert_eq!(c.groups, ["(d) observed port acc"], "{:?}", c.groups);
    // The point is a two-byte instruction (b3 of the first byte), and the cycle model, which
    // shares no code with the engine, sees the wrong pin.
    assert!(c.i[4], "rom[3] of clock 1: a two-byte instruction");
    let viol = toy_oracle(&net, &c.s, &c.i).expect("inside the premise");
    assert_eq!(viol, ["(d)"]);
    // The same claim on the correct netlist is UNSAT: the glitch is the whole difference.
    let good = toy_cpu(ToyNet::Good);
    assert!(prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &good,
        &Limits::default()
    )
    .is_ok());
}

/// (M5) `Env` is asserted at **every** clock. The netlist is wrong only when the second byte
/// is 1111, which `Env` (`rom /= 15`) rules out at clock 2.
///
/// An `Env` over the ROM byte is a "correct given supplied bytes" statement, so the claim
/// observes `addr` as an optional pin, not as a memory port: a claim that observes a memory
/// port may not narrow its data input (VER18 5.6), and the same `Env` there is `HW10`.
#[test]
fn env_is_asserted_at_the_second_clock_too() {
    let net = toy_cpu(ToyNet::RomFifteenBug);
    let p = ToyParts::good();
    let env = RomNot15;
    let with_env = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .env("rom-not-15", &env)
        .observe("addr")
        .observe("acc")
        .ignore_output("ph");
    let rep = prove(
        &Claim::refine(REFINE, &with_env, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .expect("under Env at both clocks the netlist is right");
    assert_eq!(rep.rows[0].env.as_deref(), Some("rom-not-15"));
    assert_eq!(rep.rows[0].label, LABEL_REFINE_NO_OBS);
    // The same Env on the memory-observing claim is refused: it narrows the data input.
    let guarded = p.refinement().env("rom-not-15", &env);
    let e = prove(
        &Claim::refine(REFINE, &guarded, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("Env reads bit"), "{e}");
    // Without the environment the bug is there, at the second byte.
    let without = p.refinement();
    let c = cex_of(prove(
        &Claim::refine(REFINE, &without, INV, RESET2),
        &net,
        &Limits::default(),
    ));
    assert!(
        c.groups.iter().any(|g| g.starts_with("(c)")),
        "{:?}",
        c.groups
    );
    // rom of clock 2 is 1111 (inputs: rst, rom[0..4] per clock).
    assert!(c.i[6..10].iter().all(|&b| b), "{:?}", c.i);
}

/// (M8) The second form checks `Inv(d)`: a netlist whose reset breaks only an `Inv` conjunct
/// (`z` has no reset) is found, and the conjunct is named.
#[test]
fn a_reset_that_breaks_only_an_inv_conjunct_is_found_by_the_second_form() {
    let net = toy_cpu(ToyNet::ZNoReset);
    let p = ToyParts::good();
    let r = p.refinement();
    let c = cex_of(prove(
        &Claim::reset_second_form_of(RESET2, &r),
        &net,
        &Limits::default(),
    ));
    assert_eq!(
        c.groups,
        ["(b) Inv conjunct 0 holds where the instruction ends"],
        "{:?}",
        c.groups
    );
    // The correct netlist passes the same claim.
    let good = toy_cpu(ToyNet::Good);
    assert!(prove(
        &Claim::reset_second_form_of(RESET2, &r),
        &good,
        &Limits::default()
    )
    .is_ok());
}

// ------------------------------------------------------------------------ S6 --

/// Correct in the symbolic domain, wrong in the concrete one: the answer is a list of the
/// wrong length. `which` says which function.
struct ShortConcrete(ToyIsa, u8);

fn concrete<D>() -> bool {
    std::any::type_name::<D>().contains("Concrete")
}

impl Machine for ShortConcrete {
    fn fields(&self) -> Vec<FieldDef> {
        self.0.fields()
    }
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        let mut v = self.0.step(d, a, e)?;
        if self.1 == 2 && concrete::<D>() {
            v.pop();
        }
        Ok(v)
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
        let mut v = self.0.ext(d, k, ins)?;
        if self.1 == 1 && k == 1 && concrete::<D>() {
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
        let v = self.0.done(d, k, a, ins)?;
        if self.1 == 3 && concrete::<D>() {
            // Two bits wide in the concrete domain only.
            return Ok(d.concat(&v, &v));
        }
        Ok(v)
    }
    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        let mut v = self.0.obs(d, k, a, ins)?;
        if self.1 == 0 && concrete::<D>() {
            v.pop();
        }
        Ok(v)
    }
}

/// A specification machine whose concrete answers are the wrong shape is an internal error
/// (the two domains disagree about the same function), never an index panic.
#[test]
fn a_machine_short_in_the_concrete_domain_is_an_internal_error_not_a_panic() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    for which in 0..4u8 {
        let m = ShortConcrete(ToyIsa::good(), which);
        let r = refinement_of(&m, &p, TOY_SRC);
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            hw_proof::prove(
                &Claim::refine(REFINE, &r, INV, RESET2),
                &net,
                &Limits::default(),
            )
            .map(|_| ())
        }));
        match res {
            Ok(Err(hw_proof::Failure::Internal(m))) => {
                assert!(m.contains("shape"), "which={which}: {m}");
            }
            Ok(other) => panic!("which={which}: expected an internal error, got {other:?}"),
            Err(_) => panic!("which={which}: the engine panicked"),
        }
    }
}

// ------------------------------------------------------------------------ S7 --

/// The cells of `Mutation` text such as `Sibling { cell: 12, to: .. }`.
fn cells_named(texts: &[String]) -> Vec<usize> {
    texts
        .iter()
        .filter_map(|t| {
            let at = t.find("cell: ")? + "cell: ".len();
            let digits: String = t[at..].chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .collect()
}

/// The first-kill candidates of a `refine` claim are restricted to the cone of `Bad`: the
/// flops' next-state logic and the observed ports. The logic that feeds only an ignored
/// output is out of it.
#[test]
fn the_first_kill_candidates_are_in_the_cone_of_bad() {
    let net = toy_cpu(ToyNet::DbgOutput);
    let p = ToyParts::good();
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .ignore_output("dbg")
        .data_input("rom")
        .reset_input("rst");
    let rep = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .expect("the correct design with an extra debug output");
    // The cells that only the ignored output reads.
    let observed: Vec<u32> = net
        .outputs
        .iter()
        .filter(|o| o.name == "addr" || o.name == "acc")
        .flat_map(|o| o.bits.iter().copied())
        .collect();
    let all_flops = vec![true; net.flops.len()];
    let (cone, _) = hw_proof::mutate::cone_of_flops_and(&net, &all_flops, &observed);
    let everything = hw_proof::mutate::cone_cells(&net);
    let dbg_only: Vec<usize> = (0..net.cells.len())
        .filter(|&j| everything[j] && !cone[j])
        .collect();
    assert!(!dbg_only.is_empty(), "the toy has cells only `dbg` reads");
    let mut named = cells_named(&rep.uncommitted.survivors);
    named.extend(cells_named(std::slice::from_ref(&rep.uncommitted.control)));
    assert!(!named.is_empty());
    // The engine's list is the catalogue of that cone, in its order: the survivors and the
    // control are its first entries, whatever the cells they edit.
    let (cells, flops) = hw_proof::mutate::cone_of_flops_and(&net, &all_flops, &observed);
    let want = hw_proof::mutate::catalogue_in(&net, &cells, &flops, 256);
    let tried: Vec<String> = rep
        .uncommitted
        .survivors
        .iter()
        .map(|s| s.split_once(": ").unwrap().1.to_string())
        .chain([rep.uncommitted.control.clone()])
        .collect();
    let first: Vec<String> = want
        .iter()
        .take(tried.len())
        .map(|m| format!("{} {:?}", m.id(), m))
        .collect();
    assert_eq!(tried, first);
    assert!(
        named.iter().all(|c| !dbg_only.contains(c)),
        "a candidate edits a cell only an ignored output reads: {named:?} vs {dbg_only:?}"
    );
}

// ---------------------------------------------------------------- security --

/// Every message a hostile name could reach is one line of printable text, short, and free of
/// the words a receipt never contains.
fn assert_tame(m: &str) {
    assert!(
        m.chars().all(|c| c.is_ascii_graphic() || c == ' '),
        "a message carries a control or non-ASCII character: {m:?}"
    );
    assert!(m.len() < 700, "a message is {} bytes long", m.len());
    assert_eq!(hw_proof::labels::forbidden_word_in(m), None, "{m}");
}

const EVIL: &str = "x\n\x1b[31msilicon proved\u{202e}fabricated";

/// A netlist port with a hostile name: a newline, escape codes, forbidden words, ten thousand
/// characters. The names are classified, listed and compared; none may reach a message raw.
#[test]
fn a_hostile_port_name_never_reaches_a_message_raw() {
    let long = format!("{}{}", EVIL, "a".repeat(10_000));
    for name in [EVIL.to_string(), long] {
        let mut net = toy_cpu(ToyNet::Good);
        let at = net.outputs.iter().position(|o| o.name == "ph").unwrap();
        net.outputs[at].name = name.clone();
        let p = ToyParts::good();
        // Declared under its hostile name (an observed port: it reaches the conjunct names).
        let r = Refinement::new(&p.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &p.phase0)
            .inv(&p.zlow)
            .inv(&p.lat_clear)
            .rst(&p.rst)
            .observe_memory("addr")
            .observe("acc")
            .observe(&name)
            .data_input("rom")
            .reset_input("rst");
        // Not declared at all: the netlist's name is in the "not classified" message.
        let undeclared = Refinement::new(&p.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &p.phase0)
            .inv(&p.zlow)
            .inv(&p.lat_clear)
            .rst(&p.rst)
            .observe_memory("addr")
            .observe("acc")
            .data_input("rom")
            .reset_input("rst");
        for r in [&r, &undeclared] {
            for (second, claim) in [
                (false, Claim::refine(REFINE, r, INV, RESET2)),
                (true, Claim::reset_second_form_of(RESET2, r)),
            ] {
                match hw_proof::prove(&claim, &net, &Limits::default()) {
                    Err(e) => assert_tame(&e.to_string()),
                    // (The second form has no ports: it may well pass.)
                    Ok(_) => assert!(second),
                }
            }
        }
    }
}

/// Names that are valid identifiers but carry a forbidden word are refused when classified:
/// they would be printed in the row's `iface`.
#[test]
fn a_port_named_with_a_forbidden_word_is_refused_before_it_is_listed() {
    let mut b = hnl_builder::NetlistBuilder::new("t");
    let clk = b.input_bit("clk");
    let rom = b.input("rom", 4);
    let q = b.wire("q");
    b.dff_into(rom[0], clk, q);
    b.output_sig("silicon", q);
    let net = flat(b.finish().unwrap());
    let p = ToyParts::good();
    let abs = AbsMap::new().field_range("pc", 0, 1);
    struct One;
    impl Machine for One {
        fn fields(&self) -> Vec<FieldDef> {
            vec![FieldDef::new("pc", 1)]
        }
        fn step<D: BvDomain>(
            &self,
            _d: &mut D,
            a: &[D::V],
            _e: &[D::V],
        ) -> Result<Vec<D::V>, String> {
            Ok(a.to_vec())
        }
        fn init<D: BvDomain>(&self, d: &mut D, _a: &[D::V]) -> Result<D::V, String> {
            Ok(d.constant(1, 1))
        }
        fn ext<D: BvDomain>(
            &self,
            d: &mut D,
            _k: usize,
            _i: &[SpecIo<D::V>],
        ) -> Result<Vec<D::V>, String> {
            Ok(vec![d.constant(1, 0)])
        }
        fn done<D: BvDomain>(
            &self,
            d: &mut D,
            _k: usize,
            _a: &[D::V],
            _i: &[SpecIo<D::V>],
        ) -> Result<D::V, String> {
            Ok(d.constant(1, 1))
        }
        fn obs<D: BvDomain>(
            &self,
            _d: &mut D,
            _k: usize,
            _a: &[D::V],
            _i: &[SpecIo<D::V>],
        ) -> Result<Vec<D::V>, String> {
            Ok(Vec::new())
        }
    }
    let m = One;
    let r = Refinement::new(&m, TOY_SRC, 1)
        .abs(abs)
        .boundary("b", &StateLow(0))
        .inv(&StateLow(0))
        .rst(&p.rst)
        .ignore_output("silicon");
    let e = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(
        e.to_string().contains("words a receipt never contains"),
        "{e}"
    );
    assert_tame(&e.to_string());
}

/// `AbsMap::field_range` takes the claimant's count: a range of `usize::MAX` bits must cost
/// a comparison, not an allocation, and be refused.
#[test]
fn a_huge_field_range_is_refused_without_being_collected() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    for n in [usize::MAX, usize::MAX / 2, 1 << 40, 12] {
        let abs = AbsMap::new()
            .field_range("pc", 6, 3)
            .field_range("acc", 0, n)
            .control(&[3, 4, 5, 9, 10]);
        let r = with_abs(&p, abs);
        let e = prove(
            &Claim::refine(REFINE, &r, INV, RESET2),
            &net,
            &Limits::default(),
        )
        .unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{n}: {e}");
        assert_tame(&e.to_string());
    }
    // A range that starts near the top of the index space saturates and is out of range.
    let abs = AbsMap::new()
        .field_range("pc", 6, 3)
        .field_range("acc", usize::MAX - 1, 3)
        .control(&[3, 4, 5, 9, 10]);
    let r = with_abs(&p, abs);
    let e = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

fn with_abs<'a>(p: &'a ToyParts, abs: AbsMap) -> Refinement<'a> {
    Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(abs)
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst")
}

/// A map with more entries than the netlist has state bits is refused before any scan.
#[test]
fn a_map_longer_than_the_state_is_refused_before_it_is_scanned() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let mut abs = AbsMap::new();
    for _ in 0..5000 {
        abs = abs.field("pc", &[6]);
    }
    let r = with_abs(&p, abs);
    let e = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("only 11 state bits"), "{e}");
    // A repeat inside the bound is the first duplicate, named.
    let abs = AbsMap::new()
        .field("pc", &[6, 7, 8])
        .field("pc", &[6, 7, 8])
        .control(&[3, 4, 5, 9, 10]);
    let r = with_abs(&p, abs);
    let e = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("mapped twice"), "{e}");
}

#[test]
fn the_port_budget_the_solve_budget_and_the_netlist_budget_are_hw01() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let claim = Claim::refine(REFINE, &r, INV, RESET2);
    // Input ports (the toy has three: clk, rst, rom), bounded by the same limit as the
    // output ports and checked first.
    let e = prove(
        &claim,
        &net,
        &Limits {
            max_refine_ports: 2,
            ..Limits::default()
        },
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    assert!(
        e.to_string().contains("3 input ports, over the limit 2"),
        "{e}"
    );
    // Output ports: the `DbgOutput` toy has three inputs but four outputs (the extra `dbg`),
    // so a limit of 3 passes the input bound and trips the output bound.
    let dbg = toy_cpu(ToyNet::DbgOutput);
    let e = prove(
        &claim,
        &dbg,
        &Limits {
            max_refine_ports: 3,
            ..Limits::default()
        },
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    assert!(
        e.to_string().contains("4 output ports, over the limit 3"),
        "{e}"
    );
    // The aggregate number of solves, refused before the first one.
    let e = prove(
        &claim,
        &net,
        &Limits {
            max_refine_solves: 10,
            ..Limits::default()
        },
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    assert!(e.to_string().contains("solves"), "{e}");
    let second = Claim::reset_second_form_of(RESET2, &r);
    let e = prove(
        &second,
        &net,
        &Limits {
            max_refine_solves: 3,
            ..Limits::default()
        },
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    // The message says how many it needs: exactly that many passes, one fewer does not.
    let msg = e.to_string();
    let needs: usize = msg
        .split("needs ")
        .nth(1)
        .and_then(|t| t.split(' ').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{msg}"));
    let at = |n: usize| {
        prove(
            &second,
            &net,
            &Limits {
                max_refine_solves: n,
                ..Limits::default()
            },
        )
    };
    assert!(at(needs).is_ok());
    assert_eq!(at(needs - 1).unwrap_err().code(), Some(Code::Hw01));
    // The netlist's own graph, before anything clones it.
    let e = prove(
        &claim,
        &net,
        &Limits {
            max_refine_ands: 10,
            ..Limits::default()
        },
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    assert!(e.to_string().contains("AND nodes"), "{e}");
    // A limit above its ceiling.
    for limits in [
        Limits {
            max_refine_ports: hw_proof::limits::MAX_REFINE_PORTS + 1,
            ..Limits::default()
        },
        Limits {
            max_refine_solves: hw_proof::limits::MAX_REFINE_SOLVES + 1,
            ..Limits::default()
        },
    ] {
        assert_eq!(
            prove(&claim, &net, &limits).unwrap_err().code(),
            Some(Code::Hw01)
        );
    }
}

#[test]
fn the_env_id_is_checked_in_the_plan_and_the_spec_digest_covers_every_name() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // An Env that reads no input: the refusal below is the id's, not the data-input guard's.
    let env = Const(true);
    for id in ["bad id", "has,comma", "x=y", ""] {
        let r = Refinement::new(&p.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &p.phase0)
            .inv(&p.zlow)
            .inv(&p.lat_clear)
            .rst(&p.rst)
            .env(id, &env)
            .observe_memory("addr")
            .observe("acc")
            .ignore_output("ph")
            .data_input("rom")
            .reset_input("rst");
        let e = prove(
            &Claim::refine(REFINE, &r, INV, RESET2),
            &net,
            &Limits::default(),
        )
        .unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{id:?}: {e}");
        assert!(!e.to_string().contains("data input"), "{id:?}: {e}");
    }
    // The same Env under a well-formed id is accepted.
    let r = p.refinement().env("gate/toy/env", &env);
    assert!(prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default()
    )
    .is_ok());
    // The `spec` column moves with each thing it is the digest of.
    let spec_of = |r: &Refinement<'_>| {
        prove(
            &Claim::refine(REFINE, r, INV, RESET2),
            &net,
            &Limits::default(),
        )
        .unwrap()
        .rows[0]
            .spec
            .clone()
    };
    let base = spec_of(&p.refinement());
    let other_src = Refinement::new(&p.isa, "toy isa 2", 2)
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
    assert_ne!(base, spec_of(&other_src));
    let other_class = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    assert_ne!(base, spec_of(&other_class));
    let again = spec_of(&p.refinement());
    assert_eq!(base, again, "deterministic");
}

// ------------------------------------------------------------------- nit: Result --

/// A machine whose function fails (an ISA model that returns `Result`): `which` says which,
/// and whether only in the concrete domain.
struct Failing(ToyIsa, u8);

impl Machine for Failing {
    fn fields(&self) -> Vec<FieldDef> {
        self.0.fields()
    }
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        if self.1 == 0 {
            return Err(EVIL.to_string());
        }
        self.0.step(d, a, e)
    }
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        if self.1 == 1 {
            return Err("init failed".to_string());
        }
        self.0.init(d, a)
    }
    fn ext<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        if self.1 == 2 && concrete::<D>() {
            return Err("ext failed in the concrete domain".to_string());
        }
        self.0.ext(d, k, ins)
    }
    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        if self.1 == 3 && k == 2 {
            return Err("done failed".to_string());
        }
        self.0.done(d, k, a, ins)
    }
    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        if self.1 == 4 && concrete::<D>() {
            return Err("obs failed in the concrete domain".to_string());
        }
        self.0.obs(d, k, a, ins)
    }
}

#[test]
fn a_machine_function_that_fails_is_an_internal_error_with_a_tame_message() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    for which in 0..5u8 {
        let m = Failing(ToyIsa::good(), which);
        let r = refinement_of(&m, &p, TOY_SRC);
        for claim in [
            Claim::refine(REFINE, &r, INV, RESET2),
            Claim::reset_second_form_of(RESET2, &r),
        ] {
            match hw_proof::prove(&claim, &net, &Limits::default()) {
                Err(hw_proof::Failure::Internal(m)) => {
                    assert!(
                        m.contains("the specification machine failed"),
                        "{which}: {m}"
                    );
                    assert_tame(&m);
                }
                // `ext` at clock 2 or `done_2` or `obs` are not in the second form's way.
                Ok(_) => assert!(
                    matches!(which, 3 | 4) || (which == 2),
                    "which={which}: the second form needs no such function"
                ),
                other => panic!("which={which}: {other:?}"),
            }
        }
    }
}

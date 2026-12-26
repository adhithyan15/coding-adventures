//! The `refine` claim (VER18 5.6) and the second form of `reset` (5.3): the correct toy
//! machine, and every way it can be wrong. Hostile cases first: each bad example of 5.6 must
//! be found, with a counterexample that the *cycle model* (a second engine) replays.

mod common;
use common::toy::*;
use common::*;
use hw_proof::labels::{LABEL_REFINE_NO_OBS, LABEL_REFINE_OBS};
use hw_proof::receipt::ControlKind;
use hw_proof::{
    rung_of, AbsMap, Claim, Code, Failure, Job, Limits, Refinement, Report, Row, RowKind, Rung,
};

pub const INV: &str = "gate/toy/inv";
pub const RESET2: &str = "gate/toy/reset2";
pub const REFINE: &str = "gate/toy/refine";

/// Prove the refine claim of `r` alone (a claim's own gates; the citations are `gen`'s).
fn run(net: &hnl_flat::FlatNetlist, r: &Refinement<'_>) -> Result<Report, Failure> {
    prove(
        &Claim::refine(REFINE, r, INV, RESET2),
        net,
        &Limits::default(),
    )
}

fn run2(net: &hnl_flat::FlatNetlist, r: &Refinement<'_>) -> Result<Report, Failure> {
    prove(
        &Claim::reset_second_form_of(RESET2, r),
        net,
        &Limits::default(),
    )
}

fn cex(r: Result<Report, Failure>) -> hw_proof::Counterexample {
    match r {
        Err(Failure::Counterexample(c)) => *c,
        other => panic!("expected a counterexample, got {other:?}"),
    }
}

fn finding(r: Result<Report, Failure>, code: Code, needle: &str) {
    match r {
        Err(Failure::Finding { code: c, message }) => {
            assert_eq!(c, code, "{message}");
            assert!(message.contains(needle), "{message:?} lacks {needle:?}");
        }
        other => panic!("expected {code:?} mentioning {needle:?}, got {other:?}"),
    }
}

/// A refinement of the toy machine with a replaced abs map.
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

/// `Refinement` minus one thing at a time, for the structural tests.
fn bare<'a>(p: &'a ToyParts) -> Refinement<'a> {
    Refinement::new(&p.isa, TOY_SRC, 2)
}

fn jobs_of<'a>(
    net: &'a hnl_flat::FlatNetlist,
    parts: &'a ToyParts,
    r: &'a Refinement<'a>,
) -> Vec<Job<'a>> {
    vec![
        Job {
            claim: Claim::invariant(INV, "toy inv", &parts.rst)
                .with_conjunct("z_low", &parts.zlow)
                .with_conjunct("lat_clear", &parts.lat_clear)
                .into(),
            net,
        },
        Job {
            claim: Claim::reset_second_form_of(RESET2, r),
            net,
        },
        Job {
            claim: Claim::refine(REFINE, r, INV, RESET2),
            net,
        },
    ]
}

// ------------------------------------------------------------- the correct design --

#[test]
fn the_correct_toy_machine_is_unsat_on_every_row_and_ranks_checked() {
    let net = toy_cpu(ToyNet::Good);
    let parts = ToyParts::good();
    let r = parts.refinement();
    let jobs = jobs_of(&net, &parts, &r);
    let g = gen("toy", &Limits::default(), &jobs).unwrap();
    let ids: Vec<&str> = g.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "gate/toy/inv/z_low/base",
            "gate/toy/inv/z_low/step",
            "gate/toy/inv/lat_clear/base",
            "gate/toy/inv/lat_clear/step",
            RESET2,
            REFINE
        ]
    );
    let refine: &Row = g.rows.last().unwrap();
    assert_eq!(refine.kind, Some(RowKind::Refine));
    assert_eq!(refine.k, Some(2));
    assert_eq!(refine.label, LABEL_REFINE_OBS);
    assert_eq!(refine.inv.as_deref(), Some(INV));
    assert_eq!(refine.reset.as_deref(), Some(RESET2));
    // (a), 1 Boundary conjunct, 2 Inv conjuncts, (b'), 2 abs fields, 2 observed ports.
    assert_eq!(refine.conj_controls, Some((9, 9)));
    assert!(refine.witness);
    assert!(refine.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    assert_eq!(
        refine.cites,
        [
            "gate/toy/inv/lat_clear/base",
            "gate/toy/inv/lat_clear/step",
            "gate/toy/inv/z_low/base",
            "gate/toy/inv/z_low/step",
            RESET2
        ]
    );
    assert_eq!(
        rung_of(refine),
        Rung::Tested,
        "read alone, a citing row is tested"
    );
    let rr = hw_proof::rungs(&g.rows);
    assert_eq!(*rr.last().unwrap(), Rung::Checked);
    let second: &Row = &g.rows[g.rows.len() - 2];
    assert_eq!(second.kind, Some(RowKind::ResetSecondForm));
    assert_eq!(second.k, None);
    assert_eq!(
        second.conj_controls,
        Some((4, 4)),
        "Boundary, 2 Inv, Init_A"
    );
    assert!(!second.supports_isa_equivalence(&[], &["rom"], &["rst"]));
    // The line carries the refine fields and no forbidden word; check regenerates it.
    let line = refine.render().unwrap();
    assert!(line.contains(" iface K=2,boundary="), "{line}");
    assert!(line.contains(",bonly=phase0:"), "{line}");
    assert!(
        line.contains(",mem=1 inv gate/toy/inv reset gate/toy/reset2 "),
        "{line}"
    );
    assert!(line.contains(" kind refine bounded - cites "), "{line}");
    check("toy", &Limits::default(), &jobs, &g.text).unwrap();
    // Deterministic: a second run prints the same bytes.
    assert_eq!(gen("toy", &Limits::default(), &jobs).unwrap().text, g.text);
}

#[test]
fn the_oracle_agrees_the_correct_design_holds_and_each_bad_one_does_not() {
    assert!(toy_oracle_exhaustive(&toy_cpu(ToyNet::Good)).is_empty());
    for v in [
        ToyNet::AddrZero,
        ToyNet::AddrXorLat,
        ToyNet::NeverFinishes,
        ToyNet::PcNoSkip,
        ToyNet::AccIgnoresLat,
    ] {
        assert!(
            !toy_oracle_exhaustive(&toy_cpu(v)).is_empty(),
            "{v:?} violates the refinement"
        );
    }
    // PhaseNoReset is a bug of the *reset* claim only.
    assert!(toy_oracle_exhaustive(&toy_cpu(ToyNet::PhaseNoReset)).is_empty());
}

#[test]
fn a_larger_bound_than_needed_and_a_one_clock_bound_behave() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // K = 3: the instruction still ends at clock 2, `done_2` is constant 1.
    let r = Refinement::new(&p.isa, TOY_SRC, 3)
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
    let rep = run(&net, &r).unwrap();
    assert_eq!(rep.rows[0].k, Some(3));
    // K = 1: a 2-byte instruction does not finish within the bound: (a) is violated.
    let r = Refinement::new(&p.isa, TOY_SRC, 1)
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
    let c = cex(run(&net, &r));
    assert!(
        c.groups.iter().any(|g| g.starts_with("(a)")),
        "{:?}",
        c.groups
    );
    assert_eq!(c.i.len(), 5, "one clock of inputs");
}

// ------------------------------------------------------------ the bad examples (SAT) --

/// Every netlist bad example: SAT, a named obligation, and a counterexample the cycle model
/// replays as a violation of the same obligation.
#[test]
fn every_netlist_bad_example_is_sat_and_the_cycle_model_replays_it() {
    let table: [(ToyNet, &str); 5] = [
        (ToyNet::AddrZero, "(d) observed port addr"),
        (ToyNet::AddrXorLat, "(d) observed port addr"),
        (ToyNet::NeverFinishes, "(b) Boundary conjunct phase0"),
        (ToyNet::PcNoSkip, "(c) abs field pc"),
        (ToyNet::AccIgnoresLat, "(c) abs field acc"),
    ];
    let p = ToyParts::good();
    let r = p.refinement();
    for (v, group) in table {
        let net = toy_cpu(v);
        let c = cex(run(&net, &r));
        assert!(
            c.groups.iter().any(|g| g.starts_with(group)),
            "{v:?}: {:?}",
            c.groups
        );
        // The point is inside the premise and the cycle model sees a violation.
        let viol = toy_oracle(&net, &c.s, &c.i)
            .unwrap_or_else(|| panic!("{v:?}: the counterexample is outside the premise"));
        assert!(!viol.is_empty(), "{v:?}: the cycle model sees no violation");
        let tag = &group[..3];
        assert!(viol.contains(&tag), "{v:?}: {viol:?} lacks {tag}");
        assert_eq!(c.claim, REFINE);
        assert_eq!(c.i.len(), 10, "two clocks of five inputs");
        assert_eq!(c.s.len(), 11);
    }
}

#[test]
fn address_equal_to_pc_xor_rom_is_refused_structurally_and_the_latched_variant_is_sat() {
    // The ROM byte of the same clock in the address cone: the free-input cut would hide a
    // combinational loop through the memory. No solver involved: HW10.
    let p = ToyParts::good();
    let r = p.refinement();
    finding(
        run(&toy_cpu(ToyNet::AddrXorRom), &r),
        Code::Hw10,
        "the cone of memory port addr contains the data input",
    );
    // Declaring no data input does not escape the rule: a memory port needs one (every input is
    // classified, but as control: the rule has nothing to check against).
    let no_data = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .reset_input("rst")
        .control_input("rom");
    finding(
        run(&toy_cpu(ToyNet::Good), &no_data),
        Code::Hw10,
        "declares no data input",
    );
    // The same claim with the data input declared is accepted by the structural checks.
    let with_data = p.refinement();
    assert!(run(&toy_cpu(ToyNet::Good), &with_data).is_ok());
    // The latched variant: `addr = (pc + phase) xor lat` has no same-clock data input in its
    // cone (lat is a state bit), so the structural rule passes and (d) is SAT: at clock 2
    // `lat` holds the first byte's payload.
    let net = toy_cpu(ToyNet::AddrXorLat);
    let c = cex(run(&net, &r));
    assert!(
        c.groups.iter().any(|g| g.starts_with("(d)")),
        "{:?}",
        c.groups
    );
    assert!(c.i[4], "a two-byte instruction: lat is non-zero at clock 2");
}

#[test]
fn a_boundary_on_a_stuck_flop_is_caught_by_the_mid_state_obligation() {
    // `z` is a hold register that is always 0: `Boundary = !z` holds at every state, so a
    // mid-instruction state is taken for a boundary. Inv carries `phase = 0` so that nothing
    // else can fail: the only violated obligation is (b').
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("z_is_zero", &p.zlow)
        .inv(&p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    let c = cex(run(&net, &r));
    assert_eq!(c.groups.len(), 1, "{:?}", c.groups);
    assert!(c.groups[0].starts_with("(b')"), "{:?}", c.groups);
    // The point is a two-byte instruction (b3 of the first byte). The NETLIST is right (the
    // oracle, which knows the true boundary `phase = 0`, finds nothing): it is the claim's
    // Boundary that is wrong, and the cycle model shows how: after clock 1 the stuck flop
    // still reads 0, so the claimed Boundary holds in the middle of the instruction.
    assert!(c.i[4], "rom[3] of clock 1");
    assert_eq!(toy_oracle(&net, &c.s, &c.i).unwrap(), Vec::<&str>::new());
    let mut m = hnl_flat::Machine::new(&net).unwrap();
    m.set_state(&c.s).unwrap();
    let mut ins = vec![false];
    ins.extend_from_slice(&c.i[..5]);
    m.step(&ins).unwrap();
    assert!(m.state()[9], "the machine is mid-instruction (phase 1)");
    assert!(
        !m.state()[10],
        "yet the claimed Boundary (z = 0) holds there"
    );
}

#[test]
fn a_specification_that_is_wrong_is_found_in_the_right_place() {
    let net = toy_cpu(ToyNet::Good);
    let table: [(ToyBug, &str); 3] = [
        (ToyBug::StepWrong, "(c) abs field acc"),
        (ToyBug::ObsWrongAddr, "(d) observed port addr"),
        (ToyBug::DoneAlways, "(b) Boundary conjunct phase0"),
    ];
    for (bug, group) in table {
        let p = ToyParts::new(ToyIsa::with_bug(bug));
        let r = p.refinement();
        let c = cex(run(&net, &r));
        assert!(
            c.groups.iter().any(|g| g.starts_with(group)),
            "{bug:?}: {:?}",
            c.groups
        );
        // The same netlist is right: the cycle model sees no violation against the true ISA.
        assert_eq!(toy_oracle(&net, &c.s, &c.i).unwrap(), Vec::<&str>::new());
    }
}

#[test]
fn a_netlist_that_never_finishes_fails_where_the_instruction_ends() {
    let net = toy_cpu(ToyNet::NeverFinishes);
    let p = ToyParts::good();
    let c = cex(run(&net, &p.refinement()));
    assert!(c.groups[0].starts_with("(b)"), "{:?}", c.groups);
    // Replayed: after clock 2 the phase flop is still 1.
    let mut m = hnl_flat::Machine::new(&net).unwrap();
    m.set_state(&c.s).unwrap();
    for k in 0..2 {
        let mut ins = vec![false];
        ins.extend_from_slice(&c.i[5 * k..5 * k + 5]);
        m.step(&ins).unwrap();
    }
    assert!(m.state()[9], "phase never returns to 0");
}

#[test]
fn the_second_form_of_reset_finds_a_flop_that_reset_does_not_clear() {
    let net = toy_cpu(ToyNet::PhaseNoReset);
    let p = ToyParts::good();
    let r = p.refinement();
    let c = cex(run2(&net, &r));
    assert!(
        c.groups
            .iter()
            .any(|g| g.starts_with("(b) Boundary conjunct phase0")),
        "{:?}",
        c.groups
    );
    // Replay: from the counterexample state, one clock with reset asserted does not reach
    // a boundary state.
    let mut m = hnl_flat::Machine::new(&net).unwrap();
    m.set_state(&c.s).unwrap();
    let mut ins = vec![false];
    ins.extend_from_slice(&c.i);
    assert!(ins[1], "rst is asserted");
    m.step(&ins).unwrap();
    assert!(m.state()[9], "phase survives the reset clock");
    // The refinement of the same netlist holds: it starts from boundary states only.
    assert!(run(&net, &r).is_ok());
    // And a good netlist passes the second form with all four conjunct controls.
    let ok = run2(&toy_cpu(ToyNet::Good), &r).unwrap();
    assert_eq!(ok.rows[0].conj_controls, Some((4, 4)));
    assert_eq!(ok.rows[0].kind, Some(RowKind::ResetSecondForm));
    assert!(matches!(
        ok.rows[0].control,
        ControlKind::Sat | ControlKind::SatResetNetwork
    ));
}

#[test]
fn a_wrong_init_is_a_counterexample_of_the_second_form_only() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::new(ToyIsa::with_bug(ToyBug::InitWrong));
    let r = p.refinement();
    let c = cex(run2(&net, &r));
    assert_eq!(c.groups, ["Init_A holds after the reset clock"]);
    assert!(
        run(&net, &r).is_ok(),
        "the refine claim does not read Init_A"
    );
}

// ----------------------------------------------------------------- structural HW10 --

#[test]
fn a_dropped_state_flop_is_hw10() {
    let p = ToyParts::good();
    let abs = AbsMap::new()
        .field_range("pc", 6, 3)
        .field_range("acc", 0, 3)
        .control(&[3, 4, 5, 9]);
    finding(
        run(&toy_cpu(ToyNet::Good), &with_abs(&p, abs.clone())),
        Code::Hw10,
        "state bits 10 are in no role",
    );
    finding(
        run2(&toy_cpu(ToyNet::Good), &with_abs(&p, abs)),
        Code::Hw10,
        "state bits 10 are in no role",
    );
}

#[test]
fn a_d_bit_read_by_abs_is_hw10() {
    let p = ToyParts::good();
    let abs = AbsMap::new()
        .field_range("pc", 6, 3)
        .field_range("acc", 0, 3)
        .control(&[3, 4, 5, 9, 10])
        .dont_care(&[0]);
    finding(
        run(&toy_cpu(ToyNet::Good), &with_abs(&p, abs)),
        Code::Hw10,
        "a D bit may not be in the cone of abs",
    );
}

#[test]
fn a_spec_field_mapped_twice_or_not_at_all_or_too_wide_is_hw10() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let base = || AbsMap::new().control(&[3, 4, 5, 9, 10]);
    finding(
        run(
            &net,
            &with_abs(
                &p,
                base()
                    .field_range("pc", 6, 3)
                    .field_range("acc", 0, 3)
                    .field_range("pc", 6, 3),
            ),
        ),
        Code::Hw10,
        "is mapped twice",
    );
    // Two different fields reading one state bit.
    finding(
        run(
            &net,
            &with_abs(&p, base().field_range("pc", 6, 3).field("acc", &[0, 1, 6])),
        ),
        Code::Hw10,
        "feeds two specification field bits",
    );
    finding(
        run(&net, &with_abs(&p, base().field_range("pc", 6, 3))),
        Code::Hw10,
        "is not mapped",
    );
    finding(
        run(
            &net,
            &with_abs(&p, base().field_range("pc", 6, 3).field_range("acc", 0, 2)),
        ),
        Code::Hw10,
        "bits wide",
    );
    finding(
        run(
            &net,
            &with_abs(
                &p,
                base()
                    .field_range("pc", 6, 3)
                    .field_range("acc", 0, 3)
                    .field_range("ghost", 3, 1),
            ),
        ),
        Code::Hw10,
        "names",
    );
    // A bit that is out of range.
    finding(
        run(
            &net,
            &with_abs(
                &p,
                AbsMap::new()
                    .field_range("pc", 6, 3)
                    .field_range("acc", 0, 3)
                    .control(&[3, 4, 5, 9, 10, 11]),
            ),
        ),
        Code::Hw10,
        "",
    );
}

#[test]
fn a_non_causal_done_obs_or_ext_is_hw10() {
    let net = toy_cpu(ToyNet::Good);
    for (bug, needle) in [
        (ToyBug::DoneReadsFuture, "done_1 is not causal"),
        (ToyBug::ObsReadsNow, "obs_1"),
        (ToyBug::ExtReadsFuture, "ext for clock 1 is not causal"),
    ] {
        let p = ToyParts::new(ToyIsa::with_bug(bug));
        let r = p.refinement();
        finding(run(&net, &r), Code::Hw10, needle);
    }
}

#[test]
fn env_and_rst_that_read_state_and_boundary_or_inv_that_read_inputs_are_hw10() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let st = ReadsState;
    let r = p.refinement().env("gate/toy/env", &st);
    finding(
        run(&net, &r),
        Code::Hw10,
        "Env and Rst are predicates over the input bits",
    );
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .rst(&st)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    finding(
        run(&net, &r),
        Code::Hw10,
        "Env and Rst are predicates over the input bits",
    );
    // Boundary reading an input port (port 1 = rst).
    let inp = InputLow(1);
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("reads_input", &inp)
        .inv(&p.zlow)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    finding(
        run(&net, &r),
        Code::Hw10,
        "Boundary and Inv are predicates over state bits only",
    );
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&inp)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    finding(
        run(&net, &r),
        Code::Hw10,
        "Boundary and Inv are predicates over state bits only",
    );
}

#[test]
fn a_claim_missing_an_ingredient_is_hw10() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // No abs.
    finding(
        run(
            &net,
            &bare(&p)
                .boundary("phase0", &p.phase0)
                .inv(&p.zlow)
                .rst(&p.rst),
        ),
        Code::Hw10,
        "no abstraction map",
    );
    // No Rst.
    finding(
        run(
            &net,
            &bare(&p)
                .abs(toy_abs())
                .boundary("phase0", &p.phase0)
                .inv(&p.zlow),
        ),
        Code::Hw10,
        "no reset predicate",
    );
    // No Boundary, no Inv.
    finding(
        run(&net, &bare(&p).abs(toy_abs()).inv(&p.zlow).rst(&p.rst)),
        Code::Hw10,
        "no Boundary conjunct",
    );
    finding(
        run(
            &net,
            &bare(&p)
                .abs(toy_abs())
                .boundary("phase0", &p.phase0)
                .rst(&p.rst),
        ),
        Code::Hw10,
        "no Inv conjunct",
    );
    // K = 0.
    let r = Refinement::new(&p.isa, TOY_SRC, 0)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .rst(&p.rst);
    finding(run(&net, &r), Code::Hw10, "bound K of at least 1");
    // A Boundary name that would forge the iface field, and a repeated name.
    for name in ["a:b", "a+b", "a,b", "a=b", "has space", ""] {
        let r = Refinement::new(&p.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary(name, &p.phase0)
            .inv(&p.zlow)
            .rst(&p.rst)
            .observe_memory("addr")
            .observe("acc")
            .ignore_output("ph")
            .data_input("rom")
            .reset_input("rst");
        assert_eq!(
            run(&net, &r).unwrap_err().code(),
            Some(Code::Hw10),
            "{name:?}"
        );
    }
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("same", &p.phase0)
        .boundary("same", &p.zlow)
        .inv(&p.zlow)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    finding(run(&net, &r), Code::Hw10, "same name");
}

#[test]
fn every_output_port_must_be_classified_and_every_declaration_must_name_a_port() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let mk = || {
        Refinement::new(&p.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &p.phase0)
            .inv(&p.zlow)
            .rst(&p.rst)
            .data_input("rom")
            .reset_input("rst")
    };
    // `ph` is nobody's: a port nobody mentioned would be silently unobserved.
    finding(
        run(&net, &mk().observe_memory("addr").observe("acc")),
        Code::Hw10,
        "output port ph is not classified",
    );
    finding(
        run(
            &net,
            &mk()
                .observe_memory("addr")
                .observe("acc")
                .ignore_output("ph")
                .ignore_output("ph"),
        ),
        Code::Hw10,
        "more output port declarations",
    );
    finding(
        run(
            &net,
            &mk()
                .observe_memory("addr")
                .observe("acc")
                .observe("ph")
                .observe("ph"),
        ),
        Code::Hw10,
        "more output port declarations",
    );
    finding(
        run(
            &net,
            &mk()
                .observe_memory("nope")
                .observe("acc")
                .ignore_output("ph"),
        ),
        Code::Hw10,
        "no such output",
    );
    finding(
        run(
            &net,
            &mk()
                .observe_memory("addr")
                .observe("addr")
                .ignore_output("ph"),
        ),
        Code::Hw10,
        "classified twice",
    );
    finding(
        run(
            &net,
            &mk()
                .observe_memory("addr")
                .observe("acc")
                .ignore_output("ph")
                .data_input("nope"),
        ),
        Code::Hw10,
        "no such input",
    );
    finding(
        run(
            &net,
            &mk()
                .observe_memory("addr")
                .observe("acc")
                .ignore_output("ph")
                .data_input("rom")
                .reset_input("rst"),
        ),
        Code::Hw10,
        "declared twice",
    );
}

#[test]
fn a_claim_without_memory_observations_is_labelled_and_never_an_isa_basis() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // `addr` is ignored: nothing the netlist drives to the ROM is checked.
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .ignore_output("addr")
        .observe("acc")
        .ignore_output("ph");
    // `obs` of the machine still returns two values, but only `acc` is observed: the shape
    // of `obs` is checked against the observed ports, so this is refused (HW10), not run
    // with a silently misaligned comparison.
    let e = run(&net, &r).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("obs"), "{e}");
}

#[test]
fn a_no_observation_row_carries_the_label_that_says_so() {
    // A machine with no memory port at all: the netlist has only the accumulator out.
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::new(ToyIsa::good());
    // Observe `addr` as an OPTIONAL pin (not a memory port): it is compared, but the claim
    // does not say it is the ROM address, so the row is not an ISA basis.
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe("addr")
        .observe("acc")
        .ignore_output("ph");
    let rep = run(&net, &r).unwrap();
    let row = &rep.rows[0];
    assert_eq!(row.label, LABEL_REFINE_NO_OBS);
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    assert_eq!(row.kind, Some(RowKind::Refine));
    // The same claim with the memory declaration carries the other label.
    let ok = run(&net, &p.refinement()).unwrap();
    assert_eq!(ok.rows[0].label, LABEL_REFINE_OBS);
    // A row straight from `prove` is not closed (it states an inv and a reset nobody
    // resolved): only the row the closure emitted is a basis.
    assert!(!ok.rows[0].supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    let good = p.refinement();
    let jobs = jobs_of(&net, &p, &good);
    let g = gen("toy", &Limits::default(), &jobs).unwrap();
    let closed = g.rows.last().unwrap();
    assert!(closed.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    // The consumer must name the cut memory's ports: an empty list is refused, not waved
    // through (the row would otherwise be taken at its own word for what "memory" is).
    assert!(!closed.supports_isa_equivalence(&[], &["rom"], &["rst"]));
    assert!(!closed.supports_isa_equivalence(&["addr"], &[], &["rst"]));
    assert!(!closed.supports_isa_equivalence(&[], &[], &["rst"]));
    assert!(
        !closed.supports_isa_equivalence(&["addr", "rom_addr"], &["rom"], &["rst"]),
        "a client that needs a port the row did not observe as memory"
    );
}

// -------------------------------------------------------------------- non-vacuity --

#[test]
fn an_empty_class_is_a_vacuity_finding_and_a_present_class_is_witnessed() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::new(ToyIsa::with_bug(ToyBug::EmptyClass));
    finding(
        run(&net, &p.refinement()),
        Code::Hw07,
        "the specification class long is empty",
    );
    // Two honest classes are witnessed and change the receipt (the spec digest names them).
    let honest = ToyParts::new(ToyIsa {
        bug: ToyBug::None,
        cases: true,
    });
    let with = run(&net, &honest.refinement()).unwrap();
    let without = run(&net, &ToyParts::good().refinement()).unwrap();
    assert_ne!(with.rows[0].spec, without.rows[0].spec);
}

#[test]
fn a_boundary_that_is_unsatisfiable_or_an_inv_that_excludes_everything_is_vacuous() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let never = Const(false);
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("never", &never)
        .inv(&p.zlow)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    finding(run(&net, &r), Code::Hw07, "Boundary is unsatisfiable");
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&never)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    finding(run(&net, &r), Code::Hw07, "Inv is unsatisfiable");
    // Boundary and Inv each satisfiable but jointly not.
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&StateHigh(9))
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    finding(run(&net, &r), Code::Hw07, "jointly unsatisfiable");
    // An environment that asserts reset at every clock leaves no run with NOT Rst.
    let always = Const(true);
    let r = p.refinement().env("gate/toy/env", &always);
    // Env true is fine ...
    assert!(run(&net, &r).is_ok());
    // ... an Env equal to Rst contradicts the NOT Rst of every clock.
    let r = p.refinement().env("gate/toy/env", &p.rst);
    finding(run(&net, &r), Code::Hw07, "not Rst");
    // A reset predicate that no input satisfies: the second form is vacuous.
    let never_rst = Const(false);
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .rst(&never_rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    finding(run2(&net, &r), Code::Hw07, "reset predicate");
}

// ----------------------------------------------------------------------------- limits --

#[test]
fn the_new_limits_are_validated_as_hw01_and_bound_the_work() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let claim = Claim::refine(REFINE, &r, INV, RESET2);
    // Above their ceilings.
    for l in [
        Limits {
            max_refine_k: hw_proof::limits::MAX_REFINE_K + 1,
            ..Limits::default()
        },
        Limits {
            max_refine_ands: hw_proof::limits::MAX_REFINE_ANDS_CEILING + 1,
            ..Limits::default()
        },
        Limits {
            max_obs_ports: hw_proof::limits::MAX_OBS_PORTS + 1,
            ..Limits::default()
        },
        Limits {
            max_cases: hw_proof::limits::MAX_CASES + 1,
            ..Limits::default()
        },
    ] {
        assert_eq!(
            prove(&claim, &net, &l).unwrap_err().code(),
            Some(Code::Hw01)
        );
        assert_eq!(l.validate().unwrap_err().code(), Some(Code::Hw01));
    }
    // K over the (valid) limit.
    let low = Limits {
        max_refine_k: 1,
        ..Limits::default()
    };
    low.validate().unwrap();
    finding(
        prove(&claim, &net, &low),
        Code::Hw01,
        "K = 2 is over the limit 1",
    );
    // A graph over the AND limit is refused before it is solved.
    let tiny = Limits {
        max_refine_ands: 50,
        ..Limits::default()
    };
    tiny.validate().unwrap();
    assert_eq!(
        prove(&claim, &net, &tiny).unwrap_err().code(),
        Some(Code::Hw01)
    );
    // Too many observed ports, too many classes.
    let few = Limits {
        max_obs_ports: 1,
        ..Limits::default()
    };
    finding(prove(&claim, &net, &few), Code::Hw01, "observed ports");
    let honest = ToyParts::new(ToyIsa {
        bug: ToyBug::None,
        cases: true,
    });
    let r2 = honest.refinement();
    let c2 = Claim::refine(REFINE, &r2, INV, RESET2);
    let one = Limits {
        max_cases: 1,
        ..Limits::default()
    };
    finding(prove(&c2, &net, &one), Code::Hw01, "specification classes");
    // And the K ceiling is a ceiling: K = 9 is refused whatever the limit says.
    let r9 = Refinement::new(&p.isa, TOY_SRC, 9)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .rst(&p.rst);
    assert_eq!(
        prove(
            &Claim::refine(REFINE, &r9, INV, RESET2),
            &net,
            &Limits::default()
        )
        .unwrap_err()
        .code(),
        Some(Code::Hw01)
    );
}

#[test]
fn a_budget_that_is_too_small_is_unknown_not_a_proof() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let l = Limits {
        max_conflicts: 0,
        ..Limits::default()
    };
    let e = prove(&Claim::refine(REFINE, &r, INV, RESET2), &net, &l);
    // With no conflicts allowed the solver may still finish by propagation; whatever it
    // says, it never says "proved" with a bad certificate: either a row or HW05.
    match e {
        Ok(rep) => assert_eq!(rep.rows.len(), 1),
        Err(f) => assert_eq!(f.code(), Some(Code::Hw05)),
    }
}

// --------------------------------------------------------------------- shell claims --

#[test]
fn the_shell_second_form_without_a_refinement_is_hw10() {
    let net = toy_cpu(ToyNet::Good);
    let shell = Claim::reset_second_form("gate/toy/reset2", "s");
    let e = prove(&shell, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("second form"), "{e}");
}

#[test]
fn a_comb_netlist_has_no_refinement() {
    let net = adder(4);
    let p = ToyParts::good();
    let r = p.refinement();
    let e = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
}

#[test]
fn a_wrapped_machine_carries_its_own_label_and_is_not_an_isa_equivalence_basis() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let plain = p.refinement();
    let wrapped = p.refinement().wrapped();
    let label_of = |r: &Refinement<'_>| {
        let jobs = jobs_of(&net, &p, r);
        let g = gen("toy", &Limits::default(), &jobs).unwrap();
        // The receipt re-derives byte for byte, label included.
        let again = hw_proof::check("toy", &Limits::default(), &jobs, &g.text).unwrap();
        assert_eq!(again.text, g.text);
        g.rows.last().unwrap().clone()
    };
    let (a, b) = (label_of(&plain), label_of(&wrapped));
    assert_eq!(a.label, LABEL_REFINE_OBS);
    assert_eq!(b.label, hw_proof::labels::LABEL_REFINE_WRAPPED);
    assert_eq!(hw_proof::labels::forbidden_word_in(&b.label), None);
    assert!(b
        .label
        .contains("the first-byte frame is stated by the client"));
    assert!(!b.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    assert!(a.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
}

//! The `reset-sync` brick of slice B9 on the proofs side: registration, the hostile parameter
//! corpus, each model sabotage rejected in every parameter set, **netlist** sabotage rejected by
//! the right model with a counterexample, and the structural lint of a reset synchroniser.

use brick_models::models::reset_sync::{Params, ResetModel};
use brick_proofs::bricks::reset_sync::Brick;
use brick_proofs::kit::{self, check_reset_synchroniser, BrickProof, Role};
use hnl_flat::{Cell, CellKind, FlatNetlist, FlopKind};
use hw_proof::{BrickKind, Claim, Failure, Job};

#[test]
fn registration() {
    assert_eq!(Brick.name(), "reset-sync");
    assert_eq!(Brick.kind(), BrickKind::Seq);
    assert!(
        Brick.invariants().is_empty(),
        "every state is a legal state"
    );
    assert!(!Brick.time_dependent());
    let sets = Brick.sets();
    assert_eq!(sets.len(), 2);
    assert_eq!(
        (sets[0].role, sets[0].params.as_str()),
        (Role::Real, "stages=3")
    );
    assert_eq!(
        (sets[1].role, sets[1].params.as_str()),
        (Role::Twin, "stages=2")
    );
    assert_eq!(sets[0].module, "reset_sync_s3");
    for s in &sets {
        for o in ["reset", "miter", "exhaustive"] {
            assert!(s.obligations.contains(&o.to_string()), "{o}");
        }
    }
    assert!(kit::registry(&[&Brick]).is_ok());
}

#[test]
fn hostile_parameter_strings_are_typed_errors() {
    for h in Brick.hostile() {
        assert!(Brick.build(&h).is_err(), "{h:?}");
    }
    for s in Brick.sets() {
        assert!(Brick.build(&s.params).is_ok());
        assert!(Brick.build(&format!("{};", s.params)).is_err());
    }
}

#[test]
fn every_model_sabotage_is_rejected_by_a_counterexample_in_every_set() {
    assert_eq!(
        Brick.sabotages(),
        [
            "release-async",
            "stage-short",
            "polarity-inverted",
            "assert-sync",
            "reset-missing"
        ]
    );
    for i in 0..Brick.sabotages().len() {
        let what = Brick.sabotages()[i].clone();
        let mut verdicts = Vec::new();
        let result = Brick.prove(Some(i), &mut |jobs: &[Job<'_>]| {
            for job in jobs {
                let r = hw_proof::prove(&job.claim, job.net, &kit::limits());
                verdicts.push((job.claim.id().to_string(), r.map(|_| ())));
            }
            Err(kit::refusal("probe finished"))
        });
        assert!(result.is_err());
        assert_eq!(verdicts.len(), 2, "one step claim per set");
        for (id, v) in verdicts {
            let err = v.expect_err(&format!("{what} accepted for {id}"));
            assert!(
                matches!(err, Failure::Counterexample(_)),
                "{what} {id}: {err}"
            );
        }
    }
    assert!(Brick.prove(Some(99), &mut |_| panic!("no engine")).is_err());
}

// ------------------------------------------------------------------------ netlist sabotage --

/// Bit 0 of the input port `rst_in` (id 2 is `clk`).
const RST: u32 = 3;

/// The `Q` id of flop `k`.
fn q(net: &FlatNetlist, k: usize) -> u32 {
    u32::try_from(net.first_flop_id()).unwrap() + k as u32
}

/// Whether the step claim of the right model finds a counterexample in `net`.
fn rejected(stages: u64, net: &FlatNetlist) -> bool {
    net.validate().expect("the mutant is still a netlist");
    let spec = ResetModel::new(Params { stages });
    let claim = Claim::step("gate/brick/test/mutant", "", &spec);
    match hw_proof::prove(&claim, net, &kit::limits()) {
        Ok(_) => false,
        Err(e) => {
            assert!(matches!(e, Failure::Counterexample(_)), "{e}");
            true
        }
    }
}

/// Append a cell and return its output id.  Cell ids follow the flop `Q` ids, so nothing else is
/// renumbered.
fn add_cell(net: &mut FlatNetlist, kind: CellKind, ins: &[u32]) -> u32 {
    let id = u32::try_from(net.first_cell_id()).unwrap() + net.cells.len() as u32;
    net.cells.push(Cell {
        kind,
        ins: ins.to_vec(),
    });
    id
}

/// The one mutant the step claim cannot see.  A middle stage that the assert misses is followed
/// by a stage the assert does reach, and in whole clocks the middle stage has taken the 0 from
/// its predecessor by the edge: the two machines are equal.  In a real chip a pulse shorter than a
/// clock would leave it set, so **only the structural lint** stands against this mutant.
const MIDDLE: &str = "assert-misses-a-middle-flop";

/// Every netlist mutant of the built `reset-sync`, with its name.
fn mutants(good: &FlatNetlist) -> Vec<(&'static str, FlatNetlist)> {
    let last = good.flops.len() - 1;
    let inverter_out = good.outputs[0].bits[0];
    let mut out = Vec::new();
    let mut put = |name, m| out.push((name, m));

    // the release taken straight from the input: rst_out = rst_in
    let mut m = good.clone();
    m.outputs[0].bits[0] = RST;
    put("release-combinational", m);

    // the release asynchronous: every flop also SETS as soon as rst_in falls
    let mut m = good.clone();
    let not_rst = add_cell(&mut m, CellKind::Not, &[RST]);
    for f in &mut m.flops {
        f.kind = FlopKind::DffRs;
        f.s = Some(not_rst);
    }
    put("release-sets-asynchronously", m);

    // one stage missing at the end: the inverter reads one flop early
    let mut m = good.clone();
    m.cells[0].ins[0] = q(&m, last - 1);
    put("stage-missing-at-the-end", m);

    // one stage missing in the middle: the last flop reads the one two back (or the constant)
    let mut m = good.clone();
    m.flops[last].d = if last >= 2 { q(&m, last - 2) } else { 1 };
    put("stage-bypassed", m);

    // reset polarity inverted: the reset pins read NOT rst_in
    let mut m = good.clone();
    let not_rst = add_cell(&mut m, CellKind::Not, &[RST]);
    for f in &mut m.flops {
        f.r = Some(not_rst);
    }
    put("reset-pin-inverted", m);

    // reset polarity inverted: assert SETS the chain
    let mut m = good.clone();
    for f in &mut m.flops {
        f.kind = FlopKind::DffS;
        f.s = f.r.take();
    }
    put("reset-becomes-set", m);

    // reset polarity inverted at the output: the inverter is missing
    let mut m = good.clone();
    m.outputs[0].bits[0] = q(&m, last);
    put("output-inverter-missing", m);

    // the assert does not reach one flop (each in turn)
    for k in 0..=last {
        let mut m = good.clone();
        m.flops[k].kind = FlopKind::Dff;
        m.flops[k].r = None;
        let name = if k == 0 || k == last {
            "assert-misses-an-end-flop"
        } else {
            MIDDLE
        };
        put(name, m);
    }

    // the chain fed with 0: the reset is never released
    let mut m = good.clone();
    m.flops[0].d = 0;
    put("never-released", m);

    // the input also reaches the output around the registers: rst_out = rst_in AND chain
    let mut m = good.clone();
    let and = add_cell(&mut m, CellKind::And2, &[RST, inverter_out]);
    m.outputs[0].bits[0] = and;
    put("release-gated-by-the-input", m);

    out
}

#[test]
fn netlist_mutants_are_rejected_by_the_lint_and_all_but_one_by_the_model() {
    for stages in [2usize, 3] {
        let good = Brick.build(&format!("stages={stages}")).unwrap();
        assert!(!rejected(stages as u64, &good));
        assert_eq!(check_reset_synchroniser(&good, stages), Ok(()));
        let all = mutants(&good);
        assert_eq!(all.len(), 9 + stages);
        for (name, m) in all {
            assert_eq!(
                rejected(stages as u64, &m),
                name != MIDDLE,
                "model: {name} {stages}"
            );
            assert!(
                check_reset_synchroniser(&m, stages).is_err(),
                "lint: {name} {stages}"
            );
        }
    }
}

#[test]
fn a_synchronous_assert_is_rejected() {
    // Plain flops with `D = previous AND NOT rst_in`: released on edges, but asserted on edges too.
    let good = Brick.build("stages=2").unwrap();
    let mut m = good.clone();
    let not_rst = add_cell(&mut m, CellKind::Not, &[RST]);
    let a0 = add_cell(&mut m, CellKind::And2, &[not_rst, 1]);
    let q0 = q(&m, 0);
    let a1 = add_cell(&mut m, CellKind::And2, &[not_rst, q0]);
    for (f, d) in m.flops.iter_mut().zip([a0, a1]) {
        f.kind = FlopKind::Dff;
        f.r = None;
        f.d = d;
    }
    assert!(rejected(2, &m));
    assert!(check_reset_synchroniser(&m, 2).is_err());
}

// ------------------------------------------------------------------------ the structural lint --

#[test]
fn the_lint_names_each_defect() {
    let good = Brick.build("stages=3").unwrap();
    let lint = |m: &FlatNetlist, want: &str| {
        let e = check_reset_synchroniser(m, 3).expect_err(want);
        assert!(e.contains(want), "{want}: {e}");
    };
    assert_eq!(check_reset_synchroniser(&good, 3), Ok(()));
    lint(&Brick.build("stages=2").unwrap(), "3 stages");

    let mut m = good.clone();
    add_cell(&mut m, CellKind::Not, &[RST]);
    lint(&m, "the only cell");

    let mut m = good.clone();
    m.flops[1].kind = FlopKind::Dff;
    m.flops[1].r = None;
    lint(&m, "assert does not reach flop 1");

    let mut m = good.clone();
    m.flops[2].clk = RST;
    lint(&m, "clock of flop 2");

    let mut m = good.clone();
    m.flops[0].d = RST;
    lint(&m, "D of flop 0");

    let mut m = good.clone();
    m.flops[2].d = q(&m, 0);
    lint(&m, "D of flop 2");

    let mut m = good.clone();
    m.outputs[0].bits[0] = RST;
    lint(&m, "inverted last stage");

    // an early stage seen outside the chain
    let mut m = good.clone();
    let mut extra = m.outputs[0].clone();
    extra.name = "peek".to_string();
    extra.bits[0] = q(&m, 0);
    m.outputs.push(extra);
    lint(&m, "exactly one output");

    // no such ports
    let mut m = good.clone();
    m.inputs[1].name = "reset".to_string();
    lint(&m, "no input port `rst_in`");
    let mut m = good.clone();
    m.inputs[0].name = "clock".to_string();
    lint(&m, "no input port `clk`");
    let mut m = good.clone();
    m.outputs[0].name = "r".to_string();
    lint(&m, "exactly one output");

    // fewer than two stages is never a synchroniser
    assert!(check_reset_synchroniser(&good, 1).is_err());
}

/// The external vote (`hnl-verilog-votes`, run locally) is about **this** module: its record names
/// the module digest of the real set's claim, and both the equivalence and the event simulation
/// (where `rst_in` moves with no clock edge) passed.  A changed netlist with a stale record fails
/// here.  The vote compares the emitted Verilog with the netlist's own reference; that the
/// netlist does the intended thing between edges is tested in `hnl-bricks-io`.
#[test]
fn the_verilog_vote_is_about_the_claimed_module() {
    let real = &Brick.sets()[0];
    let digest = kit::module_digest(&Brick.build(&real.params).unwrap()).unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hnl-verilog-votes/results")
        .join(format!("{}.json", real.module));
    let record = std::fs::read_to_string(&path).expect("the committed vote record");
    let hex = digest.strip_prefix("hnlf-sha256:").unwrap();
    assert!(record.contains(&format!("\"hnlf_sha256\": \"{hex}\"")));
    for vote in ["yosys_equiv", "icarus_sim"] {
        assert!(record.contains(&format!("\"{vote}\": {{\"outcome\": \"pass\"")));
    }
}

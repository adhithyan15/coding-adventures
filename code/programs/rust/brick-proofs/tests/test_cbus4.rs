//! The `cbus4` brick of slice B-cbus on the proofs side: registration, the hostile parameter
//! corpus, each model sabotage rejected in every parameter set, **netlist** sabotage rejected by
//! the right model, and the external vote about the claimed module.

use brick_models::models::cbus4::{MonitorModel, Params};
use brick_proofs::bricks::cbus4::Brick;
use brick_proofs::kit::{self, BrickProof, Role};
use hnl_flat::{Cell, CellKind, FlatNetlist, FlopKind};
use hw_proof::{BrickKind, Claim, Failure, Job};

#[test]
fn registration() {
    assert_eq!(Brick.name(), "cbus4");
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
        (Role::Real, "banks=4;data_w=4")
    );
    assert_eq!(
        (sets[1].role, sets[1].params.as_str()),
        (Role::Twin, "banks=2;data_w=1")
    );
    assert_eq!(sets[0].module, "cbus4_mon_b4_d4");
    // only the twin is small enough to enumerate
    assert!(!sets[0].obligations.contains(&"exhaustive".to_string()));
    for o in ["reset", "miter", "exhaustive"] {
        assert!(sets[1].obligations.contains(&o.to_string()), "{o}");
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
            "opa-decoded-during-src",
            "exec-ignored",
            "rom-read-dropped",
            "rom-during-src-allowed",
            "reset-missing",
            "not-sticky"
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

/// Whether the step claim of the right model finds a counterexample in the real instance `net`.
fn rejected(net: &FlatNetlist) -> bool {
    net.validate().expect("the mutant is still a netlist");
    let spec = MonitorModel::new(Params {
        banks: 4,
        data_w: 4,
    });
    let claim = Claim::step("gate/brick/test/mutant", "", &spec);
    match hw_proof::prove(&claim, net, &kit::limits()) {
        Ok(_) => false,
        Err(e) => {
            assert!(matches!(e, Failure::Counterexample(_)), "{e}");
            true
        }
    }
}

/// Another kind with the same number of inputs.
fn other_kind(k: CellKind) -> CellKind {
    match k {
        CellKind::Not => CellKind::Buf,
        CellKind::Buf => CellKind::Not,
        CellKind::And2 => CellKind::Or2,
        CellKind::And3 => CellKind::Or3,
        CellKind::And4 => CellKind::Or4,
        CellKind::Or2 => CellKind::And2,
        CellKind::Or3 => CellKind::And3,
        CellKind::Or4 => CellKind::And4,
        other => panic!("the monitor has no {other:?} cell"),
    }
}

/// Every single cell changed to its sibling kind: a design bug in one gate.  All are caught by the
/// real instance's miter.  (The full catalogue sweep is slice K4.)
#[test]
fn every_single_gate_swap_of_the_real_instance_is_rejected() {
    let good = Brick.build("banks=4;data_w=4").unwrap();
    assert!(!rejected(&good));
    for k in 0..good.cells.len() {
        let mut m = good.clone();
        let c: &Cell = &good.cells[k];
        m.cells[k].kind = other_kind(c.kind);
        assert!(
            rejected(&m),
            "cell {k} {:?} -> {:?}",
            c.kind,
            m.cells[k].kind
        );
    }
}

#[test]
fn named_netlist_sabotage_is_rejected() {
    let good = Brick.build("banks=4;data_w=4").unwrap();
    // each rule's flag silenced
    for k in 0..6 {
        let mut m = good.clone();
        m.outputs[0].bits[k] = 0;
        assert!(rejected(&m), "bad[{k}] tied to 0");
    }
    // the flags are not sticky: each flop takes this clock's foul only
    let mut m = good.clone();
    let bad = m.outputs[0].bits.clone();
    for (f, b) in m.flops.iter_mut().zip(&bad) {
        f.d = *b;
    }
    assert!(rejected(&m), "not sticky");
    // the flags forget their reset
    let mut m = good.clone();
    for f in &mut m.flops {
        f.kind = FlopKind::Dff;
        f.r = None;
    }
    assert!(rejected(&m), "no reset");
}

/// The external vote (`hnl-verilog-votes`, run locally) is about **this** module: its record names
/// the module digest of the real set's claim and every vote passed.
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

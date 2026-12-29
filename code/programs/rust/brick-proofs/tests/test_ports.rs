//! The three port bricks of slice B4 on the proofs side: registration, the hostile parameter
//! corpus, each model sabotage rejected in every parameter set, **netlist** sabotage rejected by
//! the right model with a counterexample, and the structural lint of an asynchronous pin.

use brick_models::models::{gpio, input_sync, port_latch};
use brick_proofs::bricks::{
    gpio as gpio_brick, input_sync as sync_brick, port_latch as latch_brick,
};
use brick_proofs::kit::{self, check_synchronised_input, BrickProof, Role};
use hnl_flat::{CellKind, FlatNetlist, FlopKind};
use hw_proof::{BrickKind, Claim, Failure, Job};

fn ports() -> [Box<dyn BrickProof>; 3] {
    [
        Box::new(latch_brick::Brick),
        Box::new(sync_brick::Brick),
        Box::new(gpio_brick::Brick),
    ]
}

#[test]
fn registration_of_the_three_bricks() {
    let names: Vec<String> = ports().iter().map(|b| b.name().to_string()).collect();
    assert_eq!(names, ["port-latch", "input-sync", "gpio"]);
    for b in ports() {
        assert_eq!(b.kind(), BrickKind::Seq);
        assert!(b.invariants().is_empty(), "every state is a legal state");
        assert!(!b.time_dependent());
        let sets = b.sets();
        // gpio has a second real set (width 3): its twin must be small enough for the sweep
        let want = if b.name() == "gpio" {
            vec![Role::Real, Role::Real, Role::Twin]
        } else {
            vec![Role::Real, Role::Twin]
        };
        let roles: Vec<Role> = sets.iter().map(|s| s.role).collect();
        assert_eq!(roles, want, "{}", b.name());
        // every set after the first is enumerated in its receipt
        for s in &sets[1..] {
            assert!(
                s.obligations.contains(&"exhaustive".to_string()),
                "{}",
                s.params
            );
        }
        for s in &sets {
            assert!(s.obligations.contains(&"reset".to_string()));
            assert!(s.obligations.contains(&"miter".to_string()));
        }
        assert!(kit::registry(&[b.as_ref()]).is_ok());
    }
    // the real gpio is past the enumeration bound, the other real instances are not
    assert!(!gpio_brick::Brick.sets()[0]
        .obligations
        .contains(&"exhaustive".to_string()));
    assert!(latch_brick::Brick.sets()[0]
        .obligations
        .contains(&"exhaustive".to_string()));
    assert_eq!(gpio_brick::Brick.sets()[0].module, "gpio_w4_d1");
    assert_eq!(latch_brick::Brick.sets()[0].module, "port_latch_w4_r1");
    assert_eq!(sync_brick::Brick.sets()[0].module, "input_sync_w4");
}

#[test]
fn hostile_parameter_strings_are_typed_errors() {
    for b in ports() {
        for h in b.hostile() {
            assert!(b.build(&h).is_err(), "{} {h:?}", b.name());
        }
        for s in b.sets() {
            assert!(b.build(&s.params).is_ok());
            assert!(b.build(&format!("{};", s.params)).is_err());
        }
    }
}

#[test]
fn every_model_sabotage_is_rejected_by_a_counterexample_in_every_set() {
    for b in ports() {
        for i in 0..b.sabotages().len() {
            let mut verdicts = Vec::new();
            let result = b.prove(Some(i), &mut |jobs: &[Job<'_>]| {
                for job in jobs {
                    let r = hw_proof::prove(&job.claim, job.net, &kit::limits());
                    verdicts.push((job.claim.id().to_string(), r.map(|_| ())));
                }
                Err(kit::refusal("probe finished"))
            });
            assert!(result.is_err());
            assert_eq!(verdicts.len(), b.sets().len(), "one step claim per set");
            for (id, v) in verdicts {
                let what = &b.sabotages()[i];
                let err = v.expect_err(&format!("{what} accepted for {id}"));
                assert!(
                    matches!(err, Failure::Counterexample(_)),
                    "{what} {id}: not a counterexample: {err}"
                );
            }
        }
        assert!(b.prove(Some(99), &mut |_| panic!("no engine")).is_err());
    }
}

// ------------------------------------------------------------------------ netlist sabotage --

/// The id of bit 0 of the input port `name`.
fn input_id(net: &FlatNetlist, name: &str) -> u32 {
    let mut id = 2;
    for p in &net.inputs {
        if p.name == name {
            return id;
        }
        id += p.width;
    }
    panic!("no port {name}");
}

fn output_index(net: &FlatNetlist, name: &str) -> usize {
    net.outputs.iter().position(|o| o.name == name).unwrap()
}

/// Run the step claim of `spec` against `net` and report whether the engine found a
/// counterexample.
fn rejected<S: hw_proof::Spec>(spec: &S, net: &FlatNetlist) -> bool {
    net.validate().expect("the mutant is still a netlist");
    let claim = Claim::step("gate/brick/test/mutant", "", spec);
    match hw_proof::prove(&claim, net, &kit::limits()) {
        Ok(_) => false,
        Err(e) => {
            assert!(matches!(e, Failure::Counterexample(_)), "{e}");
            true
        }
    }
}

#[test]
fn port_latch_netlist_mutants_are_rejected() {
    let p = port_latch::Params {
        width: 4,
        readback: true,
    };
    let good = latch_brick::Brick.build("readback=1;width=4").unwrap();
    let spec = port_latch::LatchModel::new(p);
    assert!(!rejected(&spec, &good));

    // write enable inverted: every mux takes its inputs the other way round
    let mut m = good.clone();
    let mut swapped = 0;
    for c in m.cells.iter_mut().filter(|c| c.kind == CellKind::Mux2) {
        c.ins.swap(0, 1);
        swapped += 1;
    }
    assert_eq!(swapped, 4);
    assert!(rejected(&spec, &m));

    // reset missing: plain flip-flops
    let mut m = good.clone();
    for f in &mut m.flops {
        f.kind = FlopKind::Dff;
        f.r = None;
    }
    assert!(rejected(&spec, &m));

    // readback returns the input instead of the latch
    let mut m = good.clone();
    let d = input_id(&m, "d");
    let rd = output_index(&m, "rd");
    for (k, bit) in m.outputs[rd].bits.iter_mut().enumerate() {
        *bit = d + k as u32;
    }
    assert!(rejected(&spec, &m));
}

#[test]
fn gpio_netlist_mutants_are_rejected() {
    let p = gpio::Params {
        width: 3,
        dir: true,
    };
    let good = gpio_brick::Brick.build("dir=1;width=3").unwrap();
    let spec = gpio::GpioModel::new(p);
    assert!(!rejected(&spec, &good));

    let out_bits = good.outputs[output_index(&good, "pin_out")].bits.clone();
    let pin = input_id(&good, "pin_in");

    // reading OUT returns the pin: rewire the OUT leg of the first read-mux level,
    // `MUX2(out, dir, a0)`, to pin_in
    let oe_bits = good.outputs[output_index(&good, "pin_oe")].bits.clone();
    let mut m = good.clone();
    let mut rewired = 0;
    for c in m.cells.iter_mut().filter(|c| c.kind == CellKind::Mux2) {
        for k in 0..3 {
            if c.ins[0] == out_bits[k] && c.ins[1] == oe_bits[k] {
                c.ins[0] = pin + k as u32;
                rewired += 1;
            }
        }
    }
    assert_eq!(rewired, 3);
    assert!(rejected(&spec, &m));

    // reset missing on the direction register only: the pins would drive before being told to
    let mut m = good.clone();
    let flops = m.flops.len();
    assert_eq!(flops, 12);
    for f in &mut m.flops[3..6] {
        f.kind = FlopKind::Dff;
        f.r = None;
    }
    assert!(rejected(&spec, &m));

    // the synchroniser bypassed: IN reads the raw pin
    let mut m = good.clone();
    let stage_two_q = u32::try_from(m.first_flop_id()).unwrap() + 9;
    let mut bypassed = 0;
    for c in &mut m.cells {
        for slot in &mut c.ins {
            if (stage_two_q..stage_two_q + 3).contains(slot) {
                *slot = pin + (*slot - stage_two_q);
                bypassed += 1;
            }
        }
    }
    assert_eq!(bypassed, 3);
    assert!(rejected(&spec, &m));
}

#[test]
fn input_sync_netlist_mutants_are_rejected() {
    let p = input_sync::Params { width: 4 };
    let good = sync_brick::Brick.build("width=4").unwrap();
    let spec = input_sync::SyncModel::new(p);
    assert!(!rejected(&spec, &good));

    // the pin wired straight to the output
    let mut m = good.clone();
    let pin = input_id(&m, "pin_in");
    for (k, bit) in m.outputs[0].bits.iter_mut().enumerate() {
        *bit = pin + k as u32;
    }
    assert!(rejected(&spec, &m));

    // only one stage: q taken from the first flop
    let mut m = good.clone();
    let q0 = u32::try_from(m.first_flop_id()).unwrap();
    for (k, bit) in m.outputs[0].bits.iter_mut().enumerate() {
        *bit = q0 + k as u32;
    }
    assert!(rejected(&spec, &m));

    // reset missing
    let mut m = good.clone();
    for f in &mut m.flops {
        f.kind = FlopKind::Dff;
        f.r = None;
    }
    assert!(rejected(&spec, &m));
}

// ------------------------------------------------------------------------ the structural lint --

#[test]
fn the_lint_accepts_the_built_synchroniser_and_gpio() {
    for net in [
        sync_brick::Brick.build("width=4").unwrap(),
        sync_brick::Brick.build("width=3").unwrap(),
        gpio_brick::Brick.build("dir=1;width=4").unwrap(),
    ] {
        assert_eq!(check_synchronised_input(&net, "pin_in"), Ok(()));
    }
}

#[test]
fn the_lint_rejects_a_direct_pin_in_every_shape() {
    let good = sync_brick::Brick.build("width=4").unwrap();
    let pin = input_id(&good, "pin_in");
    let q0 = u32::try_from(good.first_flop_id()).unwrap();
    let lint = |m: &FlatNetlist, want: &str| {
        let e = check_synchronised_input(m, "pin_in").expect_err(want);
        assert!(e.contains(want), "{e}");
    };

    // the pin drives an output port
    let mut m = good.clone();
    m.outputs[0].bits[0] = pin;
    lint(&m, "reaches an output port");

    // the pin is read by a cell
    let mut m = good.clone();
    m.cells.push(hnl_flat::Cell {
        kind: CellKind::Not,
        ins: vec![pin],
    });
    lint(&m, "reaches combinational logic");

    // one flop only: the first stage's Q reaches an output
    let mut m = good.clone();
    m.outputs[0].bits[0] = q0;
    lint(&m, "stage one of pin_in[0] reaches an output port");

    // one stage is read by logic before the second flop
    let mut m = good.clone();
    m.cells.push(hnl_flat::Cell {
        kind: CellKind::Not,
        ins: vec![q0],
    });
    lint(&m, "stage one of pin_in[0] reaches combinational logic");

    // the pin feeds two first stages
    let mut m = good.clone();
    m.flops[1].d = pin;
    lint(&m, "is the D of 2");

    // the pin reaches no flop at all
    let mut m = good.clone();
    m.flops[0].d = 0;
    lint(&m, "is the D of 0");

    // the pin used as a reset
    let mut m = good.clone();
    m.flops[4].r = Some(pin);
    lint(&m, "clock, reset or set");

    // a flop that feeds itself
    let mut m = good.clone();
    m.flops[0].d = q0;
    m.flops[4].d = pin;
    assert!(check_synchronised_input(&m, "pin_in").is_err());

    assert!(check_synchronised_input(&good, "nothing").is_err());
}

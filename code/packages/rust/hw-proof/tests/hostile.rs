//! Hostile and degenerate inputs: nothing panics, every bound is a clean refusal.

mod common;
use common::*;
use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort};
use hw_proof::mutate::{catalogue, cone_cells};
use hw_proof::{prove, BvDomain, Claim, Code, Failure, Kind, Limits, Pred, Spec, SpecIo, SpecOut};

fn code(r: Result<hw_proof::Report, Failure>) -> Option<Code> {
    r.unwrap_err().code()
}

/// A spec that returns `n` copies of input port 0 as outputs.
struct Wires(usize);
impl Spec for Wires {
    fn eval<D: BvDomain>(&self, _: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        SpecOut {
            outputs: vec![io.inputs[0].clone(); self.0],
            next: None,
        }
    }
}

fn inverter() -> FlatNetlist {
    FlatNetlist {
        top: "inv".into(),
        inputs: vec![InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![3],
        }],
        flops: vec![],
        cells: vec![Cell {
            kind: CellKind::Not,
            ins: vec![2],
        }],
        symbols: vec![],
    }
}

#[test]
fn a_zero_width_port_is_an_input_refusal_hw01() {
    let mut net = inverter();
    net.inputs[0].width = 0;
    assert_eq!(
        code(prove(
            &Claim::comb("gate/t/z", "s", &Wires(1)),
            &net,
            &Limits::default()
        )),
        Some(Code::Hw01)
    );
    let mut net = inverter();
    net.outputs[0].bits.clear();
    assert_eq!(
        code(prove(
            &Claim::comb("gate/t/z", "s", &Wires(0)),
            &net,
            &Limits::default()
        )),
        Some(Code::Hw01)
    );
}

#[test]
fn a_malformed_netlist_value_is_refused_not_trusted() {
    // A cell that reads a forward id (a combinational cycle), a flop with a second clock, an
    // output reading past the end: every one is HW01 before any CNF exists.
    let mut cyc = inverter();
    cyc.cells[0].ins = vec![3];
    let mut oob = inverter();
    oob.outputs[0].bits = vec![99];
    for net in [cyc, oob] {
        assert_eq!(
            code(prove(
                &Claim::comb("gate/t/z", "s", &Wires(1)),
                &net,
                &Limits::default()
            )),
            Some(Code::Hw01)
        );
        assert_eq!(
            hw_proof::obligation_cnf(
                &Claim::comb("gate/t/z", "s", &Wires(1)),
                &net,
                &Limits::default()
            )
            .unwrap_err()
            .code(),
            Some(Code::Hw01)
        );
    }
}

#[test]
fn a_design_with_no_outputs_has_nothing_to_compare_and_no_control() {
    let net = FlatNetlist {
        top: "none".into(),
        inputs: vec![InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![],
        flops: vec![],
        cells: vec![Cell {
            kind: CellKind::Not,
            ins: vec![2],
        }],
        symbols: vec![],
    };
    // The spec agrees there is nothing to compare; the miter is the constant false; and the
    // engine has no cell in any cone to sabotage, so there is no control: fail closed.
    let e = prove(
        &Claim::comb("gate/t/none", "s", &Wires(0)),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw06), "{e}");
    assert!(catalogue(&net, 256).is_empty());
    assert_eq!(cone_cells(&net), vec![false]);
    // A spec that returns an output the netlist does not have is a shape error.
    assert_eq!(
        code(prove(
            &Claim::comb("gate/t/none", "s", &Wires(1)),
            &net,
            &Limits::default()
        )),
        Some(Code::Hw10)
    );
}

#[test]
fn a_step_claim_without_flops_is_refused_and_a_flop_without_cells_is_fine() {
    assert_eq!(
        code(prove(
            &Claim::step("gate/t/z", "s", &Wires(1)),
            &inverter(),
            &Limits::default()
        )),
        Some(Code::Hw10)
    );
    // One flop, no cells: q <- a. State and input both exist; the next-state spec is `a`.
    let net = FlatNetlist {
        top: "reg".into(),
        inputs: vec![
            InputPort {
                name: "clk".into(),
                width: 1,
            },
            InputPort {
                name: "a".into(),
                width: 1,
            },
        ],
        outputs: vec![OutputPort {
            name: "q".into(),
            bits: vec![4],
        }],
        flops: vec![Flop {
            kind: FlopKind::Dff,
            d: 3,
            clk: 2,
            r: None,
            s: None,
        }],
        cells: vec![],
        symbols: vec![],
    };
    struct Reg;
    impl Spec for Reg {
        fn eval<D: BvDomain>(&self, _: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
            SpecOut {
                outputs: vec![io.state.clone()],
                next: Some(io.inputs[1].clone()),
            }
        }
    }
    // No cell to mutate and no flop with a sibling: no netlist control exists. Fail closed.
    let e = prove(
        &Claim::step("gate/t/reg", "s", &Reg),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw06), "{e}");
}

/// A specification that misuses an operation in a given way.
struct Misuse(u8);
impl Spec for Misuse {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let a = io.inputs[0].clone();
        match self.0 {
            // width mismatch
            0 => {
                let wide = d.constant(4, 0);
                let bad = d.add(&a, &wide);
                SpecOut {
                    outputs: vec![bad],
                    next: None,
                }
            }
            // wrong number of outputs
            1 => SpecOut {
                outputs: vec![a.clone(), a],
                next: None,
            },
            // wrong output width
            2 => SpecOut {
                outputs: vec![d.constant(3, 0)],
                next: None,
            },
            // a comb spec that returns a next state
            3 => SpecOut {
                outputs: vec![a.clone()],
                next: Some(a),
            },
            // too-wide constant
            4 => SpecOut {
                outputs: vec![d.constant(hw_proof::MAX_WIDTH + 5, 0)],
                next: None,
            },
            // slice outside the value
            _ => SpecOut {
                outputs: vec![d.slice(&a, 7, 0)],
                next: None,
            },
        }
    }
}

#[test]
fn a_misbehaving_specification_is_hw10_never_a_panic() {
    for kind in 0..6 {
        let e = prove(
            &Claim::comb("gate/t/m", "s", &Misuse(kind)),
            &inverter(),
            &Limits::default(),
        )
        .unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "kind {kind}: {e}");
    }
}

/// A step spec with a wrong or missing next state.
struct StepShape(u8);
impl Spec for StepShape {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let q = io.state.clone();
        let next = match self.0 {
            0 => None,
            _ => Some(d.constant(5, 0)),
        };
        SpecOut {
            outputs: vec![q],
            next,
        }
    }
}

#[test]
fn a_step_spec_with_a_missing_or_wrong_width_next_state_is_hw10() {
    for k in [0u8, 1] {
        let e = prove(
            &Claim::step("gate/t/c", "s", &StepShape(k)),
            &counter(),
            &Limits::default(),
        )
        .unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{k}: {e}");
    }
}

struct BadPred(u8);
impl Pred for BadPred {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        match self.0 {
            // 2 bits wide
            0 => d.constant(2, 3),
            // a misuse inside the predicate
            1 => {
                let w = d.constant(3, 0);
                d.and(&io.inputs[0], &w)
            }
            // grows the graph: a 16-bit sum of the first two ports, compared with zero
            _ => {
                let sum = d.add(&io.inputs[0], &io.inputs[1]);
                let zero = d.constant(16, 0);
                d.eq(&sum, &zero)
            }
        }
    }
}

#[test]
fn a_misbehaving_predicate_is_refused() {
    let net = inverter();
    for k in 0..2u8 {
        let p = BadPred(k);
        let claim = Claim::comb("gate/t/p", "s", &Wires(1)).with_env("gate/t/e", &p);
        assert_eq!(
            code(prove(&claim, &net, &Limits::default())),
            Some(Code::Hw10),
            "pred {k}"
        );
        // Used as an invariant on a design with state the same rules apply.
    }
    // Too large: the budget fault inside a predicate is HW01, not a misuse. The spec only
    // wires, so the predicate is what grows the graph past 30 ANDs.
    let net = {
        let mut b = hnl_builder::NetlistBuilder::new("wires");
        let a = b.input("a", 16);
        let c = b.input("b", 16);
        b.output_bus("y", &a);
        b.output_bus("z", &c);
        flat(b.finish().unwrap())
    };
    struct Wire2;
    impl Spec for Wire2 {
        fn eval<D: BvDomain>(&self, _: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
            SpecOut {
                outputs: vec![io.inputs[0].clone(), io.inputs[1].clone()],
                next: None,
            }
        }
    }
    let p = BadPred(2);
    let claim = Claim::comb("gate/t/p", "s", &Wire2).with_env("gate/t/e", &p);
    let tiny = Limits {
        max_ands: 30,
        ..Limits::default()
    };
    let e = prove(&claim, &net, &tiny).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    // The same claim at the default budget is fine (the environment is satisfiable).
    prove(&claim, &net, &Limits::default()).expect("holds under a satisfiable environment");
}

#[test]
fn an_oversized_miter_is_a_clean_hw01_in_both_places_it_can_be_caught() {
    // The specification itself grows past the budget (caught in the domain)...
    let net = adder(16);
    let spec = AdderSpec { w: 16, bug: false };
    let tiny = Limits {
        max_ands: 50,
        ..Limits::default()
    };
    let e = prove(&Claim::comb("gate/t/big", "s", &spec), &net, &tiny).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    assert!(e.to_string().contains("budget"), "{e}");
    // ...or the netlist alone is over it and the spec only wires (caught after the XORs).
    struct Pass(usize);
    impl Spec for Pass {
        fn eval<D: BvDomain>(&self, _: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
            SpecOut {
                outputs: vec![io.inputs[0].clone(); self.0],
                next: None,
            }
        }
    }
    let mut b = hnl_builder::NetlistBuilder::new("chain");
    let a = b.input("a", 8);
    let c = b.input("b", 8);
    let x = b.and_bus(&a, &c);
    b.output_bus("y", &x);
    let net = flat(b.finish().unwrap());
    let e = prove(
        &Claim::comb("gate/t/big", "s", &Pass(1)),
        &net,
        &Limits {
            max_ands: 9,
            ..Limits::default()
        },
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    // The same claim at the default budget is simply a counterexample (the spec is wrong).
    assert_eq!(
        code(prove(
            &Claim::comb("gate/t/big", "s", &Pass(1)),
            &net,
            &Limits::default()
        )),
        Some(Code::Hw03)
    );
}

#[test]
fn zero_candidates_allowed_is_no_control() {
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let l = Limits {
        max_candidates: 0,
        ..Limits::default()
    };
    assert_eq!(
        code(prove(&Claim::comb("gate/t/a", "s", &spec), &net, &l)),
        Some(Code::Hw06)
    );
}

#[test]
fn a_very_deep_chain_is_handled_without_recursion_on_a_small_stack() {
    // 20,000 inverters in series: an even count, so the output equals the input. Every walk in
    // the crate (import, cone, cone digest, Tseitin, mutation cone) is iterative; the thread
    // below has 128 KiB of stack, which a recursive walk of this depth would overflow.
    let n = 20_000usize;
    let cells: Vec<Cell> = (0..n)
        .map(|j| Cell {
            kind: CellKind::Not,
            ins: vec![if j == 0 { 2 } else { 3 + j as u32 - 1 }],
        })
        .collect();
    let net = FlatNetlist {
        top: "chain".into(),
        inputs: vec![InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![3 + n as u32 - 1],
        }],
        flops: vec![],
        cells,
        symbols: vec![],
    };
    let h = std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(move || {
            let cone = cone_cells(&net);
            assert!(cone.iter().all(|&c| c));
            assert_eq!(catalogue(&net, 256).len(), 256);
            let r = prove(
                &Claim::comb("gate/t/chain", "s", &Wires(1)),
                &net,
                &Limits::default(),
            )
            .unwrap();
            // Even chain: the output is the input; the miter folds to constant false.
            assert!(r.rows[0].label.contains("collapsed (constant-fold)"));
            r.rows.len()
        })
        .unwrap();
    assert_eq!(
        h.join().unwrap(),
        1,
        "no native form, so no full-domain row"
    );
}

#[test]
fn many_candidates_on_a_wide_design_stay_within_the_candidate_cap() {
    // 2,000 cells: the catalogue is cut at 256 no matter how big the cone is.
    let mut b = hnl_builder::NetlistBuilder::new("wide");
    let a = b.input("a", 1000);
    let c = b.input("b", 1000);
    let x = b.xor_bus(&a, &c);
    b.output_bus("y", &x);
    let net = flat(b.finish().unwrap());
    assert_eq!(catalogue(&net, 256).len(), 256);
    assert_eq!(
        catalogue(&net, usize::MAX).len(),
        1000 * 4,
        "xor: 1 sibling, 1 invert, 2 stuck per cell"
    );
    let _ = Kind::Comb;
}

#[test]
fn a_claim_reports_its_id_and_kind() {
    let spec = Wires(1);
    let c = Claim::comb("gate/t/x", "s", &spec);
    assert_eq!((c.id(), c.kind()), ("gate/t/x", Kind::Comb));
    let c = Claim::step("gate/t/y", "s", &spec);
    assert_eq!((c.id(), c.kind()), ("gate/t/y", Kind::Step));
}

#[test]
fn every_code_names_itself() {
    let names: Vec<&str> = Code::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(names.len(), 10);
    assert!(names.contains(&"HW02") && names.contains(&"HW10"));
    for c in Code::ALL {
        assert!(!c.meaning().is_empty());
    }
}

#[test]
fn a_dead_cell_and_a_shared_cell_in_the_cone() {
    // y = NOT(NOT(a)); a second NOT of `a` is dead; the inner NOT is reached once per reader.
    let net = FlatNetlist {
        top: "dead".into(),
        inputs: vec![InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![4, 4],
        }],
        flops: vec![],
        cells: vec![
            Cell {
                kind: CellKind::Not,
                ins: vec![2],
            },
            Cell {
                kind: CellKind::Not,
                ins: vec![3],
            },
            Cell {
                kind: CellKind::Not,
                ins: vec![2],
            },
        ],
        symbols: vec![],
    };
    assert_eq!(cone_cells(&net), vec![true, true, false]);
    assert!(catalogue(&net, 100)
        .iter()
        .all(|m| !format!("{m:?}").contains("cell: 2")));
}

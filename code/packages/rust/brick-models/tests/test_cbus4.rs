//! The `cbus4` monitor model on its own: the `BvDomain` form against the native form on every
//! state and input of the small instance and on many of the real one, directed cases, every wrong
//! model different from the right one, and the parameter bounds.

use brick_models::models::cbus4::{native, Fault, MonitorModel, MonitorRst, Params, RULES};
use hw_proof::{BvDomain, Concrete, NativeIo, Pred, Spec, SpecIo};

fn lanes(v: u64, n: usize) -> Vec<u64> {
    (0..n).map(|k| (v >> k) & 1).collect()
}

fn word(v: &[u64]) -> u64 {
    v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum()
}

/// The widths of the input ports.
fn widths(p: Params) -> [usize; 10] {
    let (b, d) = (p.banks as usize, p.data_w as usize);
    [1, 1, 1, 2 * d, 1, b, 4, d, d, 1]
}

/// Split the flat number `x` into the input ports, `clk` fixed to 0.
fn ports(p: Params, mut x: u64) -> Vec<u64> {
    widths(p)
        .iter()
        .enumerate()
        .map(|(i, &w)| {
            if i == 0 {
                return 0;
            }
            let v = x & ((1 << w) - 1);
            x >>= w;
            v
        })
        .collect()
}

fn run(m: &MonitorModel, inputs: &[u64], state: u64) -> (u64, u64, u64) {
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: widths(m.p)
            .iter()
            .zip(inputs)
            .map(|(&w, &v)| lanes(v, w))
            .collect(),
        state: lanes(state, RULES),
    };
    let out = m.eval(&mut d, &io);
    assert!(d.fault().is_none(), "{:?}", d.fault());
    assert_eq!(out.outputs.len(), 2);
    (
        word(&out.outputs[0]),
        word(&out.outputs[1]),
        word(&out.next.expect("sequential")),
    )
}

fn agree(p: Params, x: u64, state: u64) {
    let inputs = ports(p, x);
    let n = native(p)(&NativeIo {
        inputs: inputs.clone(),
        state,
    });
    let m = run(&MonitorModel::new(p), &inputs, state);
    assert_eq!((n.outputs[0], n.outputs[1], n.next), m, "{x:#x} {state}");
}

fn free_bits(p: Params) -> usize {
    widths(p).iter().sum::<usize>() - 1
}

#[test]
fn the_two_forms_agree_on_every_state_and_input_of_the_smallest_instance() {
    let p = Params {
        banks: 1,
        data_w: 1,
    };
    for x in 0..(1u64 << free_bits(p)) {
        for state in [0, 1, 0b101010, 63] {
            agree(p, x, state);
        }
    }
}

#[test]
fn the_two_forms_agree_on_many_clocks_of_the_real_instance() {
    let p = Params {
        banks: 4,
        data_w: 4,
    };
    let mut x: u64 = 0x1234_5678;
    for k in 0..40_000u64 {
        x = x.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(k);
        agree(p, x >> 5, x >> 40 & 63);
    }
}

#[test]
fn directed_clocks_name_their_rule() {
    let p = Params {
        banks: 4,
        data_w: 4,
    };
    let m = MonitorModel::new(p);
    // [clk, rst, strobe, src, rom, ram, opa, wdata, rdata, exec]
    let bad = |i: [u64; 10]| run(&m, &i, 0).0;
    assert_eq!(bad([0, 0, 0, 0, 0, 1, 9, 0, 5, 1]), 0); // RDM
    assert_eq!(bad([0, 0, 0, 0, 1, 0, 10, 0, 5, 1]), 0); // RDR
    assert_eq!(bad([0, 0, 1, 0x25, 0, 4, 9, 0, 0, 1]), 0); // SRC, opa free
    assert_eq!(bad([0, 0, 0, 0, 0, 1, 0, 0, 1, 1]), 1); // drives during WRM
    assert_eq!(bad([0, 0, 1, 0, 1, 1, 0, 0, 0, 1]), 0b010010); // cm_rom during SRC
    assert_eq!(bad([0, 0, 1, 0, 0, 0, 0, 0, 0, 1]), 0b000100);
    assert_eq!(bad([0, 0, 0, 0, 1, 0, 2, 0, 0, 0]), 0b001000);
    assert_eq!(bad([0, 0, 0, 0, 1, 0, 9, 0, 0, 1]), 0b100000);
    assert_eq!(bad([0, 1, 1, 0, 1, 0, 9, 0, 9, 0]), 0); // under reset
}

#[test]
fn every_wrong_model_differs_and_reset_is_input_one() {
    let p = Params {
        banks: 2,
        data_w: 1,
    };
    let right = MonitorModel::new(p);
    for fault in [
        Fault::OpaDecodedDuringSrc,
        Fault::ExecIgnored,
        Fault::RomReadDropped,
        Fault::RomDuringSrcAllowed,
        Fault::ResetMissing,
        Fault::NotSticky,
    ] {
        let wrong = MonitorModel::wrong(p, fault);
        let differs = (0..(1u64 << free_bits(p))).any(|x| {
            [0, 1, 63].iter().any(|&s| {
                let i = ports(p, x);
                run(&wrong, &i, s) != run(&right, &i, s)
            })
        });
        assert!(differs, "{fault:?}");
    }
    let mut d = Concrete::new();
    let mut inputs = vec![vec![0u64]; 10];
    inputs[1] = vec![1];
    let io = SpecIo {
        inputs,
        state: lanes(0, 6),
    };
    assert_eq!(MonitorRst.eval(&mut d, &io), vec![1]);
}

#[test]
fn parameters_are_bounded() {
    assert_eq!(
        Params {
            banks: 4,
            data_w: 4
        }
        .state_bits(),
        6
    );
    for (banks, data_w) in [(0, 1), (5, 1), (1, 0), (1, 5), (u64::MAX, 1)] {
        assert!(Params { banks, data_w }.check().is_err());
    }
}

#[test]
#[should_panic(expected = "out of range")]
fn an_out_of_range_model_is_refused() {
    MonitorModel::new(Params {
        banks: 0,
        data_w: 1,
    });
}

#[test]
#[should_panic(expected = "out of range")]
fn an_out_of_range_native_form_is_refused() {
    let _ = native(Params {
        banks: 1,
        data_w: 9,
    });
}

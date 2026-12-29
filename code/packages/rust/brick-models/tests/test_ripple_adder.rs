//! The model, run on its own: the `BvDomain` form against school arithmetic on every input of
//! small widths, the native form against the same, the two wrong models against the right one,
//! and the file list.

use brick_models::models::ripple_adder::{native, AdderModel, Fault, FILES, MAX_WIDTH, MIN_WIDTH};
use hw_proof::{BvDomain, Concrete, NativeIo, Spec, SpecIo};

/// Evaluate the `BvDomain` model on one `(a, b, cin)` with the concrete domain (64 patterns in
/// parallel, bit-sliced: pattern 0 is the one we set).
fn run(m: &AdderModel, a: u64, b: u64, cin: u64) -> (u64, u64) {
    let mut d = Concrete::new();
    let w = m.w;
    let lanes = |v: u64, n: usize| -> Vec<u64> { (0..n).map(|k| (v >> k) & 1).collect() };
    let io = SpecIo {
        inputs: vec![lanes(a, w), lanes(b, w), lanes(cin, 1)],
        state: Vec::new(),
    };
    let out = m.eval(&mut d, &io);
    assert!(d.fault().is_none(), "no domain fault");
    let word = |v: &Vec<u64>| -> u64 { v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum() };
    (word(&out.outputs[0]), word(&out.outputs[1]))
}

#[test]
fn the_bv_model_is_school_arithmetic_on_every_input() {
    for w in 1..=4usize {
        let m = AdderModel::new(w);
        for a in 0..(1u64 << w) {
            for b in 0..(1u64 << w) {
                for cin in 0..2u64 {
                    let total = a + b + cin;
                    assert_eq!(
                        run(&m, a, b, cin),
                        (total & ((1 << w) - 1), total >> w),
                        "w={w} a={a} b={b} cin={cin}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_native_model_agrees_with_the_bv_model() {
    for w in [1usize, 2, 4] {
        let f = native(w);
        let m = AdderModel::new(w);
        for a in 0..(1u64 << w) {
            for b in 0..(1u64 << w) {
                for cin in 0..2u64 {
                    let n = f(&NativeIo {
                        inputs: vec![a, b, cin],
                        state: 0,
                    });
                    assert_eq!((n.outputs[0], n.outputs[1]), run(&m, a, b, cin));
                    assert_eq!(n.next, 0);
                }
            }
        }
    }
}

#[test]
fn each_wrong_model_differs_from_the_right_one_somewhere() {
    let w = 3;
    let right = AdderModel::new(w);
    for fault in [Fault::CarryInInverted, Fault::CarryOutDropped] {
        let wrong = AdderModel::wrong(w, fault);
        let mut differs = false;
        for a in 0..8 {
            for b in 0..8 {
                for cin in 0..2 {
                    differs |= run(&right, a, b, cin) != run(&wrong, a, b, cin);
                }
            }
        }
        assert!(differs, "{fault:?} must be observable");
    }
    assert_eq!(AdderModel::wrong(w, Fault::None).fault, Fault::None);
}

#[test]
fn the_width_range_is_documented_and_the_file_list_is_the_file() {
    assert_eq!((MIN_WIDTH, MAX_WIDTH), (1, 32));
    // The widest native adder still fits its sum in a u64.
    let f = native(MAX_WIDTH);
    let max = (1u64 << MAX_WIDTH) - 1;
    let n = f(&NativeIo {
        inputs: vec![max, max, 1],
        state: 0,
    });
    assert_eq!((n.outputs[0], n.outputs[1]), (max, 1));
    // FILES holds this model's own text.
    assert_eq!(FILES.len(), 1);
    assert_eq!(FILES[0].0, "ripple_adder.rs");
    assert!(FILES[0].1.contains("pub const FILES"));
}

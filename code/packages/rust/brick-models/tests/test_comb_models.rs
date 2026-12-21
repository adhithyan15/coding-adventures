//! The combinational models, run on their own: each `BvDomain` form against school arithmetic (or
//! the plain statement of the block) on **every** input of small sizes, each native form against
//! the `BvDomain` form, each wrong model against the right one, and each file list.

use brick_models::models::{
    decoder, decrementer, equal, full_adder, incrementer, is_zero, mux_tree, subtractor,
};
use hw_proof::{BvDomain, Concrete, NativeIo, Spec, SpecIo};

/// Every input vector of ports with the given bit widths, in counting order.
fn all_inputs(widths: &[usize]) -> Vec<Vec<u64>> {
    let total: usize = widths.iter().sum();
    (0u64..(1u64 << total))
        .map(|n| {
            let mut shift = 0;
            widths
                .iter()
                .map(|&w| {
                    let v = (n >> shift) & ((1u64 << w) - 1);
                    shift += w;
                    v
                })
                .collect()
        })
        .collect()
}

/// Evaluate a `BvDomain` model on one input vector with the concrete domain (pattern 0 is ours).
fn run<S: Spec>(spec: &S, widths: &[usize], values: &[u64]) -> Vec<u64> {
    let mut d = Concrete::new();
    let inputs = widths
        .iter()
        .zip(values)
        .map(|(&w, &v)| (0..w).map(|k| (v >> k) & 1).collect::<Vec<u64>>())
        .collect();
    let io = SpecIo {
        inputs,
        state: Vec::new(),
    };
    let out = spec.eval(&mut d, &io);
    assert!(d.fault().is_none(), "no domain fault");
    out.outputs
        .iter()
        .map(|v| v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum())
        .collect()
}

/// The model must say `expected(values)` on every input, and its native form must agree.
fn check<S: Spec>(
    label: &str,
    spec: &S,
    native: impl Fn(&NativeIo) -> hw_proof::NativeOut,
    widths: &[usize],
    expected: impl Fn(&[u64]) -> Vec<u64>,
) {
    for values in all_inputs(widths) {
        let want = expected(&values);
        assert_eq!(run(spec, widths, &values), want, "{label} bv {values:?}");
        let n = native(&NativeIo {
            inputs: values.clone(),
            state: 0,
        });
        assert_eq!(n.outputs, want, "{label} native {values:?}");
        assert_eq!(n.next, 0);
    }
}

/// A wrong model must differ from the right one somewhere.
fn differs<S: Spec, T: Spec>(right: &S, wrong: &T, widths: &[usize]) -> bool {
    all_inputs(widths)
        .iter()
        .any(|v| run(right, widths, v) != run(wrong, widths, v))
}

#[test]
fn the_full_adder_model_counts_ones() {
    use full_adder::{native, Fault, FullAdderModel};
    let ws = [1, 1, 1];
    check("full-adder", &FullAdderModel::new(), native(), &ws, |v| {
        let t = v[0] + v[1] + v[2];
        vec![t & 1, t >> 1]
    });
    for f in [Fault::CarryInInverted, Fault::CarryOutDropped] {
        assert!(differs(
            &FullAdderModel::new(),
            &FullAdderModel::wrong(f),
            &ws
        ));
    }
    assert_eq!(FullAdderModel::wrong(Fault::None).fault, Fault::None);
    assert_eq!(FullAdderModel::default().fault, Fault::None);
    assert_eq!(full_adder::FILES[0].0, "full_adder.rs");
    assert!(full_adder::FILES[0].1.contains("pub const FILES"));
}

#[test]
fn the_incrementer_model_adds_the_carry_in() {
    use incrementer::{native, Fault, IncrementerModel};
    for w in 1..=4usize {
        let ws = [w, 1];
        let m = (1u64 << w) - 1;
        check(
            "incrementer",
            &IncrementerModel::new(w),
            native(w),
            &ws,
            |v| {
                let t = v[0] + v[1];
                vec![t & m, t >> w]
            },
        );
        for f in [Fault::CarryInIgnored, Fault::CarryOutDropped] {
            assert!(differs(
                &IncrementerModel::new(w),
                &IncrementerModel::wrong(w, f),
                &ws
            ));
        }
    }
    assert_eq!(IncrementerModel::wrong(2, Fault::None).fault, Fault::None);
    assert_eq!((incrementer::MIN_WIDTH, incrementer::MAX_WIDTH), (1, 32));
    // the widest native form still keeps its sum in a u64
    let n = incrementer::native(incrementer::MAX_WIDTH)(&NativeIo {
        inputs: vec![u64::from(u32::MAX), 1],
        state: 0,
    });
    assert_eq!(n.outputs, vec![0, 1]);
    assert_eq!(incrementer::FILES[0].0, "incrementer.rs");
}

#[test]
fn the_decrementer_model_subtracts_the_borrow_in() {
    use decrementer::{native, DecrementerModel, Fault};
    for w in 1..=4usize {
        let ws = [w, 1];
        let m = (1u64 << w) - 1;
        check(
            "decrementer",
            &DecrementerModel::new(w),
            native(w),
            &ws,
            |v| vec![v[0].wrapping_sub(v[1]) & m, u64::from(v[0] < v[1])],
        );
        for f in [Fault::BorrowInIgnored, Fault::BorrowOutDropped] {
            assert!(differs(
                &DecrementerModel::new(w),
                &DecrementerModel::wrong(w, f),
                &ws
            ));
        }
    }
    assert_eq!(DecrementerModel::wrong(2, Fault::None).fault, Fault::None);
    assert_eq!((decrementer::MIN_WIDTH, decrementer::MAX_WIDTH), (1, 32));
    assert_eq!(decrementer::FILES[0].0, "decrementer.rs");
}

#[test]
fn the_subtractor_model_is_school_subtraction() {
    use subtractor::{native, Fault, SubtractorModel};
    for w in 1..=3usize {
        let ws = [w, w, 1];
        let m = (1u64 << w) - 1;
        check(
            "subtractor",
            &SubtractorModel::new(w),
            native(w),
            &ws,
            |v| {
                vec![
                    v[0].wrapping_sub(v[1]).wrapping_sub(v[2]) & m,
                    u64::from(v[0] < v[1] + v[2]),
                ]
            },
        );
        for f in [Fault::BorrowInIgnored, Fault::BorrowOutInverted] {
            assert!(differs(
                &SubtractorModel::new(w),
                &SubtractorModel::wrong(w, f),
                &ws
            ));
        }
    }
    assert_eq!(SubtractorModel::wrong(2, Fault::None).fault, Fault::None);
    assert_eq!((subtractor::MIN_WIDTH, subtractor::MAX_WIDTH), (1, 32));
    assert_eq!(subtractor::FILES[0].0, "subtractor.rs");
}

#[test]
fn the_equal_model_compares_numbers() {
    use equal::{native, EqualModel, Fault};
    for w in 1..=3usize {
        let ws = [w, w];
        check("equal", &EqualModel::new(w), native(w), &ws, |v| {
            vec![u64::from(v[0] == v[1])]
        });
        for f in [Fault::Inverted, Fault::TopBitIgnored] {
            assert!(differs(&EqualModel::new(w), &EqualModel::wrong(w, f), &ws));
        }
    }
    assert_eq!(EqualModel::wrong(2, Fault::None).fault, Fault::None);
    assert_eq!((equal::MIN_WIDTH, equal::MAX_WIDTH), (1, 32));
    assert_eq!(equal::FILES[0].0, "equal.rs");
}

#[test]
fn the_is_zero_model_asks_whether_the_number_is_zero() {
    use is_zero::{native, Fault, IsZeroModel};
    for w in 1..=4usize {
        let ws = [w];
        check("is-zero", &IsZeroModel::new(w), native(w), &ws, |v| {
            vec![u64::from(v[0] == 0)]
        });
        for f in [Fault::Inverted, Fault::TopBitIgnored] {
            assert!(differs(
                &IsZeroModel::new(w),
                &IsZeroModel::wrong(w, f),
                &ws
            ));
        }
    }
    assert_eq!(IsZeroModel::wrong(2, Fault::None).fault, Fault::None);
    assert_eq!((is_zero::MIN_WIDTH, is_zero::MAX_WIDTH), (1, 32));
    assert_eq!(is_zero::FILES[0].0, "is_zero.rs");
}

#[test]
fn the_mux_model_indexes_the_inputs() {
    use mux_tree::{native, select_bits, Fault, MuxModel};
    for (n, w) in [(2usize, 1usize), (2, 2), (4, 1), (4, 2), (8, 1), (8, 2)] {
        let mut ws = vec![w; n];
        ws.push(select_bits(n));
        check("mux-tree", &MuxModel::new(n, w), native(n, w), &ws, |v| {
            vec![v[v[n] as usize]]
        });
        for f in [Fault::SelectReversed, Fault::FirstAlways] {
            assert!(differs(
                &MuxModel::new(n, w),
                &MuxModel::wrong(n, w, f),
                &ws
            ));
        }
    }
    assert_eq!(select_bits(16), 4);
    assert_eq!(MuxModel::wrong(2, 1, Fault::None).fault, Fault::None);
    assert_eq!(
        (
            mux_tree::MIN_INPUTS,
            mux_tree::MAX_INPUTS,
            mux_tree::MIN_WIDTH,
            mux_tree::MAX_WIDTH
        ),
        (2, 16, 1, 16)
    );
    assert_eq!(mux_tree::FILES[0].0, "mux_tree.rs");
}

#[test]
fn the_decoder_model_raises_one_wire() {
    use decoder::{native, DecoderModel, Fault};
    for bits in 1..=4usize {
        let ws = [bits, 1];
        check(
            "decoder",
            &DecoderModel::new(bits),
            native(bits),
            &ws,
            |v| vec![v[1] << v[0]],
        );
        for f in [Fault::EnableIgnored, Fault::OutputsReversed] {
            assert!(differs(
                &DecoderModel::new(bits),
                &DecoderModel::wrong(bits, f),
                &ws
            ));
        }
    }
    assert_eq!(DecoderModel::wrong(2, Fault::None).fault, Fault::None);
    assert_eq!((decoder::MIN_BITS, decoder::MAX_BITS), (1, 6));
    // the widest decoder keeps its 64 outputs in one u64
    let n = native(decoder::MAX_BITS)(&NativeIo {
        inputs: vec![63, 1],
        state: 0,
    });
    assert_eq!(n.outputs, vec![1u64 << 63]);
    assert_eq!(decoder::FILES[0].0, "decoder.rs");
}

/// Hand-written vectors, so the tests do not only compare the model with an expression of itself.
#[test]
fn literal_vectors() {
    // subtractor, w = 4: 3 - 3 - 1 = -1 = 15 with a borrow; 0 - 1 = all ones with a borrow
    let m = subtractor::SubtractorModel::new(4);
    let ws = [4, 4, 1];
    assert_eq!(run(&m, &ws, &[3, 3, 1]), vec![15, 1]);
    assert_eq!(run(&m, &ws, &[0, 1, 0]), vec![15, 1]);
    assert_eq!(run(&m, &ws, &[5, 3, 1]), vec![1, 0]);
    let n = subtractor::native(4);
    assert_eq!(
        n(&NativeIo {
            inputs: vec![3, 3, 1],
            state: 0
        })
        .outputs,
        vec![15, 1]
    );
    // decoder: sel = 2, en = 1 raises exactly output 2; en = 0 raises none
    let d = decoder::DecoderModel::new(2);
    assert_eq!(run(&d, &[2, 1], &[2, 1]), vec![0b0100]);
    assert_eq!(run(&d, &[2, 1], &[2, 0]), vec![0]);
    assert_eq!(run(&d, &[2, 1], &[3, 1]), vec![0b1000]);
    // mux: n = 4, w = 2, sel = 2 gives d2
    let x = mux_tree::MuxModel::new(4, 2);
    assert_eq!(run(&x, &[2, 2, 2, 2, 2], &[0, 1, 2, 3, 2]), vec![2]);
    assert_eq!(run(&x, &[2, 2, 2, 2, 2], &[3, 1, 0, 2, 3]), vec![2]);
    // incrementer: 0111 + 1 = 1000; 1111 + 1 wraps with a carry-out
    let i = incrementer::IncrementerModel::new(4);
    assert_eq!(run(&i, &[4, 1], &[7, 1]), vec![8, 0]);
    assert_eq!(run(&i, &[4, 1], &[15, 1]), vec![0, 1]);
    // decrementer, w = 4: 8 - 1 = 7; 0 - 1 wraps to 15 with a borrow; 0 - 0 = 0
    let dec = decrementer::DecrementerModel::new(4);
    assert_eq!(run(&dec, &[4, 1], &[8, 1]), vec![7, 0]);
    assert_eq!(run(&dec, &[4, 1], &[0, 1]), vec![15, 1]);
    assert_eq!(run(&dec, &[4, 1], &[0, 0]), vec![0, 0]);
    // equal, w = 4: 1010 == 1010, 1010 != 1000
    let eq = equal::EqualModel::new(4);
    assert_eq!(run(&eq, &[4, 4], &[10, 10]), vec![1]);
    assert_eq!(run(&eq, &[4, 4], &[10, 8]), vec![0]);
    // is-zero, w = 4: 0000 is zero, 0100 is not
    let z = is_zero::IsZeroModel::new(4);
    assert_eq!(run(&z, &[4], &[0]), vec![1]);
    assert_eq!(run(&z, &[4], &[4]), vec![0]);
    // full adder: 1 + 1 + 0 = 10b, 1 + 1 + 1 = 11b, 1 + 0 + 0 = 01b
    let fa = full_adder::FullAdderModel::new();
    assert_eq!(run(&fa, &[1, 1, 1], &[1, 1, 0]), vec![0, 1]);
    assert_eq!(run(&fa, &[1, 1, 1], &[1, 1, 1]), vec![1, 1]);
    assert_eq!(run(&fa, &[1, 1, 1], &[1, 0, 0]), vec![1, 0]);
}

//! The three engines on the same cases (rung: `tested`): the **lowered** circuit (what the
//! miter checks), the **interpreter** (what replays counterexamples) and the **Rust model**.
//! The miter in `receipt.rs` covers every case; this test is the second witness that the
//! lowering reading of the record wiring is the document's own meaning.

mod common;

use common::{model, sliced, Case, Rng};
use ingotg1_warrant::document::{interpret_init, interpret_step, lower_step, DOCUMENT};
use ingotg1_warrant::layout::{pack, unpack, INPUTS, STATE};

fn lowered(cases: &[Case]) -> Vec<Vec<u32>> {
    sliced(cases, |d, s, e| lower_step(d, DOCUMENT, s, e))
}

#[test]
fn the_lowered_circuit_and_the_model_agree_on_thousands_of_cases() {
    let mut rng = Rng(0x1672_0167_2016_7201);
    for _ in 0..64 {
        let cases: Vec<Case> = (0..64).map(|_| rng.case()).collect();
        assert_eq!(lowered(&cases), model(&cases));
    }
}

#[test]
fn the_interpreter_agrees_on_every_instruction_byte() {
    // Every byte 0..=255, twice over: once at slot 0 and once mid-group with a mixed state.
    let mut rng = Rng(7);
    let cases: Vec<Case> = (0..512u32)
        .map(|i| {
            let mut c = rng.case();
            c.input[0] = i % 256;
            c.input[4] = if i < 256 { 0 } else { 9 };
            c
        })
        .collect();
    let want: Vec<Vec<u32>> = cases.chunks(64).flat_map(model).collect();
    for (c, w) in cases.iter().zip(want) {
        let got = interpret_step(DOCUMENT, &c.state, &c.input).expect("interpret");
        assert_eq!(got, w, "{c:?}");
    }
}

/// Golden S6 of GPU00 section 2.4, `x < 81`, group 20: lane 0 (x = 80) writes red, lane 1
/// (x = 81) is masked off by `CMPLT` and keeps its colour.
#[test]
fn the_worked_example_of_the_spec() {
    // r0 = X, r1 = 81, r2 = red (0x30); c starts 0; CMPLT r0,r1 then OUT r2.
    for (lane, x, shows) in [(0u32, 80u32, 0x30u32), (1, 81, 0)] {
        let mut state = vec![x, 81, 0x30, 0, 0, 0, 0, 0];
        for (t, byte) in [(4u32, 0x71u32), (5, 0xE2)] {
            let input = vec![byte, 20, 0, 0, t, lane];
            state = interpret_step(DOCUMENT, &state, &input).expect("interpret");
        }
        assert_eq!(state[5], shows, "lane {lane}");
        assert_eq!(state[4], u32::from(shows == 0), "moff of lane {lane}");
    }
}

#[test]
fn reset_is_the_only_initial_state() {
    assert!(interpret_init(DOCUMENT, &[0; 8]).unwrap());
    for i in 0..STATE.len() {
        let mut s = vec![0; 8];
        s[i] = 1;
        assert!(!interpret_init(DOCUMENT, &s).unwrap(), "{}", STATE[i].0);
    }
}

#[test]
fn packing_and_unpacking_are_inverse() {
    let mut rng = Rng(99);
    for _ in 0..100 {
        let c = rng.case();
        assert_eq!(unpack(&STATE, &pack(&STATE, &c.state)), c.state);
        assert_eq!(unpack(&INPUTS, &pack(&INPUTS, &c.input)), c.input);
    }
    // Missing bits read as zero.
    assert_eq!(unpack(&INPUTS, &[true]), vec![1, 0, 0, 0, 0, 0]);
}

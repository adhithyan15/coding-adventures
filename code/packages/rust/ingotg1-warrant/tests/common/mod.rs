//! Shared by the tests: run all three engines on the same cases.

// Each test binary uses its own part of this module.
#![allow(dead_code)]

use hw_proof::{BvDomain, Concrete, Lanes};
use ingotg1_isa::concrete::{lanes_of, values_of};
use ingotg1_warrant::layout::{INPUTS, STATE};
use ingotg1_warrant::rust_model::rust_step;

/// One case: the state fields and the input fields, in layout order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub state: Vec<u32>,
    pub input: Vec<u32>,
}

/// A small deterministic generator (xorshift64*), so a failure reproduces.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn field(&mut self, width: usize) -> u32 {
        (self.next() >> 17) as u32 & ((1 << width) - 1)
    }

    pub fn case(&mut self) -> Case {
        let state = STATE.iter().map(|&(_, w)| self.field(w)).collect();
        let mut input: Vec<u32> = INPUTS.iter().map(|&(_, w)| self.field(w)).collect();
        // Slots 0 and 15 are where the mask forcing and the display load live: make them
        // common, and make registers equal often enough that the compares see both answers.
        match self.next() % 4 {
            0 => input[4] = 0,
            1 => input[4] = 15,
            _ => {}
        }
        Case { state, input }
    }
}

/// Run `f` on 64 cases at once (bit-sliced), and read the 64 results back, field by field.
pub fn sliced(
    cases: &[Case],
    f: impl FnOnce(&mut Concrete, &[Lanes], &[Lanes]) -> Result<Vec<Lanes>, String>,
) -> Vec<Vec<u32>> {
    let column = |fields: &[(&str, usize)], get: &dyn Fn(&Case) -> &Vec<u32>| -> Vec<Lanes> {
        fields
            .iter()
            .enumerate()
            .map(|(i, &(_, w))| {
                let v: Vec<u64> = cases.iter().map(|c| u64::from(get(c)[i])).collect();
                lanes_of(w, &v).expect("64 cases at most")
            })
            .collect()
    };
    let state = column(&STATE, &|c| &c.state);
    let input = column(&INPUTS, &|c| &c.input);
    let mut d = Concrete::new();
    let out = f(&mut d, &state, &input).expect("the step runs");
    assert!(d.fault().is_none());
    let columns: Vec<Vec<u64>> = out
        .iter()
        .map(|v| values_of(v, cases.len()).expect("values"))
        .collect();
    (0..cases.len())
        .map(|i| columns.iter().map(|c| c[i] as u32).collect())
        .collect()
}

/// The Rust model's answer for each case.
pub fn model(cases: &[Case]) -> Vec<Vec<u32>> {
    sliced(cases, rust_step)
}

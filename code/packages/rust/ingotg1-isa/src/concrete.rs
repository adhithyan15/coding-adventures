//! # Running the model on plain numbers, 64 cases at a time
//!
//! `hw_proof::Concrete` evaluates a specification **64 patterns at once**: a bit-vector is a
//! `Vec<u64>` with word `j` holding bit `j` of all 64 lanes (here "lane" means a *simulator*
//! lane, one of 64 independent cases; the GPU's four lanes are separate fields of the state).
//!
//! ```text
//!   case:     0   1   2  ...  63
//!   r0[0]:   w0  bit 0 of r0 in case 0 is bit 0 of word 0, in case 1 bit 1, ...
//!
//!   values 5, 2, 7 in cases 0, 1, 2:  word[0] = 0b101   word[1] = 0b110   word[2] = 0b101
//! ```
//!
//! This module converts scalar states ([`ArrayScalar`]) and clocks ([`Clock`]) to and from that
//! form, so a test can hand 64 cases to one [`array_step`] and read 64 answers back, and
//! [`run_group_cases`] runs a whole 16-slot group the same way.

use crate::error::IsaError;
use crate::image::ShaderImage;
use crate::opcodes::{LANES, REGS, SLOTS};
use crate::state::{ArrayInputs, ArrayScalar, ArrayState, Clock, LaneScalar, LaneState};
use crate::step::array_step;
use hw_proof::{Concrete, Lanes};

/// How many cases one evaluation holds.
pub const CASES: usize = 64;

/// Pack scalar values (low `width` bits each) into one bit-sliced vector, case `i` = `values[i]`.
pub fn lanes_of(width: usize, values: &[u64]) -> Result<Lanes, IsaError> {
    if values.len() > CASES {
        return Err(IsaError::TooManyLanes { got: values.len() });
    }
    if width > 64 {
        return Err(IsaError::Shape {
            what: "case width",
            expected: 64,
            got: width,
        });
    }
    Ok((0..width)
        .map(|j| {
            values
                .iter()
                .enumerate()
                .fold(0u64, |word, (case, v)| word | (((v >> j) & 1) << case))
        })
        .collect())
}

/// The value in each of the first `n` cases.
pub fn values_of(lanes: &Lanes, n: usize) -> Result<Vec<u64>, IsaError> {
    if n > CASES {
        return Err(IsaError::TooManyLanes { got: n });
    }
    if lanes.len() > 64 {
        return Err(IsaError::Shape {
            what: "case width",
            expected: 64,
            got: lanes.len(),
        });
    }
    Ok((0..n)
        .map(|case| {
            lanes
                .iter()
                .enumerate()
                .fold(0u64, |v, (j, word)| v | (((word >> case) & 1) << j))
        })
        .collect())
}

fn column(
    width: usize,
    cases: &[ArrayScalar],
    f: &dyn Fn(&ArrayScalar) -> u64,
) -> Result<Lanes, IsaError> {
    let v: Vec<u64> = cases.iter().map(f).collect();
    lanes_of(width, &v)
}

/// Pack up to 64 scalar states into one bit-sliced [`ArrayState`] (unused cases are 0).
pub fn pack_states(cases: &[ArrayScalar]) -> Result<ArrayState<Lanes>, IsaError> {
    let mut failure = None;
    let lanes: [LaneState<Lanes>; LANES] = std::array::from_fn(|k| {
        let mut lane = |width: usize, f: &dyn Fn(&LaneScalar) -> u64| {
            column(width, cases, &|s| f(&s.lanes[k])).unwrap_or_else(|e| {
                failure.get_or_insert(e);
                Vec::new()
            })
        };
        LaneState {
            r: std::array::from_fn::<_, REGS, _>(|i| lane(8, &|l| u64::from(l.r[i]))),
            moff: lane(1, &|l| u64::from(l.moff)),
            c: lane(6, &|l| u64::from(l.c & 63)),
            d: lane(6, &|l| u64::from(l.d & 63)),
        }
    });
    if let Some(e) = failure {
        return Err(e);
    }
    Ok(ArrayState {
        lanes,
        done: column(1, cases, &|s| u64::from(s.done))?,
    })
}

/// Unpack the first `n` cases of a bit-sliced state.
pub fn unpack_states(s: &ArrayState<Lanes>, n: usize) -> Result<Vec<ArrayScalar>, IsaError> {
    if n > CASES {
        return Err(IsaError::TooManyLanes { got: n });
    }
    let mut out = vec![ArrayScalar::default(); n];
    for (k, lane) in s.lanes.iter().enumerate() {
        for (i, r) in lane.r.iter().enumerate() {
            for (case, v) in values_of(r, n)?.into_iter().enumerate() {
                out[case].lanes[k].r[i] = v as u8;
            }
        }
        for (case, v) in values_of(&lane.moff, n)?.into_iter().enumerate() {
            out[case].lanes[k].moff = v != 0;
        }
        for (case, v) in values_of(&lane.c, n)?.into_iter().enumerate() {
            out[case].lanes[k].c = v as u8;
        }
        for (case, v) in values_of(&lane.d, n)?.into_iter().enumerate() {
            out[case].lanes[k].d = v as u8;
        }
    }
    for (case, v) in values_of(&s.done, n)?.into_iter().enumerate() {
        out[case].done = v != 0;
    }
    Ok(out)
}

/// Pack the inputs of up to 64 clocks.
pub fn pack_clocks(clocks: &[Clock]) -> Result<ArrayInputs<Lanes>, IsaError> {
    let col = |width: usize, f: &dyn Fn(&Clock) -> u8| {
        let v: Vec<u64> = clocks.iter().map(|c| u64::from(f(c))).collect();
        lanes_of(width, &v)
    };
    Ok(ArrayInputs {
        byte: col(8, &|c| c.byte)?,
        t: col(4, &|c| c.t)?,
        g: col(6, &|c| c.g)?,
        y: col(8, &|c| c.y)?,
        f: col(8, &|c| c.f)?,
    })
}

/// One clock of the model on `cases.len()` independent cases (at most 64), each with its own
/// state and its own [`Clock`].
pub fn step_cases(cases: &[(ArrayScalar, Clock)]) -> Result<Vec<ArrayScalar>, IsaError> {
    let states: Vec<ArrayScalar> = cases.iter().map(|c| c.0).collect();
    let clocks: Vec<Clock> = cases.iter().map(|c| c.1).collect();
    let s = pack_states(&states)?;
    let inp = pack_clocks(&clocks)?;
    let mut d = Concrete::new();
    let next = array_step(&mut d, &s, &inp)?;
    unpack_states(&next, cases.len())
}

/// One group's worth of one case: where it starts and which pixel it draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroupCase {
    /// The state at slot 0 (any value: registers are not cleared per group).
    pub start: ArrayScalar,
    /// Group number `g`, `0..=63`.
    pub g: u8,
    /// `Y`.
    pub y: u8,
    /// `F`.
    pub f: u8,
}

/// Run all 16 slots of `image` for up to 64 cases at once, through `lane_step` on the concrete
/// domain. Returns the state after slot 15 of each case.
pub fn run_group_cases(
    image: &ShaderImage,
    cases: &[GroupCase],
) -> Result<Vec<ArrayScalar>, IsaError> {
    let starts: Vec<ArrayScalar> = cases.iter().map(|c| c.start).collect();
    let mut s = pack_states(&starts)?;
    let mut d = Concrete::new();
    for t in 0..SLOTS {
        let clocks: Vec<Clock> = cases
            .iter()
            .map(|c| Clock {
                byte: image.slot(t),
                t: t as u8,
                g: c.g,
                y: c.y,
                f: c.f,
            })
            .collect();
        s = array_step(&mut d, &s, &pack_clocks(&clocks)?)?;
    }
    unpack_states(&s, cases.len())
}

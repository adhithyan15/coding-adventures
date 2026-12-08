//! # Running the model on plain numbers
//!
//! `hw_proof::Concrete` evaluates a specification **64 patterns at once**: a bit-vector is
//! a `Vec<u64>` with word `j` holding bit `j` of all 64 lanes. This module converts between
//! that form and ordinary scalar states (`cpu_lockstep::ArchState`, the form the oracles
//! report), so a test can hand 64 cases to one call of [`Isa::step`] and read 64 answers back.
//!
//! ```text
//!   lane:     0   1   2  ...  63
//!   acc[0]:  w0  bit0 of acc in lane 0 is bit 0 of word 0, in lane 1 bit 1, ...
//!
//!   values 5, 2, 7 in lanes 0, 1, 2:  word[0] = 0b101   word[1] = 0b100   word[2] = 0b101
//! ```
//!
//! Scalars are masked to their architectural width on the way in (an `acc` of `0x1F` becomes
//! `0xF`): the model's state *is* its bits, and the masking is the only place a wider number
//! is narrowed.

use crate::defect::Defect;
use crate::error::IsaError;
use crate::state::{State, REGISTERS};
use crate::step::Isa;
use cpu_lockstep::ArchState;
use hw_proof::{Concrete, Lanes};

/// How many cases one evaluation holds.
pub const LANES: usize = 64;

/// One case: a state, the two ROM bytes and the `TEST` pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Case {
    /// The state before the instruction.
    pub state: ArchState,
    /// `ROM[pc]`.
    pub byte0: u8,
    /// `ROM[pc + 1]`.
    pub byte1: u8,
    /// The `TEST` pin.
    pub test: bool,
}

/// Pack scalar values (low `width` bits each) into one bit-sliced vector, lane `i` = `values[i]`.
pub fn lanes_of(width: usize, values: &[u64]) -> Lanes {
    (0..width)
        .map(|j| {
            values
                .iter()
                .enumerate()
                .fold(0u64, |word, (lane, v)| word | (((v >> j) & 1) << lane))
        })
        .collect()
}

/// The value in each of the first `n` lanes.
pub fn values_of(lanes: &Lanes, n: usize) -> Vec<u64> {
    (0..n)
        .map(|lane| {
            lanes
                .iter()
                .enumerate()
                .fold(0u64, |v, (j, word)| v | (((word >> lane) & 1) << j))
        })
        .collect()
}

/// A mask of the low `width` bits.
fn mask(width: usize) -> u64 {
    (1u64 << width) - 1
}

/// Pack up to 64 scalar states into one bit-sliced [`State`] (unused lanes are 0).
pub fn pack_states(isa: &Isa, states: &[ArchState]) -> Result<State<Lanes>, IsaError> {
    if states.len() > LANES {
        return Err(IsaError::TooManyLanes { got: states.len() });
    }
    let w = isa.width();
    let col = |width: usize, f: &dyn Fn(&ArchState) -> u64| {
        let v: Vec<u64> = states.iter().map(|s| f(s) & mask(width)).collect();
        lanes_of(width, &v)
    };
    Ok(State {
        pc: col(w, &|s| u64::from(s.pc)),
        acc: col(4, &|s| u64::from(s.acc)),
        cy: col(1, &|s| u64::from(s.carry)),
        regs: (0..REGISTERS)
            .map(|i| col(4, &|s| u64::from(s.regs[i])))
            .collect(),
        stack: (0..3).map(|i| col(w, &|s| u64::from(s.stack[i]))).collect(),
        sp: col(2, &|s| u64::from(s.stack_ptr)),
        halted: col(1, &|s| u64::from(s.halted)),
    })
}

/// The first `n` lanes of a bit-sliced [`State`] as scalar states.
pub fn unpack_states(state: &State<Lanes>, n: usize) -> Vec<ArchState> {
    let pc = values_of(&state.pc, n);
    let acc = values_of(&state.acc, n);
    let cy = values_of(&state.cy, n);
    let regs: Vec<Vec<u64>> = state.regs.iter().map(|r| values_of(r, n)).collect();
    let stack: Vec<Vec<u64>> = state.stack.iter().map(|r| values_of(r, n)).collect();
    let sp = values_of(&state.sp, n);
    let halted = values_of(&state.halted, n);
    (0..n)
        .map(|l| {
            let mut r = [0u8; REGISTERS];
            for (slot, col) in r.iter_mut().zip(&regs) {
                *slot = col[l] as u8;
            }
            let mut st = [0u16; 3];
            for (slot, col) in st.iter_mut().zip(&stack) {
                *slot = col[l] as u16;
            }
            ArchState {
                acc: acc[l] as u8,
                carry: cy[l] == 1,
                regs: r,
                pc: pc[l] as u16,
                stack: st,
                stack_ptr: sp[l] as u8,
                halted: halted[l] == 1,
            }
        })
        .collect()
}

/// The inputs of one batch, bit-sliced: the state, `byte0`, `byte1`, `test`.
pub struct Batch {
    /// The states.
    pub state: State<Lanes>,
    /// `byte0` per lane.
    pub byte0: Lanes,
    /// `byte1` per lane.
    pub byte1: Lanes,
    /// `test` per lane.
    pub test: Lanes,
    /// How many lanes are real cases.
    pub n: usize,
}

/// Pack up to 64 cases.
pub fn pack_cases(isa: &Isa, cases: &[Case]) -> Result<Batch, IsaError> {
    let states: Vec<ArchState> = cases.iter().map(|c| c.state).collect();
    let b0: Vec<u64> = cases.iter().map(|c| u64::from(c.byte0)).collect();
    let b1: Vec<u64> = cases.iter().map(|c| u64::from(c.byte1)).collect();
    let t: Vec<u64> = cases.iter().map(|c| u64::from(c.test)).collect();
    Ok(Batch {
        state: pack_states(isa, &states)?,
        byte0: lanes_of(8, &b0),
        byte1: lanes_of(8, &b1),
        test: lanes_of(1, &t),
        n: cases.len(),
    })
}

/// One bit-sliced evaluation of a batch: the next states and the bytes consumed per lane.
fn run_batch(
    isa: &Isa,
    batch: &Batch,
    defect: Option<Defect>,
) -> Result<(Vec<ArchState>, Vec<u64>), IsaError> {
    let mut d = Concrete::new();
    let r = isa.step_with(
        &mut d,
        &batch.state,
        &batch.byte0,
        &batch.byte1,
        &batch.test,
        defect,
    )?;
    Ok((
        unpack_states(&r.next, batch.n),
        values_of(&r.consumed, batch.n),
    ))
}

/// Run [`Isa::step_with`] on any number of cases, 64 per evaluation; the result for each case
/// is the next state and the number of bytes consumed.
pub fn step_cases(
    isa: &Isa,
    cases: &[Case],
    defect: Option<Defect>,
) -> Result<Vec<(ArchState, u8)>, IsaError> {
    let mut out = Vec::with_capacity(cases.len());
    for chunk in cases.chunks(LANES) {
        let (next, used) = run_batch(isa, &pack_cases(isa, chunk)?, defect)?;
        out.extend(next.into_iter().zip(used.into_iter().map(|u| u as u8)));
    }
    Ok(out)
}

/// One case, one answer.
pub fn step_scalar(
    isa: &Isa,
    case: &Case,
    defect: Option<Defect>,
) -> Result<(ArchState, u8), IsaError> {
    let batch = pack_cases(isa, std::slice::from_ref(case))?;
    let (next, used) = run_batch(isa, &batch, defect)?;
    Ok((next[0], used[0] as u8))
}

/// The all-zero reset state as a scalar (PF46 section 5).
pub fn reset_state() -> ArchState {
    ArchState::default()
}

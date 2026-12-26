//! # Running the model on plain numbers
//!
//! `hw_proof::Concrete` evaluates a specification **64 patterns at once**: a bit-vector is a
//! `Vec<u64>` with word `j` holding bit `j` of all 64 lanes. This module converts between that
//! form and ordinary scalar states, so a caller can hand 64 cases to one call of
//! [`Isa::step`] and read 64 answers back.
//!
//! ```text
//!   lane:     0   1   2  ...  63
//!   acc[0]:  w0  bit 0 of acc in lane 0 is bit 0 of word 0, in lane 1 bit 1, ...
//! ```
//!
//! A scalar wider than its architectural width is **refused** on the way in
//! ([`IsaError::OutOfRange`]), never narrowed: a masked input would answer a different
//! question from the one asked. ([`lanes_of`] is the raw bit packer and takes the low bits.)

use crate::defect::Defect;
use crate::error::IsaError;
use crate::oracle::TEST_PIN_NOT_ASSERTED;
use crate::state::{State, REGISTERS};
use crate::step::{Io, Isa, Tag};
use cpu_lockstep::ArchState;
use hw_proof::{Concrete, Lanes};

/// How many cases one evaluation holds.
pub const LANES: usize = 64;

/// The core state as scalars: the PF46 tuple plus the 3-bit `DCL` latch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CoreState {
    /// `pc`, `acc`, `cy`, registers, stack, `sp`, `halted`.
    pub arch: ArchState,
    /// The `DCL` latch, 3 bits.
    pub dcl: u8,
}

/// One case: a state and the inputs of one step (spec section 2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Case {
    /// The state before the instruction.
    pub state: CoreState,
    /// `ROM[pc]`.
    pub byte0: u8,
    /// `ROM[pc + 1]`.
    pub byte1: u8,
    /// The byte at the `FIN` address.
    pub fin_byte: u8,
    /// The `cbus4` read data.
    pub rdata: u8,
    /// The `TEST` pin level (1 = not asserted).
    pub test: u8,
    /// Clock enable.
    pub core_en: bool,
}

impl Case {
    /// A case with every input 0 except `test` (not asserted) and `core_en` (on).
    ///
    /// There is no `Default` on purpose: an all-zero `test` would mean *asserted*, and every
    /// `JCN` bit-0 condition would fire.
    pub fn new(state: CoreState, byte0: u8) -> Case {
        Case {
            state,
            byte0,
            byte1: 0,
            fin_byte: 0,
            rdata: 0,
            test: TEST_PIN_NOT_ASSERTED,
            core_en: true,
        }
    }
}

/// The `cbus4` request as scalars.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct IoValues {
    /// An instruction executes.
    pub exec: bool,
    /// `SRC`.
    pub src_strobe: bool,
    /// The `SRC` address, 8 bits.
    pub src: u8,
    /// ROM-port command line.
    pub cm_rom: bool,
    /// RAM command lines, 4 bits.
    pub cm_ram: u8,
    /// Operation code.
    pub opa: u8,
    /// Write data.
    pub wdata: u8,
}

/// What one case did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The state after the instruction.
    pub next: CoreState,
    /// The bus request.
    pub io: IoValues,
    /// ROM bytes consumed: 0, 1 or 2.
    pub consumed: u8,
    /// Netlist clocks: 1 or 2.
    pub clocks: u8,
    /// Retires on clock 1.
    pub done_1: bool,
    /// The kind of step.
    pub tag: Tag,
}

/// Pack scalar values (low `width` bits each) into one bit-sliced vector, lane `i` =
/// `values[i]`. More than [`LANES`] values or a `width` over 64 are refused.
pub fn lanes_of(width: usize, values: &[u64]) -> Result<Lanes, IsaError> {
    if values.len() > LANES {
        return Err(IsaError::TooManyLanes { got: values.len() });
    }
    if width > 64 {
        return Err(IsaError::Shape {
            what: "lane width",
            expected: 64,
            got: width,
        });
    }
    Ok((0..width)
        .map(|j| {
            values
                .iter()
                .enumerate()
                .fold(0u64, |word, (lane, v)| word | (((v >> j) & 1) << lane))
        })
        .collect())
}

/// The value in each of the first `n` lanes. `n` over [`LANES`] and a vector wider than 64
/// bits are refused.
pub fn values_of(lanes: &Lanes, n: usize) -> Result<Vec<u64>, IsaError> {
    if n > LANES {
        return Err(IsaError::TooManyLanes { got: n });
    }
    if lanes.len() > 64 {
        return Err(IsaError::Shape {
            what: "lane width",
            expected: 64,
            got: lanes.len(),
        });
    }
    Ok((0..n)
        .map(|lane| {
            lanes
                .iter()
                .enumerate()
                .fold(0u64, |v, (j, word)| v | (((word >> lane) & 1) << j))
        })
        .collect())
}

/// A mask of the low `width` bits (`width` is 1..=12 here).
fn mask(width: usize) -> u64 {
    (1u64 << (width & 63)) - 1
}

/// Refuse `got` if it is larger than `max`.
fn in_range(what: &'static str, got: u64, max: u64) -> Result<u64, IsaError> {
    if got <= max {
        Ok(got)
    } else {
        Err(IsaError::OutOfRange { what, got, max })
    }
}

/// Pack up to 64 scalar states into one bit-sliced [`State`] (unused lanes are 0). A field
/// that does not fit its width (`pc` and the stack slots: W bits) is refused.
pub fn pack_states(isa: &Isa, states: &[CoreState]) -> Result<State<Lanes>, IsaError> {
    if states.len() > LANES {
        return Err(IsaError::TooManyLanes { got: states.len() });
    }
    let w = isa.width();
    let col = |what: &'static str, width: usize, f: &dyn Fn(&CoreState) -> u64| {
        let v = states
            .iter()
            .map(|s| in_range(what, f(s), mask(width)))
            .collect::<Result<Vec<u64>, _>>()?;
        lanes_of(width, &v)
    };
    Ok(State {
        pc: col("pc", w, &|s| u64::from(s.arch.pc))?,
        acc: col("acc", 4, &|s| u64::from(s.arch.acc))?,
        cy: col("cy", 1, &|s| u64::from(s.arch.carry))?,
        regs: (0..REGISTERS)
            .map(|i| col("register", 4, &|s| u64::from(s.arch.regs[i])))
            .collect::<Result<_, _>>()?,
        stack: (0..3)
            .map(|i| col("stack slot", w, &|s| u64::from(s.arch.stack[i])))
            .collect::<Result<_, _>>()?,
        sp: col("sp", 2, &|s| u64::from(s.arch.stack_ptr))?,
        halted: col("halted", 1, &|s| u64::from(s.arch.halted))?,
        dcl: col("dcl", 3, &|s| u64::from(s.dcl))?,
    })
}

/// The first `n` lanes of a bit-sliced [`State`] as scalar states.
pub fn unpack_states(state: &State<Lanes>, n: usize) -> Result<Vec<CoreState>, IsaError> {
    // A mis-split state would otherwise be zero-filled or truncated: refuse it instead.
    state.check_slots()?;
    let pc = values_of(&state.pc, n)?;
    let acc = values_of(&state.acc, n)?;
    let cy = values_of(&state.cy, n)?;
    let regs = state
        .regs
        .iter()
        .map(|r| values_of(r, n))
        .collect::<Result<Vec<_>, _>>()?;
    let stack = state
        .stack
        .iter()
        .map(|r| values_of(r, n))
        .collect::<Result<Vec<_>, _>>()?;
    let sp = values_of(&state.sp, n)?;
    let halted = values_of(&state.halted, n)?;
    let dcl = values_of(&state.dcl, n)?;
    Ok((0..n)
        .map(|l| {
            let mut r = [0u8; REGISTERS];
            for (slot, col) in r.iter_mut().zip(&regs) {
                *slot = col[l] as u8;
            }
            let mut st = [0u16; 3];
            for (slot, col) in st.iter_mut().zip(&stack) {
                *slot = col[l] as u16;
            }
            CoreState {
                arch: ArchState {
                    acc: acc[l] as u8,
                    carry: cy[l] == 1,
                    regs: r,
                    pc: pc[l] as u16,
                    stack: st,
                    stack_ptr: sp[l] as u8,
                    halted: halted[l] == 1,
                },
                dcl: dcl[l] as u8,
            }
        })
        .collect())
}

/// The inputs of one batch, bit-sliced.
pub struct Batch {
    /// The states.
    pub state: State<Lanes>,
    /// `byte0` per lane.
    pub byte0: Lanes,
    /// `byte1` per lane.
    pub byte1: Lanes,
    /// `fin_byte` per lane.
    pub fin_byte: Lanes,
    /// `rdata` per lane.
    pub rdata: Lanes,
    /// `test` per lane.
    pub test: Lanes,
    /// `core_en` per lane.
    pub core_en: Lanes,
    /// How many lanes are real cases.
    pub n: usize,
}

/// Pack up to 64 cases. A `test` level over 1 or `rdata` over 15 is refused.
pub fn pack_cases(isa: &Isa, cases: &[Case]) -> Result<Batch, IsaError> {
    let states: Vec<CoreState> = cases.iter().map(|c| c.state).collect();
    let col = |width: usize, f: &dyn Fn(&Case) -> u64| {
        let v: Vec<u64> = cases.iter().map(f).collect();
        lanes_of(width, &v)
    };
    for c in cases.iter().take(LANES) {
        in_range("test", u64::from(c.test), 1)?;
        in_range("rdata", u64::from(c.rdata), mask(4))?;
    }
    Ok(Batch {
        state: pack_states(isa, &states)?,
        byte0: col(8, &|c| u64::from(c.byte0))?,
        byte1: col(8, &|c| u64::from(c.byte1))?,
        fin_byte: col(8, &|c| u64::from(c.fin_byte))?,
        rdata: col(4, &|c| u64::from(c.rdata))?,
        test: col(1, &|c| u64::from(c.test))?,
        core_en: col(1, &|c| u64::from(c.core_en))?,
        n: cases.len(),
    })
}

fn unpack_io(io: &Io<Lanes>, n: usize) -> Result<Vec<IoValues>, IsaError> {
    let exec = values_of(&io.exec, n)?;
    let strobe = values_of(&io.src_strobe, n)?;
    let src = values_of(&io.src, n)?;
    let cm_rom = values_of(&io.cm_rom, n)?;
    let cm_ram = values_of(&io.cm_ram, n)?;
    let opa = values_of(&io.opa, n)?;
    let wdata = values_of(&io.wdata, n)?;
    Ok((0..n)
        .map(|l| IoValues {
            exec: exec[l] == 1,
            src_strobe: strobe[l] == 1,
            src: src[l] as u8,
            cm_rom: cm_rom[l] == 1,
            cm_ram: cm_ram[l] as u8,
            opa: opa[l] as u8,
            wdata: wdata[l] as u8,
        })
        .collect())
}

/// One bit-sliced evaluation of a batch.
fn run_batch(isa: &Isa, b: &Batch, defect: Option<Defect>) -> Result<Vec<Outcome>, IsaError> {
    let mut d = Concrete::new();
    let r = isa.step_with(
        &mut d,
        &b.state,
        &b.byte0,
        &b.byte1,
        &b.fin_byte,
        &b.rdata,
        &b.test,
        &b.core_en,
        defect,
    )?;
    let next = unpack_states(&r.next, b.n)?;
    let io = unpack_io(&r.io, b.n)?;
    let consumed = values_of(&r.consumed, b.n)?;
    let clocks = values_of(&r.clocks, b.n)?;
    let done_1 = values_of(&r.done_1, b.n)?;
    let tag = values_of(&r.tag, b.n)?;
    (0..b.n)
        .map(|l| {
            Ok(Outcome {
                next: next[l],
                io: io[l],
                consumed: consumed[l] as u8,
                clocks: clocks[l] as u8,
                done_1: done_1[l] == 1,
                // The model only produces codes 0..=4.
                tag: Tag::from_code(tag[l]).ok_or(IsaError::Shape {
                    what: "tag",
                    expected: 4,
                    got: tag[l] as usize,
                })?,
            })
        })
        .collect()
}

/// Run [`Isa::step_with`] on any number of cases, 64 per evaluation.
pub fn step_outcomes(
    isa: &Isa,
    cases: &[Case],
    defect: Option<Defect>,
) -> Result<Vec<Outcome>, IsaError> {
    let mut out = Vec::with_capacity(cases.len());
    for chunk in cases.chunks(LANES) {
        out.extend(run_batch(isa, &pack_cases(isa, chunk)?, defect)?);
    }
    Ok(out)
}

/// One case, one answer.
pub fn step_one(isa: &Isa, case: &Case, defect: Option<Defect>) -> Result<Outcome, IsaError> {
    let batch = pack_cases(isa, std::slice::from_ref(case))?;
    run_batch(isa, &batch, defect)?
        .into_iter()
        .next()
        .ok_or(IsaError::TooManyLanes { got: 0 })
}

/// [`Isa::fetch_addresses`] for one scalar state: `(obs_1, obs_2)`.
pub fn fetch_addresses_scalar(
    isa: &Isa,
    state: &CoreState,
    byte0: u8,
    core_en: bool,
    defect: Option<Defect>,
) -> Result<(u16, u16), IsaError> {
    let packed = pack_states(isa, std::slice::from_ref(state))?;
    let mut d = Concrete::new();
    let b0 = lanes_of(8, &[u64::from(byte0)])?;
    let en = lanes_of(1, &[u64::from(core_en)])?;
    let (a1, a2) = isa.fetch_addresses_with(&mut d, &packed, &b0, &en, defect)?;
    Ok((values_of(&a1, 1)?[0] as u16, values_of(&a2, 1)?[0] as u16))
}

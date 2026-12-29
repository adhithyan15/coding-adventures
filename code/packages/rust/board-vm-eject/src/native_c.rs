//! # Native ejection to C
//!
//! This module turns a validated BVM1 module into one C function that a
//! firmware build compiles alongside its hardware hooks. It is the "eject"
//! step of the Board VM workflow: you develop against the live interpreter,
//! and when the program does what you want, you ship it as native code with
//! no interpreter in the image.
//!
//! ## Why a stack machine lowers well
//!
//! BVM1 is a stack machine, but every instruction has a *static* effect on
//! the stack depth. If we can show that each program point is always reached
//! with the same depth, then "the value at stack depth 3" is not a runtime
//! location at all. It is just a variable, `s3`. Locals become `l0..l7`.
//! Jumps become `goto`. The C compiler then sees an ordinary function full of
//! scalar variables and allocates them to registers:
//!
//! ```text
//!   BVM1                       C
//!   LOCAL_GET 0     (d=0)  ->  s0 = l0;
//!   PUSH_U8 1       (d=1)  ->  s1 = 1u;
//!   SUB_U32         (d=2)  ->  s0 = s0 - s1;
//!   LOCAL_SET 0     (d=1)  ->  l0 = s0;
//! ```
//!
//! `-Os` folds that into a single decrement.
//!
//! ## What "admitted" means
//!
//! The interpreter checks types while it runs and faults on a mismatch. A C
//! function cannot fault that way, so the ejector must prove, *before*
//! emitting anything, that the interpreter could never reach such a fault.
//! It does this by forward abstract interpretation over basic blocks. Each
//! block entry gets an abstract [`State`]:
//!
//! * the stack depth and an abstract type for each slot ([`Abs`]);
//! * an abstract type for each local;
//! * which GPIO handles are open (a bit per `gpio.open` instruction).
//!
//! Where two paths meet, their states must agree. The only thing allowed to
//! differ is a known integer constant, which widens to "some integer of the
//! same width". Anything else is refused with the instruction offset and a
//! reason. Refusal produces no output at all: an ejector that emits half a
//! program is worse than one that emits nothing.
//!
//! Handles get special treatment. `gpio.open` must take a constant pin and
//! mode, so a handle is really just "pin 2, opened at instruction 14". The C
//! code never stores a handle; it passes the pin to the hook directly. The
//! open/closed bits make sure a handle is only used while open, that one pin
//! is not opened twice, and that every handle is closed when the program
//! ends, exactly the discipline under which the VM would run without a
//! `HandleNotFound` or `ResourceBusy` fault.
//!
//! ## What is *not* preserved
//!
//! The VM's instruction budget does not exist in native code. The budget is
//! a development-time guard; an ejected program must terminate on its own.
//! A hook that reports an error ends the C function with a fault status, as
//! the VM would fault. The interpreter then releases every handle the run
//! held before it returns (BVM22, "Run-time faults and release"); this
//! function does not. Returning the pins to the safe state after a faulted
//! ejected run is the firmware's job, through its fault-stop hook. That is a
//! known gap of native ejection, recorded in BVM22.

use core::fmt::{self, Write};

use board_vm_host::crc32_ieee;
use board_vm_ir::{
    decode_next, parse_module, validate, CapabilitySet, ModuleError, Op, ValidateError,
    CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE, CAP_TIME_NOW_MS,
    CAP_TIME_SLEEP_MS, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, MAX_LOCALS,
};

/// Largest code section the ejector analyses. Board VM modules are small;
/// the limit keeps every table a fixed-size array so this module needs no
/// allocator.
pub const MAX_NATIVE_CODE: usize = 2048;
/// Most basic blocks (straight-line runs between branch points).
pub const MAX_NATIVE_BLOCKS: usize = 128;
/// Deepest stack the ejector models. Matches the largest `max_stack` the
/// ejector accepts.
pub const MAX_NATIVE_DEPTH: usize = 16;
/// Most distinct `gpio.open` instructions (each is one possible handle).
pub const MAX_NATIVE_OPEN_SITES: usize = 16;

/// Return-value kinds, mirrored by the `BVM_NATIVE_*` macros in the header.
pub const NATIVE_KIND_UNIT: u8 = 0;
pub const NATIVE_KIND_BOOL: u8 = 1;
pub const NATIVE_KIND_U8: u8 = 2;
pub const NATIVE_KIND_U16: u8 = 3;
pub const NATIVE_KIND_U32: u8 = 4;

/// Why a module was not ejected. Offsets are code-section byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeEjectError {
    Module(ModuleError),
    Validate(ValidateError),
    InvalidFunctionName,
    CodeTooLarge(usize),
    TooManyBlocks,
    PersistentHandlesUnsupported,
    /// An instruction outside the admitted set (`PUSH_I16`, `PUSH_BYTES`).
    UnsupportedInstruction(usize),
    /// A capability other than gpio open/write/read/close or time sleep/now.
    UnsupportedCapability {
        ip: usize,
        id: u16,
    },
    /// The interpreter would raise `TypeMismatch` here on some path.
    TypeMismatch(usize),
    StackUnderflow(usize),
    StackTooDeep(usize),
    /// Two paths reach this offset with different stack, locals or handles.
    MergeConflict(usize),
    /// `gpio.open` with a pin or mode that is not a compile-time constant.
    NonConstantGpioArgument(usize),
    PinAlreadyOpen {
        ip: usize,
        pin: u16,
    },
    HandleNotOpen(usize),
    TooManyOpenSites(usize),
    TooManyOpenHandles(usize),
    /// The program can end (`HALT`, `RETURN_TOP` or falling off the end)
    /// with a handle still open.
    HandleOpenAtExit(usize),
    /// `RETURN_TOP` of a handle or of a local that was never set.
    UnsupportedReturn(usize),
    Fmt,
}

impl From<fmt::Error> for NativeEjectError {
    fn from(_: fmt::Error) -> Self {
        Self::Fmt
    }
}

/// Target limits the generated code must respect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeTarget {
    /// The VM's handle table size on the target; the ejected program may not
    /// keep more handles open at once than the VM could.
    pub max_open_handles: u8,
    /// The VM's stack size on the target (`MAX_STACK`).
    pub max_stack: u8,
}

impl NativeTarget {
    pub const ESP32_BENCH: Self = Self {
        max_open_handles: 4,
        max_stack: 16,
    };
}

/// Facts about an admitted module, returned with the generated code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeSummary {
    pub module_crc32: u32,
    pub module_len: usize,
    pub instructions: usize,
    pub blocks: usize,
    pub max_depth: u8,
    pub locals_used: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Width {
    U8,
    U16,
    U32,
    /// Different widths on different paths (a counter that starts as a
    /// `u16` literal and becomes a `u32` after `SUB_U32`). Integer operations
    /// accept it, since the VM zero-extends; a `u16`-only argument or a typed
    /// return value cannot, because the VM's answer would depend on the path.
    Mixed,
}

/// Abstract value of one stack slot or local.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Abs {
    /// A local that was never written (the VM holds `unit`).
    Unset,
    Bool,
    Int {
        width: Width,
        konst: Option<u32>,
    },
    /// An open-or-closed GPIO handle from the `gpio.open` at `site`.
    Handle {
        site: u8,
        pin: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct State {
    depth: u8,
    stack: [Abs; MAX_NATIVE_DEPTH],
    locals: [Abs; MAX_LOCALS],
    /// Bit `n` set: the handle from open site `n` is currently open.
    open: u16,
    /// The pin open site `n` opened, while bit `n` of `open` is set; 0 once
    /// it is closed, so equal states compare equal. It is kept here rather
    /// than recovered from the handle values on the stack and in locals,
    /// because a program can drop every copy of a handle while the pin stays
    /// open, and then the pin would look free to a second `gpio.open`.
    open_pins: [u16; MAX_NATIVE_OPEN_SITES],
}

impl State {
    const ENTRY: Self = Self {
        depth: 0,
        stack: [Abs::Unset; MAX_NATIVE_DEPTH],
        locals: [Abs::Unset; MAX_LOCALS],
        open: 0,
        open_pins: [0; MAX_NATIVE_OPEN_SITES],
    };

    fn top(&self, n: u8) -> Abs {
        self.stack[(self.depth - 1 - n) as usize]
    }
}

/// Join two states at a control-flow merge, or report why they disagree.
fn merge(a: &State, b: &State, ip: usize) -> Result<State, NativeEjectError> {
    if a.depth != b.depth || a.open != b.open || a.open_pins != b.open_pins {
        return Err(NativeEjectError::MergeConflict(ip));
    }
    let mut out = *a;
    for i in 0..a.depth as usize {
        out.stack[i] = merge_abs(a.stack[i], b.stack[i], ip)?;
    }
    for i in 0..MAX_LOCALS {
        out.locals[i] = merge_abs(a.locals[i], b.locals[i], ip)?;
    }
    Ok(out)
}

fn merge_abs(a: Abs, b: Abs, ip: usize) -> Result<Abs, NativeEjectError> {
    match (a, b) {
        _ if a == b => Ok(a),
        // Same width, different constants: the value is some integer.
        (Abs::Int { width: wa, .. }, Abs::Int { width: wb, .. }) if wa == wb => Ok(Abs::Int {
            width: wa,
            konst: None,
        }),
        (Abs::Int { .. }, Abs::Int { .. }) => Ok(Abs::Int {
            width: Width::Mixed,
            konst: None,
        }),
        _ => Err(NativeEjectError::MergeConflict(ip)),
    }
}

/// One decoded instruction.
#[derive(Debug, Clone, Copy)]
struct Insn {
    ip: usize,
    op: Op,
    next: usize,
}

/// The decoded program and its block structure.
struct Program {
    insns: [Option<Insn>; MAX_NATIVE_CODE],
    insn_count: usize,
    /// Code offsets that start a basic block, ascending. A block runs from
    /// `leaders[i]` up to `leaders[i + 1]` (or the end of the code).
    leaders: [usize; MAX_NATIVE_BLOCKS],
    block_count: usize,
    /// Offsets some jump targets. Before emission this is narrowed to the
    /// targets of reachable jumps, so every label written is used.
    is_target: [bool; MAX_NATIVE_CODE + 1],
    code_len: usize,
    open_sites: [usize; MAX_NATIVE_OPEN_SITES],
    open_site_count: usize,
}

impl Program {
    fn block_of(&self, ip: usize) -> Option<usize> {
        self.leaders[..self.block_count]
            .iter()
            .position(|&l| l == ip)
    }

    fn block_insns(&self, block: usize) -> impl Iterator<Item = Insn> + '_ {
        let start = self.leaders[block];
        let end = if block + 1 < self.block_count {
            self.leaders[block + 1]
        } else {
            self.code_len
        };
        self.insns[..self.insn_count]
            .iter()
            .flatten()
            .copied()
            .filter(move |insn| insn.ip >= start && insn.ip < end)
    }

    fn site_of(&self, ip: usize) -> u8 {
        self.open_sites[..self.open_site_count]
            .iter()
            .position(|&s| s == ip)
            .expect("open site recorded during decode") as u8
    }
}

fn jump_target(insn: &Insn) -> Option<usize> {
    match insn.op {
        Op::JumpS8(o) | Op::JumpIfFalseS8(o) | Op::JumpIfTrueS8(o) => {
            insn.next.checked_add_signed(o as isize)
        }
        _ => None,
    }
}

fn ends_block(op: Op) -> bool {
    matches!(
        op,
        Op::JumpS8(_) | Op::JumpIfFalseS8(_) | Op::JumpIfTrueS8(_) | Op::Halt | Op::ReturnTop
    )
}

fn decode_program(code: &[u8]) -> Result<Program, NativeEjectError> {
    if code.len() > MAX_NATIVE_CODE {
        return Err(NativeEjectError::CodeTooLarge(code.len()));
    }
    let mut program = Program {
        insns: [None; MAX_NATIVE_CODE],
        insn_count: 0,
        leaders: [0; MAX_NATIVE_BLOCKS],
        block_count: 0,
        is_target: [false; MAX_NATIVE_CODE + 1],
        code_len: code.len(),
        open_sites: [0; MAX_NATIVE_OPEN_SITES],
        open_site_count: 0,
    };
    let mut is_leader = [false; MAX_NATIVE_CODE + 1];
    is_leader[0] = true;
    let mut ip = 0;
    while ip < code.len() {
        // Validation already decoded every instruction successfully.
        let (op, next) = decode_next(code, ip).map_err(|_| NativeEjectError::TypeMismatch(ip))?;
        let insn = Insn { ip, op, next };
        if let Some(target) = jump_target(&insn) {
            is_leader[target] = true;
            program.is_target[target] = true;
        }
        if ends_block(op) {
            is_leader[next] = true;
        }
        if matches!(op, Op::CallU8(id) if id as u16 == CAP_GPIO_OPEN)
            || matches!(op, Op::CallU16(CAP_GPIO_OPEN))
        {
            if program.open_site_count == MAX_NATIVE_OPEN_SITES {
                return Err(NativeEjectError::TooManyOpenSites(ip));
            }
            program.open_sites[program.open_site_count] = ip;
            program.open_site_count += 1;
        }
        program.insns[program.insn_count] = Some(insn);
        program.insn_count += 1;
        ip = next;
    }
    for (offset, &leader) in is_leader.iter().enumerate().take(code.len()) {
        if leader {
            if program.block_count == MAX_NATIVE_BLOCKS {
                return Err(NativeEjectError::TooManyBlocks);
            }
            program.leaders[program.block_count] = offset;
            program.block_count += 1;
        }
    }
    Ok(program)
}

fn capability(op: Op) -> Option<u16> {
    match op {
        Op::CallU8(id) => Some(id as u16),
        Op::CallU16(id) => Some(id),
        _ => None,
    }
}

fn pop(state: &mut State, ip: usize) -> Result<Abs, NativeEjectError> {
    if state.depth == 0 {
        return Err(NativeEjectError::StackUnderflow(ip));
    }
    state.depth -= 1;
    Ok(state.stack[state.depth as usize])
}

fn push(state: &mut State, value: Abs, ip: usize, max_depth: u8) -> Result<(), NativeEjectError> {
    if state.depth >= max_depth {
        return Err(NativeEjectError::StackTooDeep(ip));
    }
    state.stack[state.depth as usize] = value;
    state.depth += 1;
    Ok(())
}

/// The VM's `pop_u32`: any unsigned integer.
fn pop_int(state: &mut State, ip: usize) -> Result<(), NativeEjectError> {
    match pop(state, ip)? {
        Abs::Int { .. } => Ok(()),
        _ => Err(NativeEjectError::TypeMismatch(ip)),
    }
}

/// The VM's `pop_u16`: a `u8` or `u16`, never a `u32`.
fn pop_u16(state: &mut State, ip: usize) -> Result<Option<u32>, NativeEjectError> {
    match pop(state, ip)? {
        Abs::Int {
            width: Width::U8 | Width::U16,
            konst,
        } => Ok(konst),
        _ => Err(NativeEjectError::TypeMismatch(ip)),
    }
}

fn pop_bool(state: &mut State, ip: usize) -> Result<(), NativeEjectError> {
    match pop(state, ip)? {
        Abs::Bool => Ok(()),
        _ => Err(NativeEjectError::TypeMismatch(ip)),
    }
}

/// Pop a handle that must be open; returns its site and pin.
fn pop_open_handle(state: &mut State, ip: usize) -> Result<(u8, u16), NativeEjectError> {
    match pop(state, ip)? {
        Abs::Handle { site, pin } if state.open & (1 << site) != 0 => Ok((site, pin)),
        Abs::Handle { .. } => Err(NativeEjectError::HandleNotOpen(ip)),
        _ => Err(NativeEjectError::TypeMismatch(ip)),
    }
}

/// How control leaves one instruction.
enum Flow {
    Next,
    Jump(usize),
    Branch(usize),
    Exit,
}

/// Apply one instruction to the abstract state (the abstract interpreter).
fn transfer(
    program: &Program,
    state: &mut State,
    insn: Insn,
    target: &NativeTarget,
    max_depth: u8,
) -> Result<Flow, NativeEjectError> {
    let ip = insn.ip;
    let int = |width| Abs::Int { width, konst: None };
    match insn.op {
        Op::Halt => return exit_checks(state, ip),
        Op::Nop => {}
        Op::PushFalse | Op::PushTrue => push(state, Abs::Bool, ip, max_depth)?,
        Op::PushU8(v) => push(
            state,
            Abs::Int {
                width: Width::U8,
                konst: Some(v as u32),
            },
            ip,
            max_depth,
        )?,
        Op::PushU16(v) => push(
            state,
            Abs::Int {
                width: Width::U16,
                konst: Some(v as u32),
            },
            ip,
            max_depth,
        )?,
        Op::PushU32(v) => push(
            state,
            Abs::Int {
                width: Width::U32,
                konst: Some(v),
            },
            ip,
            max_depth,
        )?,
        Op::PushI16(_) | Op::PushBytes { .. } => {
            return Err(NativeEjectError::UnsupportedInstruction(ip))
        }
        Op::Dup => {
            let a = pop(state, ip)?;
            push(state, a, ip, max_depth)?;
            push(state, a, ip, max_depth)?;
        }
        Op::Drop => {
            pop(state, ip)?;
        }
        Op::Swap => {
            let b = pop(state, ip)?;
            let a = pop(state, ip)?;
            push(state, b, ip, max_depth)?;
            push(state, a, ip, max_depth)?;
        }
        Op::Over => {
            if state.depth < 2 {
                return Err(NativeEjectError::StackUnderflow(ip));
            }
            let a = state.top(1);
            push(state, a, ip, max_depth)?;
        }
        Op::LocalGet(i) => {
            let value = state.locals[i as usize];
            push(state, value, ip, max_depth)?;
        }
        Op::LocalSet(i) => {
            let value = pop(state, ip)?;
            state.locals[i as usize] = value;
        }
        Op::AddU32
        | Op::SubU32
        | Op::MulU32
        | Op::AndU32
        | Op::OrU32
        | Op::XorU32
        | Op::ShlU32
        | Op::ShrU32 => {
            pop_int(state, ip)?;
            pop_int(state, ip)?;
            push(state, int(Width::U32), ip, max_depth)?;
        }
        Op::EqU32 | Op::LtU32 => {
            pop_int(state, ip)?;
            pop_int(state, ip)?;
            push(state, Abs::Bool, ip, max_depth)?;
        }
        Op::NezU32 => {
            pop_int(state, ip)?;
            push(state, Abs::Bool, ip, max_depth)?;
        }
        Op::BoolToU32 => {
            pop_bool(state, ip)?;
            push(state, int(Width::U32), ip, max_depth)?;
        }
        Op::JumpS8(_) => return Ok(Flow::Jump(jump_target(&insn).unwrap_or(usize::MAX))),
        Op::JumpIfFalseS8(_) | Op::JumpIfTrueS8(_) => {
            pop_bool(state, ip)?;
            return Ok(Flow::Branch(jump_target(&insn).unwrap_or(usize::MAX)));
        }
        Op::ReturnTop => {
            match pop(state, ip)? {
                Abs::Bool
                | Abs::Int {
                    width: Width::U8 | Width::U16 | Width::U32,
                    ..
                } => {}
                _ => return Err(NativeEjectError::UnsupportedReturn(ip)),
            }
            return exit_checks(state, ip);
        }
        Op::CallU8(_) | Op::CallU16(_) => {
            let id = capability(insn.op).unwrap_or(0);
            match id {
                CAP_GPIO_OPEN => {
                    let mode = match pop(state, ip)? {
                        Abs::Int {
                            width: Width::U8,
                            konst: Some(m),
                        } if m <= 3 => m,
                        Abs::Int {
                            width: Width::U8, ..
                        } => return Err(NativeEjectError::NonConstantGpioArgument(ip)),
                        _ => return Err(NativeEjectError::TypeMismatch(ip)),
                    };
                    let _ = mode;
                    let pin = pop_u16(state, ip)?
                        .ok_or(NativeEjectError::NonConstantGpioArgument(ip))?
                        as u16;
                    let site = program.site_of(ip);
                    let busy = (0..program.open_site_count).any(|other| {
                        state.open & (1 << other) != 0 && state.open_pins[other] == pin
                    });
                    if busy || state.open & (1 << site) != 0 {
                        return Err(NativeEjectError::PinAlreadyOpen { ip, pin });
                    }
                    if state.open.count_ones() as u8 >= target.max_open_handles {
                        return Err(NativeEjectError::TooManyOpenHandles(ip));
                    }
                    state.open |= 1 << site;
                    state.open_pins[site as usize] = pin;
                    push(state, Abs::Handle { site, pin }, ip, max_depth)?;
                }
                CAP_GPIO_WRITE => {
                    pop_bool(state, ip)?;
                    pop_open_handle(state, ip)?;
                }
                CAP_GPIO_READ => {
                    pop_open_handle(state, ip)?;
                    push(state, Abs::Bool, ip, max_depth)?;
                }
                CAP_GPIO_CLOSE => {
                    let (site, _) = pop_open_handle(state, ip)?;
                    state.open &= !(1 << site);
                    state.open_pins[site as usize] = 0;
                }
                CAP_TIME_SLEEP_MS => {
                    pop_u16(state, ip)?;
                }
                CAP_TIME_NOW_MS => push(state, int(Width::U32), ip, max_depth)?,
                other => return Err(NativeEjectError::UnsupportedCapability { ip, id: other }),
            }
        }
    }
    Ok(Flow::Next)
}

fn exit_checks(state: &State, ip: usize) -> Result<Flow, NativeEjectError> {
    if state.open != 0 {
        return Err(NativeEjectError::HandleOpenAtExit(ip));
    }
    Ok(Flow::Exit)
}

/// Run the abstract interpreter to a fixed point. Returns each block's
/// entry state (`None` for unreachable blocks).
fn analyse(
    program: &Program,
    target: &NativeTarget,
    max_depth: u8,
) -> Result<[Option<State>; MAX_NATIVE_BLOCKS], NativeEjectError> {
    let mut entry: [Option<State>; MAX_NATIVE_BLOCKS] = [None; MAX_NATIVE_BLOCKS];
    let mut pending = [false; MAX_NATIVE_BLOCKS];
    entry[0] = Some(State::ENTRY);
    pending[0] = true;

    // Every merge either adds a block or widens a constant to "unknown",
    // and neither can happen forever, so this terminates.
    while let Some(block) = pending[..program.block_count].iter().position(|&p| p) {
        pending[block] = false;
        let mut state = entry[block].expect("pending blocks have a state");
        let mut successors: [Option<usize>; 2] = [None, None];
        let mut fell_through = true;
        for insn in program.block_insns(block) {
            match transfer(program, &mut state, insn, target, max_depth)? {
                Flow::Next => {}
                Flow::Jump(t) => {
                    successors[0] = Some(t);
                    fell_through = false;
                }
                Flow::Branch(t) => successors[0] = Some(t),
                Flow::Exit => fell_through = false,
            }
        }
        if fell_through {
            let end = if block + 1 < program.block_count {
                program.leaders[block + 1]
            } else {
                program.code_len
            };
            successors[1] = Some(end);
        }
        for successor in successors.into_iter().flatten() {
            if successor == program.code_len {
                // Running off the end halts the VM.
                exit_checks(&state, successor)?;
                continue;
            }
            let next = program
                .block_of(successor)
                .ok_or(NativeEjectError::MergeConflict(successor))?;
            let merged = match entry[next] {
                None => state,
                Some(old) => merge(&old, &state, successor)?,
            };
            if entry[next] != Some(merged) {
                entry[next] = Some(merged);
                pending[next] = true;
            }
        }
    }
    Ok(entry)
}

/// Words C reserves. A function called `int` would only be caught later, by
/// the firmware's compiler, as a baffling syntax error.
const C_KEYWORDS: &[&str] = &[
    "auto",
    "break",
    "case",
    "char",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "register",
    "restrict",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "unsigned",
    "void",
    "volatile",
    "while",
    "_Alignas",
    "_Alignof",
    "_Atomic",
    "_Bool",
    "_Complex",
    "_Generic",
    "_Imaginary",
    "_Noreturn",
    "_Static_assert",
    "_Thread_local",
];

/// C23 keywords, which C17 compilers may already treat as such.
const C23_KEYWORDS: &[&str] = &[
    "alignas",
    "alignof",
    "bool",
    "constexpr",
    "false",
    "nullptr",
    "static_assert",
    "thread_local",
    "true",
    "typeof",
    "typeof_unqual",
];

/// Names the generated function declares inside itself. A function with one
/// of these names is shadowed by its own local, which `-Wshadow -Werror`
/// firmware builds reject.
const GENERATED_LOCALS: &[&str] = &["result", "h", "t0", "t1"];

/// Whether `name` can be the generated function's name: a C identifier that
/// is not a keyword, not reserved by the C standard, and not one the ejected
/// code or its header already uses.
///
/// | refused                         | because                                  |
/// |---------------------------------|------------------------------------------|
/// | `int`, `_Bool`, `bool`, `true`  | C (and C23) keywords                     |
/// | `__x`, `_X`                     | reserved for the implementation          |
/// | `uint8_t`, `my_t`               | `*_t` is reserved for types (POSIX)      |
/// | `INT8_MAX`, `UINT_C`            | `INT*`/`UINT*` ending `_MAX`, `_MIN`, `_C` are `<stdint.h>`'s |
/// | `bvm_x`, `BVM_X`                | the native ABI's own namespace           |
/// | `s0`, `l3`, `t0`, `h`, `result` | locals of the generated function         |
fn is_c_identifier(name: &str) -> bool {
    if C_KEYWORDS.contains(&name)
        || C23_KEYWORDS.contains(&name)
        || GENERATED_LOCALS.contains(&name)
        || name.starts_with("__")
        || (name.starts_with('_') && name[1..].starts_with(|c: char| c.is_ascii_uppercase()))
        || name.ends_with("_t")
        || name.starts_with("bvm_")
        || name.starts_with("BVM_")
        || ((name.starts_with("INT") || name.starts_with("UINT"))
            && (name.ends_with("_MAX") || name.ends_with("_MIN") || name.ends_with("_C")))
        || is_stack_or_local_name(name)
    {
        return false;
    }
    let mut chars = name.chars();
    matches!(chars.next(), Some('a'..='z' | 'A'..='Z' | '_'))
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= 63
}

/// `s<digits>` and `l<digits>`: the generated stack-slot and local variables.
fn is_stack_or_local_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some('s' | 'l')) && name.len() > 1 && chars.all(|c| c.is_ascii_digit())
}

/// Admit `module_bytes` and write one C function named `function` to `out`.
///
/// The function has the signature
/// `bvm_native_result_t function(void)` and calls the hooks declared in
/// `bvm_native.h` (see [`write_native_header`]). Nothing is written unless
/// the whole module is admitted.
pub fn eject_native_c<W: Write>(
    module_bytes: &[u8],
    function: &str,
    target: &NativeTarget,
    out: &mut W,
) -> Result<NativeSummary, NativeEjectError> {
    if !is_c_identifier(function) {
        return Err(NativeEjectError::InvalidFunctionName);
    }
    let module = parse_module(module_bytes).map_err(NativeEjectError::Module)?;
    // Refuse oversized code before validating it: validation cost grows with
    // code length times jump count, and code this long is refused anyway.
    if module.code.len() > MAX_NATIVE_CODE {
        return Err(NativeEjectError::CodeTooLarge(module.code.len()));
    }
    if module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0 {
        return Err(NativeEjectError::PersistentHandlesUnsupported);
    }
    let max_depth = target.max_stack.min(MAX_NATIVE_DEPTH as u8);
    // The same structural validation the VM performs, against the only
    // capabilities this ejector can lower.
    validate(&module, CapabilitySet::blink_mvp(), max_depth).map_err(NativeEjectError::Validate)?;
    let mut program = decode_program(module.code)?;
    let entry = analyse(&program, target, max_depth)?;

    // Gather emission facts from the fixed point before writing anything.
    let mut deepest = 0u8;
    let mut locals_used = 0u8;
    // A C label that nothing jumps to is a compiler warning, and firmware
    // builds use `-Werror`. So record only what *reachable* code refers to:
    // `decode_program` also saw jumps in dead code, which are never emitted.
    let mut referenced = [false; MAX_NATIVE_CODE + 1];
    let mut uses_fault = false;
    for insn in program.insns[..program.insn_count].iter().flatten() {
        if let Op::LocalGet(i) | Op::LocalSet(i) = insn.op {
            locals_used |= 1 << i;
        }
    }
    for (block, block_entry) in entry.iter().enumerate().take(program.block_count) {
        let Some(mut state) = *block_entry else {
            continue;
        };
        for insn in program.block_insns(block) {
            // Every slot an instruction writes is below the depth after it,
            // except SWAP, which writes below the depth it started with.
            deepest = deepest.max(state.depth);
            let flow = transfer(&program, &mut state, insn, target, max_depth)?;
            deepest = deepest.max(state.depth);
            if let Flow::Jump(t) | Flow::Branch(t) = flow {
                referenced[t] = true;
            }
            // Every hook can report an error.
            uses_fault |= capability(insn.op).is_some();
            if !matches!(flow, Flow::Next) {
                break;
            }
        }
    }

    program.is_target = referenced;

    let summary = NativeSummary {
        module_crc32: crc32_ieee(module_bytes),
        module_len: module_bytes.len(),
        instructions: program.insn_count,
        blocks: program.block_count,
        max_depth: deepest,
        locals_used: locals_used.count_ones() as u8,
    };

    let mut emitter = Emitter {
        out,
        program: &program,
        entry: &entry,
        target,
        max_depth,
    };
    emitter.function(function, &summary, deepest, locals_used, uses_fault)?;
    Ok(summary)
}

struct Emitter<'a, W: Write> {
    out: &'a mut W,
    program: &'a Program,
    entry: &'a [Option<State>; MAX_NATIVE_BLOCKS],
    target: &'a NativeTarget,
    max_depth: u8,
}

impl<W: Write> Emitter<'_, W> {
    fn function(
        &mut self,
        name: &str,
        summary: &NativeSummary,
        deepest: u8,
        locals_used: u8,
        uses_fault: bool,
    ) -> Result<(), NativeEjectError> {
        writeln!(
            self.out,
            "/* Ejected by board-vm-eject native_c from a {}-byte BVM1 module, CRC32 {:08X}.\n   Do not edit: regenerate from the module. */",
            summary.module_len, summary.module_crc32
        )?;
        writeln!(self.out, "bvm_native_result_t {name}(void) {{")?;
        writeln!(
            self.out,
            "  bvm_native_result_t result = {{BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u}};"
        )?;
        // `(void)` marks a variable that only ever holds a handle (and so is
        // never read) as intentionally unused, keeping -Wall builds quiet.
        for d in 0..deepest {
            writeln!(self.out, "  uint32_t s{d} = 0u; (void)s{d};")?;
        }
        for i in 0..MAX_LOCALS as u8 {
            if locals_used & (1 << i) != 0 {
                writeln!(self.out, "  uint32_t l{i} = 0u; (void)l{i};")?;
            }
        }
        writeln!(self.out, "  uint32_t t0 = 0u, t1 = 0u;")?;
        writeln!(self.out, "  int32_t h = 0;")?;
        writeln!(self.out, "  (void)t0; (void)t1; (void)h;")?;

        for block in 0..self.program.block_count {
            let Some(mut state) = self.entry[block] else {
                continue; // unreachable code is never executed by the VM
            };
            for insn in self.program.block_insns(block) {
                if self.program.is_target[insn.ip] {
                    writeln!(self.out, "L{}:", insn.ip)?;
                }
                let before = state;
                let flow = transfer(self.program, &mut state, insn, self.target, self.max_depth)?;
                self.instruction(insn, &before, &state)?;
                if !matches!(flow, Flow::Next) {
                    break;
                }
            }
        }
        // Falling off the end, or jumping to the end, halts with no value.
        if self.program.is_target[self.program.code_len] {
            writeln!(self.out, "L{}:", self.program.code_len)?;
        }
        writeln!(self.out, "  result.status = BVM_NATIVE_HALTED;")?;
        writeln!(self.out, "  return result;")?;
        if uses_fault {
            writeln!(self.out, "fault:")?;
            writeln!(self.out, "  result.status = BVM_NATIVE_FAULTED;")?;
            writeln!(self.out, "  return result;")?;
        }
        writeln!(self.out, "}}")?;
        Ok(())
    }

    /// Emit C for one instruction. `before`/`after` are the abstract states
    /// around it; handles have no C variable, so moves of a handle are
    /// skipped.
    fn instruction(
        &mut self,
        insn: Insn,
        before: &State,
        after: &State,
    ) -> Result<(), NativeEjectError> {
        let d = before.depth as usize;
        let is_value = |abs: Abs| !matches!(abs, Abs::Handle { .. } | Abs::Unset);
        let o = &mut *self.out;
        match insn.op {
            Op::Halt => {
                writeln!(o, "  result.status = BVM_NATIVE_HALTED;")?;
                writeln!(o, "  return result;")?;
            }
            Op::Nop | Op::Drop => {}
            Op::PushFalse => writeln!(o, "  s{d} = 0u;")?,
            Op::PushTrue => writeln!(o, "  s{d} = 1u;")?,
            Op::PushU8(v) => writeln!(o, "  s{d} = {v}u;")?,
            Op::PushU16(v) => writeln!(o, "  s{d} = {v}u;")?,
            Op::PushU32(v) => writeln!(o, "  s{d} = {v}u;")?,
            Op::PushI16(_) | Op::PushBytes { .. } => {
                return Err(NativeEjectError::UnsupportedInstruction(insn.ip))
            }
            Op::Dup => {
                if is_value(before.stack[d - 1]) {
                    writeln!(o, "  s{d} = s{};", d - 1)?;
                }
            }
            Op::Over => {
                if is_value(before.stack[d - 2]) {
                    writeln!(o, "  s{d} = s{};", d - 2)?;
                }
            }
            Op::Swap => {
                writeln!(o, "  t0 = s{}; t1 = s{};", d - 1, d - 2)?;
                if is_value(after.stack[d - 2]) {
                    writeln!(o, "  s{} = t0;", d - 2)?;
                }
                if is_value(after.stack[d - 1]) {
                    writeln!(o, "  s{} = t1;", d - 1)?;
                }
            }
            Op::LocalGet(i) => {
                if is_value(before.locals[i as usize]) {
                    writeln!(o, "  s{d} = l{i};")?;
                }
            }
            Op::LocalSet(i) => {
                if is_value(before.stack[d - 1]) {
                    writeln!(o, "  l{i} = s{};", d - 1)?;
                }
            }
            Op::AddU32 => writeln!(o, "  s{0} = s{0} + s{1};", d - 2, d - 1)?,
            Op::SubU32 => writeln!(o, "  s{0} = s{0} - s{1};", d - 2, d - 1)?,
            Op::MulU32 => writeln!(o, "  s{0} = s{0} * s{1};", d - 2, d - 1)?,
            Op::AndU32 => writeln!(o, "  s{0} = s{0} & s{1};", d - 2, d - 1)?,
            Op::OrU32 => writeln!(o, "  s{0} = s{0} | s{1};", d - 2, d - 1)?,
            Op::XorU32 => writeln!(o, "  s{0} = s{0} ^ s{1};", d - 2, d - 1)?,
            Op::ShlU32 => writeln!(o, "  s{0} = s{0} << (s{1} & 31u);", d - 2, d - 1)?,
            Op::ShrU32 => writeln!(o, "  s{0} = s{0} >> (s{1} & 31u);", d - 2, d - 1)?,
            Op::EqU32 => writeln!(o, "  s{0} = (uint32_t)(s{0} == s{1});", d - 2, d - 1)?,
            Op::LtU32 => writeln!(o, "  s{0} = (uint32_t)(s{0} < s{1});", d - 2, d - 1)?,
            Op::NezU32 => writeln!(o, "  s{0} = (uint32_t)(s{0} != 0u);", d - 1)?,
            Op::BoolToU32 => {} // booleans are already 0 or 1
            Op::JumpS8(_) => writeln!(o, "  goto L{};", jump_target(&insn).unwrap_or(0))?,
            Op::JumpIfFalseS8(_) => writeln!(
                o,
                "  if (!s{}) goto L{};",
                d - 1,
                jump_target(&insn).unwrap_or(0)
            )?,
            Op::JumpIfTrueS8(_) => writeln!(
                o,
                "  if (s{}) goto L{};",
                d - 1,
                jump_target(&insn).unwrap_or(0)
            )?,
            Op::ReturnTop => {
                let kind = match before.stack[d - 1] {
                    Abs::Bool => "BVM_NATIVE_BOOL",
                    Abs::Int {
                        width: Width::U8, ..
                    } => "BVM_NATIVE_U8",
                    Abs::Int {
                        width: Width::U16, ..
                    } => "BVM_NATIVE_U16",
                    _ => "BVM_NATIVE_U32",
                };
                writeln!(o, "  result.kind = {kind};")?;
                writeln!(o, "  result.value = s{};", d - 1)?;
                writeln!(o, "  result.status = BVM_NATIVE_HALTED;")?;
                writeln!(o, "  return result;")?;
            }
            Op::CallU8(_) | Op::CallU16(_) => match capability(insn.op).unwrap_or(0) {
                CAP_GPIO_OPEN => {
                    let Abs::Handle { pin, .. } = after.stack[d - 2] else {
                        return Err(NativeEjectError::TypeMismatch(insn.ip));
                    };
                    let Abs::Int {
                        konst: Some(mode), ..
                    } = before.stack[d - 1]
                    else {
                        return Err(NativeEjectError::NonConstantGpioArgument(insn.ip));
                    };
                    writeln!(
                        o,
                        "  if (bvm_hook_gpio_open({pin}u, {mode}u) < 0) goto fault;"
                    )?;
                }
                CAP_GPIO_WRITE => {
                    let pin = handle_pin(before.stack[d - 2], insn.ip)?;
                    writeln!(
                        o,
                        "  if (bvm_hook_gpio_write({pin}u, (uint8_t)s{}) < 0) goto fault;",
                        d - 1
                    )?;
                }
                CAP_GPIO_READ => {
                    let pin = handle_pin(before.stack[d - 1], insn.ip)?;
                    writeln!(o, "  h = bvm_hook_gpio_read({pin}u);")?;
                    writeln!(o, "  if (h < 0) goto fault;")?;
                    // A C driver may report HIGH as any positive number (a
                    // masked register bit, say). The VM's value is a bool, so
                    // normalise, or `BOOL_TO_U32` would expose the raw number.
                    writeln!(o, "  s{} = (uint32_t)(h != 0);", d - 1)?;
                }
                CAP_GPIO_CLOSE => {
                    let pin = handle_pin(before.stack[d - 1], insn.ip)?;
                    writeln!(o, "  if (bvm_hook_gpio_close({pin}u) < 0) goto fault;")?;
                }
                CAP_TIME_SLEEP_MS => writeln!(
                    o,
                    "  if (bvm_hook_sleep_ms((uint16_t)s{}) < 0) goto fault;",
                    d - 1
                )?,
                // A lost clock faults here, as `time.now_ms` does on the VM
                // (`BoardHal::read_clock_ms`): a program waiting on time
                // alone would otherwise wait for ever on a stopped one.
                CAP_TIME_NOW_MS => writeln!(o, "  if (bvm_hook_now_ms(&s{d}) < 0) goto fault;")?,
                other => {
                    return Err(NativeEjectError::UnsupportedCapability {
                        ip: insn.ip,
                        id: other,
                    })
                }
            },
        }
        Ok(())
    }
}

fn handle_pin(abs: Abs, ip: usize) -> Result<u16, NativeEjectError> {
    match abs {
        Abs::Handle { pin, .. } => Ok(pin),
        _ => Err(NativeEjectError::TypeMismatch(ip)),
    }
}

/// The C header every ejected function and every hook implementation
/// includes. The firmware supplies the six hooks; the VM build calls the
/// same hooks through its `BoardHal`, so both deployments measure and
/// drive the hardware through identical code.
pub fn write_native_header<W: Write>(out: &mut W) -> fmt::Result {
    out.write_str(
        "/* Board VM native ejection ABI (board-vm-eject native_c). */\n\
#ifndef BVM_NATIVE_H\n\
#define BVM_NATIVE_H\n\
#include <stdint.h>\n\
#ifdef __cplusplus\n\
extern \"C\" {\n\
#endif\n\
#define BVM_NATIVE_HALTED 0u\n\
#define BVM_NATIVE_FAULTED 1u\n\
#define BVM_NATIVE_UNIT 0u\n\
#define BVM_NATIVE_BOOL 1u\n\
#define BVM_NATIVE_U8 2u\n\
#define BVM_NATIVE_U16 3u\n\
#define BVM_NATIVE_U32 4u\n\
typedef struct { uint8_t status; uint8_t kind; uint32_t value; } bvm_native_result_t;\n\
/* Hooks return a negative value on a hardware error. */\n\
/* bvm_hook_gpio_read returns 0 for LOW and any positive value for HIGH. */\n\
int32_t bvm_hook_gpio_open(uint16_t pin, uint8_t mode);\n\
int32_t bvm_hook_gpio_write(uint16_t pin, uint8_t level);\n\
int32_t bvm_hook_gpio_read(uint16_t pin);\n\
int32_t bvm_hook_gpio_close(uint16_t pin);\n\
int32_t bvm_hook_sleep_ms(uint16_t duration_ms);\n\
/* bvm_hook_now_ms always writes the last time it trusts, and returns a\n\
   negative value when the clock is lost. */\n\
int32_t bvm_hook_now_ms(uint32_t *now_ms);\n\
#ifdef __cplusplus\n\
}\n\
#endif\n\
#endif\n",
    )
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use board_vm_asm::Assembler;
    use std::string::String;

    const OPEN: Op = Op::CallU8(CAP_GPIO_OPEN as u8);
    const WRITE: Op = Op::CallU8(CAP_GPIO_WRITE as u8);
    const READ: Op = Op::CallU8(CAP_GPIO_READ as u8);
    const CLOSE: Op = Op::CallU8(CAP_GPIO_CLOSE as u8);
    const SLEEP: Op = Op::CallU8(CAP_TIME_SLEEP_MS as u8);
    const NOW: Op = Op::CallU8(CAP_TIME_NOW_MS as u8);

    fn module(asm: &Assembler) -> std::vec::Vec<u8> {
        asm.finish(8, 0, CapabilitySet::blink_mvp(), 16).unwrap()
    }

    fn eject(bytes: &[u8]) -> Result<String, NativeEjectError> {
        let mut out = String::new();
        eject_native_c(bytes, "program", &NativeTarget::ESP32_BENCH, &mut out)?;
        Ok(out)
    }

    /// open(pin 2, output) into local 0, then the caller's body, then close.
    fn with_led(body: impl FnOnce(&mut Assembler)) -> Assembler {
        let mut asm = Assembler::new();
        asm.op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(OPEN)
            .op(Op::LocalSet(0));
        body(&mut asm);
        asm.op(Op::LocalGet(0)).op(CLOSE);
        asm
    }

    #[test]
    fn counted_loop_lowers_to_scalar_variables_and_gotos() {
        let asm = with_led(|asm| {
            asm.op(Op::PushU16(1000)).op(Op::LocalSet(1));
            let top = asm.label();
            asm.bind(top);
            asm.op(Op::LocalGet(0))
                .op(Op::LocalGet(1))
                .op(Op::PushU8(1))
                .op(Op::AndU32);
            asm.op(Op::NezU32).op(WRITE);
            asm.op(Op::LocalGet(1))
                .op(Op::PushU8(1))
                .op(Op::SubU32)
                .op(Op::LocalSet(1));
            asm.op(Op::LocalGet(1)).op(Op::NezU32).jump_if_true(top);
        });
        let c = eject(&module(&asm)).unwrap();
        assert!(c.contains("bvm_native_result_t program(void) {"), "{c}");
        assert!(
            c.contains("if (bvm_hook_gpio_open(2u, 1u) < 0) goto fault;"),
            "{c}"
        );
        assert!(
            c.contains("if (bvm_hook_gpio_write(2u, (uint8_t)s1) < 0) goto fault;"),
            "{c}"
        );
        assert!(c.contains("s0 = s0 - s1;"), "{c}");
        assert!(c.contains("if (s0) goto L"), "{c}");
        assert!(
            c.contains("if (bvm_hook_gpio_close(2u) < 0) goto fault;"),
            "{c}"
        );
        // Handles have no C variable: local 0 holds only the handle.
        assert!(!c.contains("l0 = s"), "{c}");
        // Output is deterministic for the same module.
        assert_eq!(c, eject(&module(&asm)).unwrap());
    }

    #[test]
    fn read_and_return_value_lower_with_kinds() {
        let mut asm = Assembler::new();
        asm.op(Op::PushU8(4))
            .op(Op::PushU8(2))
            .op(OPEN)
            .op(Op::LocalSet(0));
        asm.op(Op::LocalGet(0))
            .op(READ)
            .op(Op::BoolToU32)
            .op(Op::LocalSet(1));
        asm.op(Op::LocalGet(0)).op(CLOSE);
        asm.op(Op::LocalGet(1)).op(Op::ReturnTop);
        let c = eject(&module(&asm)).unwrap();
        assert!(c.contains("h = bvm_hook_gpio_read(4u);"), "{c}");
        assert!(c.contains("result.kind = BVM_NATIVE_U32;"), "{c}");
        let mut asm = Assembler::new();
        asm.op(Op::PushU16(7))
            .op(SLEEP)
            .op(Op::PushU8(9))
            .op(Op::ReturnTop);
        let c = eject(&module(&asm)).unwrap();
        assert!(c.contains("bvm_hook_sleep_ms((uint16_t)s0)"), "{c}");
        assert!(c.contains("result.kind = BVM_NATIVE_U8;"), "{c}");
    }

    #[test]
    fn constants_that_differ_on_merging_paths_widen_instead_of_refusing() {
        let mut asm = Assembler::new();
        let other = asm.label();
        let join = asm.label();
        asm.op(Op::PushTrue).jump_if_true(other);
        asm.op(Op::PushU16(10)).jump(join);
        asm.bind(other).op(Op::PushU16(20));
        asm.bind(join).op(SLEEP).op(Op::Halt);
        assert!(eject(&module(&asm)).is_ok());
    }

    fn refusal(asm: &Assembler) -> NativeEjectError {
        eject(&module(asm)).unwrap_err()
    }

    #[test]
    fn refuses_a_sleep_argument_the_vm_would_reject() {
        let mut asm = Assembler::new();
        asm.op(Op::PushU32(5)).op(SLEEP).op(Op::Halt); // VM: pop_u16 of u32
        assert_eq!(refusal(&asm), NativeEjectError::TypeMismatch(5));
    }

    #[test]
    fn refuses_merges_with_different_depths_or_types() {
        // Different depths at a join: admission refuses it now (BVM02, "Stack
        // depth on every path"), before the ejector's own analysis runs, so the
        // assembler cannot even produce the module.
        let mut asm = Assembler::new();
        let join = asm.label();
        asm.op(Op::PushTrue).jump_if_true(join).op(Op::PushU8(1));
        asm.bind(join).op(Op::Halt);
        assert!(matches!(
            asm.finish(8, 0, CapabilitySet::blink_mvp(), 16),
            Err(board_vm_asm::AsmError::Validate(
                board_vm_ir::ValidateError::StackDepthMismatch(5)
            ))
        ));
        // The ejector still checks depths itself where paths join, as a second
        // line of defence; that check is exercised on the states directly.
        let mut deeper = State::ENTRY;
        deeper.depth = 1;
        deeper.stack[0] = Abs::Bool;
        assert_eq!(
            merge(&State::ENTRY, &deeper, 5),
            Err(NativeEjectError::MergeConflict(5))
        );

        // Same depth, different types: admission does not judge types, so
        // the ejector's refusal is the one that applies.

        let mut asm = Assembler::new();
        let other = asm.label();
        let join = asm.label();
        asm.op(Op::PushTrue).jump_if_true(other);
        asm.op(Op::PushU8(1)).jump(join);
        asm.bind(other).op(Op::PushTrue);
        asm.bind(join).op(Op::Drop).op(Op::Halt);
        assert!(matches!(refusal(&asm), NativeEjectError::MergeConflict(_)));
    }

    #[test]
    fn refuses_handle_misuse() {
        // Never closed.
        let mut asm = Assembler::new();
        asm.op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(OPEN)
            .op(Op::Drop)
            .op(Op::Halt);
        assert!(matches!(
            refusal(&asm),
            NativeEjectError::HandleOpenAtExit(_)
        ));
        // Used after close.
        let asm = with_led(|_| {});
        let mut used = asm.clone();
        used.op(Op::LocalGet(0)).op(Op::PushTrue).op(WRITE);
        assert!(matches!(refusal(&used), NativeEjectError::HandleNotOpen(_)));
        // Same pin opened twice.
        let mut twice = Assembler::new();
        twice
            .op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(OPEN)
            .op(Op::LocalSet(0));
        twice
            .op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(OPEN)
            .op(Op::LocalSet(1));
        twice
            .op(Op::LocalGet(0))
            .op(CLOSE)
            .op(Op::LocalGet(1))
            .op(CLOSE);
        assert!(matches!(
            refusal(&twice),
            NativeEjectError::PinAlreadyOpen { pin: 2, .. }
        ));
        // Same pin opened twice after the first handle was dropped, in a
        // program that never exits (so the exit check never runs). The pin
        // used to be found by searching for its handle, and a dropped handle
        // made it look free.
        let mut dropped = Assembler::new();
        let spin = dropped.label();
        dropped
            .op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(OPEN)
            .op(Op::Drop)
            .op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(OPEN)
            .op(Op::Drop)
            .bind(spin)
            .jump(spin);
        assert!(matches!(
            refusal(&dropped),
            NativeEjectError::PinAlreadyOpen { pin: 2, .. }
        ));
        // Pin computed at runtime.
        let mut computed = Assembler::new();
        computed
            .op(Op::PushU8(1))
            .op(Op::PushU8(1))
            .op(Op::AddU32)
            .op(Op::PushU8(1))
            .op(OPEN);
        assert_eq!(refusal(&computed), NativeEjectError::TypeMismatch(7));
        // Opening in a loop without closing conflicts at the loop head.
        let mut looped = Assembler::new();
        let top = looped.label();
        looped
            .bind(top)
            .op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(OPEN)
            .op(Op::LocalSet(0));
        looped.op(Op::PushTrue).jump_if_true(top);
        assert!(matches!(
            refusal(&looped),
            NativeEjectError::MergeConflict(0)
        ));
    }

    #[test]
    fn open_and_close_inside_a_loop_is_admitted() {
        let mut asm = Assembler::new();
        asm.op(Op::PushU8(2)).op(Op::LocalSet(1));
        let top = asm.label();
        asm.bind(top);
        asm.op(Op::PushU8(2)).op(Op::PushU8(1)).op(OPEN).op(CLOSE);
        asm.op(Op::LocalGet(1))
            .op(Op::PushU8(1))
            .op(Op::SubU32)
            .op(Op::LocalSet(1));
        asm.op(Op::LocalGet(1)).op(Op::NezU32).jump_if_true(top);
        assert!(eject(&module(&asm)).is_ok());
    }

    #[test]
    fn refuses_capabilities_and_instructions_it_cannot_lower() {
        let mut asm = Assembler::new();
        asm.op(Op::PushI16(-1)).op(Op::Drop).op(Op::Halt);
        assert_eq!(refusal(&asm), NativeEjectError::UnsupportedInstruction(0));

        // pwm.write passes validation only with PWM, which the ejector's
        // validation set lacks, so it is refused before analysis.
        let mut asm = Assembler::new();
        asm.op(Op::PushU8(2))
            .op(Op::PushU16(10))
            .op(Op::CallU8(0x20))
            .op(Op::Halt);
        let bytes = asm
            .finish(4, 0, CapabilitySet::blink_mvp().with_pwm(), 16)
            .unwrap();
        assert!(matches!(eject(&bytes), Err(NativeEjectError::Validate(_))));
    }

    /// Code past the native limit is refused by length, before validation,
    /// whose cost grows with code length times jump count.
    #[test]
    fn oversized_code_is_refused_before_validation() {
        let mut asm = Assembler::new();
        for _ in 0..MAX_NATIVE_CODE {
            asm.op(Op::Nop);
        }
        asm.op(Op::Halt);
        assert_eq!(
            refusal(&asm),
            NativeEjectError::CodeTooLarge(MAX_NATIVE_CODE + 1)
        );
    }

    #[test]
    fn refusal_writes_nothing_and_bad_names_are_rejected() {
        let mut asm = Assembler::new();
        asm.op(Op::PushU32(5)).op(SLEEP).op(Op::Halt);
        let mut out = String::new();
        let bytes = module(&asm);
        assert!(eject_native_c(&bytes, "f", &NativeTarget::ESP32_BENCH, &mut out).is_err());
        assert!(out.is_empty());
        let mut ok = Assembler::new();
        ok.op(Op::Halt);
        for bad in [
            "",
            "1x",
            "a-b",
            "a b",
            "int",
            "return",
            "_Bool",
            "bool",
            "true",
            "nullptr",
            "__x",
            "_Reserved",
            "uint8_t",
            "my_t",
            "INT8_MAX",
            "UINT32_C",
            "bvm_x",
            "BVM_NATIVE_U8",
            "bvm_hook_gpio_open",
            "s0",
            "s12",
            "l3",
            "t0",
            "t1",
            "h",
            "result",
        ] {
            assert_eq!(
                eject_native_c(&module(&ok), bad, &NativeTarget::ESP32_BENCH, &mut out),
                Err(NativeEjectError::InvalidFunctionName),
                "{bad:?}"
            );
        }
        for good in [
            "f",
            "program",
            "s",
            "l",
            "sx",
            "s0x",
            "_private",
            "bench_workload",
            "int8",
        ] {
            out.clear();
            assert!(
                eject_native_c(&module(&ok), good, &NativeTarget::ESP32_BENCH, &mut out).is_ok(),
                "{good:?}"
            );
        }
    }

    #[test]
    fn too_many_open_handles_for_the_target_is_refused() {
        let mut asm = Assembler::new();
        for (i, pin) in [2u8, 4, 5, 12, 13].iter().enumerate() {
            asm.op(Op::PushU8(*pin))
                .op(Op::PushU8(1))
                .op(OPEN)
                .op(Op::LocalSet(i as u8));
        }
        for i in 0..5 {
            asm.op(Op::LocalGet(i)).op(CLOSE);
        }
        assert!(matches!(
            refusal(&asm),
            NativeEjectError::TooManyOpenHandles(_)
        ));
    }

    #[test]
    fn mixed_width_counters_work_in_arithmetic_but_not_as_typed_results() {
        // l0 starts as a u16 literal and becomes u32 after SUB_U32.
        let mut asm = Assembler::new();
        asm.op(Op::PushU16(3)).op(Op::LocalSet(0));
        let top = asm.label();
        asm.bind(top);
        asm.op(Op::LocalGet(0))
            .op(Op::PushU8(1))
            .op(Op::SubU32)
            .op(Op::LocalSet(0));
        asm.op(Op::LocalGet(0)).op(Op::NezU32).jump_if_true(top);
        let mut returns = asm.clone();
        returns.op(Op::LocalGet(0)).op(Op::ReturnTop);
        // After the loop l0 is u32 on the only exit path, so this is fine...
        assert!(eject(&module(&returns)).is_ok());
        // ...but a value that is u16 on one path and u32 on another is not a
        // valid sleep argument for the VM on every path.
        let mut sleeps = Assembler::new();
        let skip = sleeps.label();
        sleeps.op(Op::PushU16(3)).op(Op::LocalSet(0));
        sleeps.op(Op::PushTrue).jump_if_true(skip);
        sleeps
            .op(Op::LocalGet(0))
            .op(Op::PushU8(1))
            .op(Op::AddU32)
            .op(Op::LocalSet(0));
        sleeps.bind(skip).op(Op::LocalGet(0)).op(SLEEP).op(Op::Halt);
        assert!(matches!(
            refusal(&sleeps),
            NativeEjectError::TypeMismatch(_)
        ));
    }

    /// Regression: `fault:` was written even when nothing could jump to it,
    /// which fails a `-Werror` firmware build.
    #[test]
    fn a_program_without_hooks_has_no_fault_label() {
        let mut asm = Assembler::new();
        asm.op(Op::PushU8(1)).op(Op::ReturnTop);
        let c = eject(&module(&asm)).unwrap();
        assert!(!c.contains("fault:"), "{c}");
    }

    /// Regression: a jump in dead code still got its target a label, which
    /// nothing emitted then referred to (`-Wunused-label`).
    #[test]
    fn a_jump_only_from_unreachable_code_leaves_no_label() {
        let mut asm = Assembler::new();
        let here = asm.label();
        let after = asm.label();
        asm.bind(here)
            .op(Op::Nop)
            .jump(after)
            .jump(here)
            .bind(after);
        let c = eject(&module(&asm)).unwrap();
        assert!(!c.contains("L0:"), "{c}");
        assert!(c.contains("L5:") && c.contains("goto L5;"), "{c}");
    }

    /// Regression: a read hook returning e.g. 0x10 for HIGH made
    /// `BOOL_TO_U32` yield 16 where the VM yields 1.
    #[test]
    fn a_read_level_is_normalised_to_a_boolean() {
        let mut asm = Assembler::new();
        asm.op(Op::PushU8(2))
            .op(Op::PushU8(0))
            .op(OPEN)
            .op(Op::Dup)
            .op(READ);
        asm.op(Op::BoolToU32)
            .op(Op::Swap)
            .op(CLOSE)
            .op(Op::ReturnTop);
        let c = eject(&module(&asm)).unwrap();
        assert!(c.contains("(uint32_t)(h != 0);"), "{c}");
    }

    /// `time.now_ms` can fault like any other call, and a program whose only
    /// call it is still gets the label to fault to.
    #[test]
    fn a_time_read_is_checked_and_can_fault() {
        let mut asm = Assembler::new();
        asm.op(NOW).op(Op::ReturnTop);
        let c = eject(&module(&asm)).unwrap();
        assert!(
            c.contains("if (bvm_hook_now_ms(&s0) < 0) goto fault;"),
            "{c}"
        );
        assert!(c.contains("\nfault:\n"), "{c}");
        let mut h = String::new();
        write_native_header(&mut h).unwrap();
        assert!(
            h.contains("int32_t bvm_hook_now_ms(uint32_t *now_ms);"),
            "{h}"
        );
    }

    #[test]
    fn header_declares_every_hook() {
        let mut h = String::new();
        write_native_header(&mut h).unwrap();
        for hook in [
            "bvm_hook_gpio_open",
            "bvm_hook_gpio_write",
            "bvm_hook_gpio_read",
            "bvm_hook_gpio_close",
            "bvm_hook_sleep_ms",
            "bvm_hook_now_ms",
        ] {
            assert!(h.contains(hook), "{hook}");
        }
    }
}

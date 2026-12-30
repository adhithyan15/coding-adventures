//! RV32I backend for the typed CIR stage of the LANG pipeline.
//!
//! This backend deliberately consumes `CIRInstr`, never dynamic IIR.  It is a
//! small but executable scalar lane: supported functions lower to real RV32I
//! bytes, with RV32M multiplication plus unsigned wide division/modulo, and
//! `run_binary` executes those bytes in the in-tree simulator.
//!
//! ## Where values live: one stack slot per variable
//!
//! CIR is not SSA: `_n1` may be assigned on both arms of a branch, and a loop
//! reassigns its counter on every turn.  This lowering reads instructions in
//! text order, so it cannot know which assignment ran last.  It therefore
//! keeps **no value in a register between instructions**.  Every variable owns
//! an 8-byte slot in the function's frame, and each instruction is
//!
//! ```text
//!   load the operands from their slots into registers
//!   compute into different registers
//!   store the result, sign- or zero-extended to 64 bits, into its slot
//! ```
//!
//! So a variable is found in the same place on every path to an instruction.
//! An earlier register allocator tracked locations in text order and gave
//! silent wrong results and endless loops at every join (#23340).

use std::collections::{HashMap, HashSet};
use std::fmt;

use jit_core::backend::{Backend, FunctionContext};
use jit_core::cir::{CIRInstr, CIROperand, RAW_BYTES_LITERAL_NAME};
use riscv_encoder::{
    assemble, encode_add, encode_addi, encode_and, encode_andi, encode_beq, encode_bge, encode_bne,
    encode_div, encode_divu, encode_ecall, encode_jal, encode_lui, encode_mul, encode_mulhu,
    encode_lbu, encode_lw, encode_or, encode_ori, encode_rem, encode_remu, encode_sb, encode_sll,
    encode_slli, encode_slt,
    encode_sltu, encode_sra, encode_srai, encode_srl, encode_srli, encode_sub, encode_xor,
    encode_xori, encode_sw, A0, RET_WORD,
    X0_ZERO, X1_RA,
};
use riscv_simulator::{
    HostEvent, RiscVSimulator, HOST_ECALL_EXIT, HOST_ECALL_F64_ADD, HOST_ECALL_F64_CMP,
    HOST_ECALL_F64_DIV, HOST_ECALL_F64_FLOOR, HOST_ECALL_F64_MUL, HOST_ECALL_F64_SUB,
    HOST_ECALL_F64_TO_I64_TRUNC, HOST_ECALL_I64_TO_F64, HOST_ECALL_READ_BYTE,
    HOST_ECALL_SERVICE_REGISTER, HOST_ECALL_WRITE_BYTE, HOST_ECALL_WRITE_F64,
    HOST_ECALL_WRITE_I64,
};
use vm_core::value::Value;

const DEFAULT_MEMORY_SIZE: usize = 64 * 1024;
/// Stack headroom reserved above every image: one full default memory of
/// frames and heap.  Images bigger than the default memory get a bigger
/// simulated machine (image pages plus this reserve) instead of being
/// silently truncated to 64 KiB by [`Memory::write_byte`]'s drop of
/// out-of-range bytes; images that fit keep the exact historical map.
const STACK_RESERVE: usize = 64 * 1024;
const DEFAULT_STEP_LIMIT: usize = 100_000;
const MEMORY_BOUNDS_EXIT_CODE: i32 = 2;
/// Initial stack pointer the entry stub installs when nothing else has:
/// `0x10 << 12` = 64 KiB, the top of [`DEFAULT_MEMORY_SIZE`].
const RESET_STACK_TOP_UPPER: u32 = (DEFAULT_MEMORY_SIZE >> 12) as u32;
/// Size of [`entry_stub`], and therefore the entry function's byte offset in
/// every image [`compile_module`] produces.
pub const ENTRY_STUB_BYTES: usize = 6 * 4;
const ARG_REGISTERS: [u32; 8] = [10, 11, 12, 13, 14, 15, 16, 17];
const A1: u32 = 11;
const A2: u32 = 12;
const A3: u32 = 13;
const SCRATCH_REGISTER: u32 = 31;
const SECOND_SCRATCH_REGISTER: u32 = 27;
const DIVISION_TEMP_REGISTER: u32 = 18;
const DIVISION_BORROW_REGISTER: u32 = 19;
const DIVISION_COUNTER_REGISTER: u32 = 20;
const DIVISION_DIVISOR_LOW_REGISTER: u32 = 21;
const DIVISION_DIVISOR_HIGH_REGISTER: u32 = 22;
const DIVISION_LHS_SIGN_REGISTER: u32 = 23;
const DIVISION_QUOTIENT_SIGN_REGISTER: u32 = 24;
const DIVISION_DIVISOR_NONZERO_REGISTER: u32 = 25;
const VALUE_REGISTER_PAIRS: [(u32, u32); 3] = [(5, 6), (7, 28), (29, 30)];
const COMPARISON_HIGH_REGISTER: u32 = 20;
/// Bytes of frame given to each variable: a low and a high word.
const SLOT_BYTES: i32 = 8;
/// The largest frame a function may ask for: half of the simulated RAM, the
/// other half being left for code, data and callers.
const MAX_FRAME_BYTES: usize = DEFAULT_MEMORY_SIZE / 2;
const STACK_POINTER: u32 = 2;

/// A typed CIR function participating in one flat RV32I module image.
///
/// `compile_module` places the selected entry point first, then resolves its
/// direct calls to the remaining function bodies with PC-relative `jal` words.
pub struct ModuleFunction<'a> {
    pub context: FunctionContext<'a>,
    pub cir: &'a [CIRInstr],
}

/// The RV32I backend.  Stateless — every compilation gets fresh allocation.
#[derive(Debug, Default, Clone, Copy)]
pub struct Riscv32Backend;

impl Riscv32Backend {
    pub fn new() -> Self {
        Self
    }
}

/// Result of running a compiled RV32I function in the in-tree simulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    pub return_value: i32,
    pub return_value_high: u32,
    pub halted: bool,
    pub steps: usize,
    /// Signed integer values written through the simulator host ABI.
    pub output: Vec<i64>,
    /// Bytes written through the simulator character-output service.
    pub byte_output: Vec<u8>,
    /// Guest status supplied to the host exit service, if one was used.
    pub exit_code: Option<i32>,
}

/// Errors reported by the RISC-V scalar lowering and execution surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    InFunction {
        function: String,
        error: Box<BackendError>,
    },
    UnsupportedOp(String),
    UnsupportedType(String),
    /// A floating-point form is not supported by the RV32I lowering.
    ///
    /// `f64` transport values are the exception: they use an opaque low/high
    /// integer pair, and supported arithmetic, comparisons, and signed i64
    /// conversions use simulator host services. `f32` has no transport
    /// representation yet. See
    /// [`is_floating_point_type`] for the target-level reasoning.
    ///
    /// `site` names where the float showed up (`op "add_f64"`, or
    /// `parameter "mag"`) so a caller's message points at real CIR, not just
    /// "somewhere in this function".
    UnsupportedFloat { site: String, ty: String },
    InvalidOperand(String),
    UndefinedVariable(String),
    UndefinedLabel(String),
    ImmediateOutOfRange(i64),
    OutOfRegisters,
    TooManyArguments(usize),
    /// The function's variables need more stack than a frame may take.
    FrameTooLarge(usize),
    BranchOutOfRange { label: String, offset: i64 },
    CallOutOfRange { function: String, offset: i64 },
    ExecutionDidNotHalt { steps: usize },
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InFunction { function, error } => {
                write!(f, "riscv-backend: function {function:?}: {error}")
            }
            Self::UnsupportedOp(op) => write!(f, "riscv-backend: unsupported op {op:?}"),
            Self::UnsupportedType(ty) => {
                write!(f, "riscv-backend: unsupported RV32I scalar type {ty:?}")
            }
            Self::UnsupportedFloat { site, ty } => write!(
                f,
                "riscv-backend: {site} carries unsupported floating-point type {ty:?}, and \
                 RV32I is the base *integer* ISA — it has no floating-point registers (f32 \
                 needs the F extension, f64 needs D, i.e. RV32F/RV32D). Supported f64 values \
                 use a simulator soft-float integer-pair ABI; add the missing lowering or \
                 retarget this module to a float-capable backend (LLVM, JVM, CLR, wasm)."
            ),
            Self::InvalidOperand(detail) => write!(f, "riscv-backend: invalid operand: {detail}"),
            Self::UndefinedVariable(name) => {
                write!(f, "riscv-backend: undefined variable {name:?}")
            }
            Self::UndefinedLabel(name) => write!(f, "riscv-backend: undefined label {name:?}"),
            Self::ImmediateOutOfRange(value) => {
                write!(f, "riscv-backend: {value} does not fit in an RV32I integer")
            }
            Self::OutOfRegisters => write!(
                f,
                "riscv-backend: scalar temporary-register pool exhausted (max {})",
                VALUE_REGISTER_PAIRS.len()
            ),
            Self::TooManyArguments(count) => write!(
                f,
                "riscv-backend: {count} arguments exceed the RV32I starter ABI limit of {}",
                ARG_REGISTERS.len()
            ),
            Self::FrameTooLarge(bytes) => write!(
                f,
                "riscv-backend: a frame of {bytes} bytes exceeds the limit of {MAX_FRAME_BYTES}"
            ),
            Self::BranchOutOfRange { label, offset } => write!(
                f,
                "riscv-backend: branch to label {label:?} has out-of-range offset {offset}"
            ),
            Self::CallOutOfRange { function, offset } => write!(
                f,
                "riscv-backend: call to function {function:?} has out-of-range offset {offset}"
            ),
            Self::ExecutionDidNotHalt { steps } => write!(
                f,
                "riscv-backend: simulator did not halt within {steps} steps"
            ),
        }
    }
}

impl std::error::Error for BackendError {}

/// Lower a single typed CIR function to a flat little-endian RV32I binary.
pub fn compile(ctx: &FunctionContext<'_>, cir: &[CIRInstr]) -> Result<Vec<u8>, BackendError> {
    let mut lowerer = Lowerer::new(ctx, cir, false, None, None, None)?;
    for instr in cir {
        lowerer.lower_instruction(instr)?;
    }
    lowerer.resolve_branches()?;
    if lowerer.words.is_empty() {
        lowerer.words.push(RET_WORD);
    }
    Ok(assemble(&lowerer.words))
}

/// The three words that stop a program: clear `a7`, `ecall`, spin.
///
/// `riscv-simulator` defines halt as `ecall` while `mtvec` is zero.  `a7`
/// selects a host service there, and `0` is not a service, so clearing it
/// makes the `ecall` a plain halt that leaves `a0`/`a1` (the result) alone.
/// Without the clear, a `main` whose last service was, say, "write byte"
/// would perform it again instead of stopping.
///
/// The simulator never runs the third word, `jal x0, 0` (jump to itself).  It
/// is for an environment where the `ecall` RETURNS, as under Linux user-mode
/// syscall rules: without it execution would fall into whatever follows,
/// `main`, with `ra` still pointing back here, and loop through it.
///
/// Only `riscv-simulator` really halts.  On bare metal with `mtvec = 0` the
/// `ecall` traps to address 0, which is [`entry_stub`]; `sp` is non-zero by
/// then, so the stub calls `main` AGAIN.  The self-loop cannot prevent that.
fn halt_words() -> [u32; 3] {
    [
        encode_addi(HOST_ECALL_SERVICE_REGISTER as u32, X0_ZERO, 0),
        encode_ecall(),
        encode_jal(X0_ZERO, 0),
    ]
}

/// The code at byte 0 of every module image (#23054).
///
/// A flat image has no loader: the CPU starts at byte 0 with every register
/// zero.  `main` ends in `ret` (`jalr x0, ra, 0`) like any other function, so
/// if `main` sat at byte 0 it would "return" to `ra = 0`, itself, and run for
/// ever, repeating its side effects.  So byte 0 *calls* `main` and halts when
/// it comes back:
///
/// ```text
///   0x00  bne  sp, x0, +8     keep a stack the loader already set up
///   0x04  lui  sp, 0x10       otherwise sp = 64 KiB (reset leaves it 0)
///   0x08  jal  ra, main       ra = 0x0C, main is at 0x18
///   0x0c  addi a7, x0, 0  ┐   main returns here
///   0x10  ecall           │   halt
///   0x14  jal  x0, 0      ┘   spin if the ecall ever returns
///   0x18  main: ...           entry function, then every other function
/// ```
///
/// Why a stub rather than lowering the entry's `ret` as a halt: the entry may
/// also be called (recursion), and then its `ret` must really return.  With
/// the stub no function body changes.
///
/// Why `sp` is set: a function that calls another saves `ra` at `sp - N`.
/// From the reset value 0 that address wraps below zero, outside memory, and
/// the function cannot get back to its caller.  The stub assumes
/// RAM reaches 64 KiB, the size [`run_binary`] already uses; a loader with a
/// different map sets `sp` first and the stub leaves it alone.
fn entry_stub() -> [u32; ENTRY_STUB_BYTES / 4] {
    let [clear_service, ecall, spin] = halt_words();
    // `jal` is PC-relative: from 0x08 to the first byte after the stub.
    let to_entry = (ENTRY_STUB_BYTES - 8) as i32;
    [
        encode_bne(STACK_POINTER, X0_ZERO, 8),
        encode_lui(STACK_POINTER, RESET_STACK_TOP_UPPER),
        encode_jal(X1_RA, to_entry),
        clear_service,
        ecall,
        spin,
    ]
}

/// Lower and link a module of CIR functions into one executable RV32I image.
///
/// The image begins with [`entry_stub`], which calls the entry function and
/// halts when it returns, so a plain load-and-run at address zero runs the
/// program once.  The entry function follows at [`ENTRY_STUB_BYTES`], then the
/// other functions, then module data.  Every function, the entry included,
/// ends in a real `ret`.  Direct calls marshal scalar and 64-bit pair values
/// through the starter RV32 ABI. Values that remain live in the caller are
/// deliberately refused until caller-save spilling lands.
///
/// A module with no functions is a bare halt.
pub fn compile_module(
    functions: &[ModuleFunction<'_>],
    entry_point: Option<&str>,
) -> Result<Vec<u8>, BackendError> {
    if functions.is_empty() {
        return Ok(assemble(&halt_words()));
    }
    let mut ordered: Vec<&ModuleFunction<'_>> = functions.iter().collect();
    if let Some(entry_point) = entry_point {
        let entry_index = ordered
            .iter()
            .position(|function| function.context.name == entry_point)
            .ok_or_else(|| BackendError::UndefinedLabel(entry_point.to_owned()))?;
        ordered.swap(0, entry_index);
    }

    let mut function_signatures = HashMap::with_capacity(ordered.len());
    for function in &ordered {
        if function_signatures
            .insert(
                function.context.name.to_owned(),
                FunctionSignature {
                    params: function
                        .context
                        .params
                        .iter()
                        .map(|(_, ty)| ty.clone())
                        .collect(),
                    return_type: function.context.return_type.to_owned(),
                },
            )
            .is_some()
        {
            return Err(BackendError::InvalidOperand(format!(
                "duplicate module function {:?}",
                function.context.name
            )));
        }
    }

    let global_layout = GlobalLayout::collect(&ordered)?;
    let allocation_layout = ByteAllocationLayout::collect(&ordered, global_layout.byte_len)?;

    let mut lowerers = Vec::with_capacity(ordered.len());
    for function in &ordered {
        let mut lowerer = Lowerer::new(
            &function.context,
            function.cir,
            true,
            Some(&function_signatures),
            Some(&global_layout),
            Some(&allocation_layout),
        )?;
        for instr in function.cir {
            lowerer
                .lower_instruction(instr)
                .map_err(|error| BackendError::InFunction {
                    function: function.context.name.to_owned(),
                    error: Box::new(error),
                })?;
        }
        lowerer
            .resolve_branches()
            .map_err(|error| BackendError::InFunction {
                function: function.context.name.to_owned(),
                error: Box::new(error),
            })?;
        if lowerer.words.is_empty() {
            lowerer.words.push(RET_WORD);
        }
        lowerers.push(lowerer);
    }

    let mut function_offsets = HashMap::with_capacity(ordered.len());
    // Every address is relative to byte 0 of the image, so the stub's size is
    // part of each function's offset and of the data section's.
    let mut offset = ENTRY_STUB_BYTES;
    for (function, lowerer) in ordered.iter().zip(&lowerers) {
        function_offsets.insert(function.context.name.to_owned(), offset);
        offset += lowerer.words.len() * 4;
    }

    // The first byte after the code and the module's data: the lowest address
    // a stack frame may reach (see `Lowerer::guard_stack`).
    let image_end = offset
        .checked_add(allocation_layout.byte_len)
        .ok_or(BackendError::ImmediateOutOfRange(i64::MAX))?;
    let image_end = i32::try_from(image_end)
        .map_err(|_| BackendError::ImmediateOutOfRange(image_end as i64))?;

    let mut bytes = Vec::with_capacity(offset);
    bytes.extend_from_slice(&assemble(&entry_stub()));
    let mut function_offset = ENTRY_STUB_BYTES;
    for (function, lowerer) in ordered.iter().zip(&mut lowerers) {
        lowerer
            .resolve_calls(function_offset, &function_offsets)
            .map_err(|error| BackendError::InFunction {
                function: function.context.name.to_owned(),
                error: Box::new(error),
            })?;
        lowerer.resolve_stack_guard(image_end);
        lowerer
            .resolve_data_addresses(offset)
            .map_err(|error| BackendError::InFunction {
                function: function.context.name.to_owned(),
                error: Box::new(error),
            })?;
        bytes.extend_from_slice(&assemble(&lowerer.words));
        function_offset += lowerer.words.len() * 4;
    }
    bytes.resize(bytes.len() + allocation_layout.byte_len, 0);
    for image in allocation_layout.images.values() {
        let start = offset + image.offset;
        bytes[start..start + image.bytes.len()].copy_from_slice(&image.bytes);
    }
    if let Some(cursor_offset) = allocation_layout.heap_cursor_offset {
        let heap_start = offset
            .checked_add(allocation_layout.byte_len)
            .ok_or(BackendError::ImmediateOutOfRange(i64::MAX))?;
        let heap_start = u32::try_from(heap_start)
            .map_err(|_| BackendError::ImmediateOutOfRange(heap_start as i64))?;
        bytes[offset + cursor_offset..offset + cursor_offset + 4]
            .copy_from_slice(&heap_start.to_le_bytes());
    }
    Ok(bytes)
}

/// Run a function binary under the starter RV32I ABI.
///
/// A single-function binary from [`compile`] ends in a normal `ret`.  The
/// runner appends an `ecall` trampoline, initializes `ra` to it, and starts
/// the function at address zero.  A [`compile_module`] image halts by itself
/// (see [`entry_stub`]) and never reaches the trampoline; the runner still
/// supplies its arguments and collects its result and host events.
pub fn run_binary(binary: &[u8], args: &[Value]) -> Result<RunResult, BackendError> {
    run_binary_with_input(binary, args, &[])
}

/// Run a function binary with bytes supplied to the simulator character-input service.
pub fn run_binary_with_input(
    binary: &[u8],
    args: &[Value],
    input: &[u8],
) -> Result<RunResult, BackendError> {
    run_binary_with_budget(binary, args, input, DEFAULT_STEP_LIMIT)
}

/// Run a function binary with an explicit simulator step budget.
///
/// The budget is the caller's execution fuel (the oracle's `DEFAULT_FUEL`
/// plays the same role): a program that needs more steps than the default
/// [`DEFAULT_STEP_LIMIT`] — the corpus's 255×255 `u8` loop needs 3,659,050 —
/// runs here instead of failing closed as [`BackendError::ExecutionDidNotHalt`].
/// Genuinely non-halting programs still fail closed once the budget is spent.
pub fn run_binary_with_budget(
    binary: &[u8],
    args: &[Value],
    input: &[u8],
    max_steps: usize,
) -> Result<RunResult, BackendError> {
    if args.len() > ARG_REGISTERS.len() {
        return Err(BackendError::TooManyArguments(args.len()));
    }

    let mut program = binary.to_vec();
    program.resize((program.len() + 3) & !3, 0);
    let return_trampoline = program.len();
    // A program may have used a host service immediately before returning.
    // Clear a7 so the runner's terminal ecall keeps its historical halt-only
    // meaning rather than replaying that last service.
    program.extend_from_slice(
        &encode_addi(HOST_ECALL_SERVICE_REGISTER as u32, X0_ZERO, 0).to_le_bytes(),
    );
    program.extend_from_slice(&encode_ecall().to_le_bytes());

    // Size the machine to the image: anything that fits in the historical
    // 64 KiB keeps its exact old map (the stack guard still adjudicates
    // frame-vs-image there), while an image bigger than memory gets its own
    // pages plus stack reserve instead of losing its tail to the simulator's
    // silent drop of out-of-range bytes.
    let memory_size = if program.len() > DEFAULT_MEMORY_SIZE {
        (program.len() + STACK_RESERVE).next_multiple_of(4096)
    } else {
        DEFAULT_MEMORY_SIZE
    };
    let mut simulator = RiscVSimulator::new(memory_size);
    simulator.set_host_input(input);
    simulator.load_program(&program);
    simulator
        .regs
        .write(X1_RA as usize, return_trampoline as u32);
    simulator.regs.write(2, (memory_size - 16) as u32);
    for (index, value) in args.iter().enumerate() {
        simulator
            .regs
            .write(ARG_REGISTERS[index] as usize, value_to_rv32(value)?);
    }

    let result = simulator.run_loaded_with_limit(max_steps);
    if !result.halted {
        return Err(BackendError::ExecutionDidNotHalt {
            steps: result.steps,
        });
    }
    Ok(RunResult {
        return_value: simulator.regs.read(A0 as usize) as i32,
        return_value_high: simulator.regs.read(A1 as usize),
        halted: result.halted,
        steps: result.steps,
        output: simulator
            .host_events
            .iter()
            .filter_map(|event| match event {
                HostEvent::WriteI64(value) => Some(*value),
                HostEvent::WriteByte(_) | HostEvent::ReadByte(_) | HostEvent::Exit(_) => None,
            })
            .collect(),
        byte_output: simulator
            .host_events
            .iter()
            .filter_map(|event| match event {
                HostEvent::WriteByte(value) => Some(*value),
                HostEvent::WriteI64(_) | HostEvent::ReadByte(_) | HostEvent::Exit(_) => None,
            })
            .collect(),
        exit_code: simulator.exit_code,
    })
}

struct Lowerer {
    words: Vec<u32>,
    /// Frame offset of every variable's slot.  See the crate docs.
    slots: HashMap<String, i32>,
    /// Variables defined by the parameters or an earlier instruction.  Reading
    /// any other one is an error rather than a read of stale stack bytes.
    defined: HashSet<String>,
    /// The registers holding the operands of the instruction being lowered.
    env: Vec<(String, ValueLocation)>,
    /// The registers holding the result of the instruction being lowered.
    result: Option<ValueLocation>,
    /// Variables some instruction reads.
    read: HashSet<String>,
    labels: HashMap<String, usize>,
    branches: Vec<PendingBranch>,
    calls: Vec<PendingCall>,
    global_layout: Option<GlobalLayout>,
    allocation_layout: Option<ByteAllocationLayout>,
    function_name: String,
    pending_globals: Vec<PendingGlobal>,
    allow_direct_calls: bool,
    call_signatures: HashMap<String, FunctionSignature>,
    next_internal_label: usize,
    frame_size: i32,
    return_address_offset: Option<i32>,
    /// The `lui`/`addi` pair of the prologue's stack guard, patched at link
    /// time.  Only a linked module knows where its image ends.
    stack_guard: Option<usize>,
}

#[derive(Debug, Clone)]
struct FunctionSignature {
    params: Vec<String>,
    return_type: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueLocation {
    Word(u32),
    Pair { lo: u32, hi: u32 },
}

impl ValueLocation {
    fn low(self) -> u32 {
        match self {
            Self::Word(register) | Self::Pair { lo: register, .. } => register,
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum BranchKind {
    EqZero { rs1: u32 },
    NeZero { rs1: u32 },
    Jump,
}

#[derive(Debug, Clone)]
struct PendingBranch {
    word_index: usize,
    label: String,
    kind: BranchKind,
}

#[derive(Debug, Clone)]
struct PendingCall {
    word_index: usize,
    function: String,
}

#[derive(Debug, Clone)]
struct PendingGlobal {
    word_index: usize,
    slot_offset: usize,
}

#[derive(Debug, Clone)]
struct GlobalSlot {
    offset: usize,
    ty: String,
}

#[derive(Debug, Clone, Default)]
struct GlobalLayout {
    slots: HashMap<String, GlobalSlot>,
    byte_len: usize,
}

#[derive(Debug, Clone)]
struct ByteAllocation {
    offset: usize,
    size: usize,
}

#[derive(Debug, Clone)]
struct DynamicByteAllocation {
    size_offset: usize,
}

#[derive(Debug, Clone)]
struct DataImage {
    offset: usize,
    bytes: Vec<u8>,
}

/// Zero-filled byte buffers appended after module globals.
///
/// A byte-buffer value is an `i64`/`u64` pair whose low word is its address and
/// whose high word is its allocation length. Keeping the length in the normal
/// wide-value representation lets checked buffers cross ordinary moves, calls,
/// returns, and global storage without a second ABI.
#[derive(Debug, Clone, Default)]
struct ByteAllocationLayout {
    slots: HashMap<(String, String), ByteAllocation>,
    dynamic_slots: HashMap<(String, String), DynamicByteAllocation>,
    images: HashMap<String, DataImage>,
    heap_cursor_offset: Option<usize>,
    byte_len: usize,
}

impl ByteAllocationLayout {
    fn collect(
        functions: &[&ModuleFunction<'_>],
        initial_offset: usize,
    ) -> Result<Self, BackendError> {
        let mut layout = Self {
            slots: HashMap::new(),
            dynamic_slots: HashMap::new(),
            images: HashMap::new(),
            heap_cursor_offset: None,
            byte_len: initial_offset,
        };
        for function in functions {
            let mut constants = HashMap::new();
            for instr in function.cir {
                if let (Some(destination), Some(CIROperand::Int(value))) =
                    (instr.dest.as_ref(), instr.srcs.first())
                {
                    if instr.op.starts_with("const_") {
                        constants.insert(destination.clone(), *value);
                    }
                }
                if instr.op == "str_const" {
                    let Some(CIROperand::Var(literal)) = instr.srcs.first() else {
                        return Err(BackendError::InFunction {
                            function: function.context.name.to_owned(),
                            error: Box::new(BackendError::InvalidOperand(
                                "str_const srcs[0] must be Var(literal)".to_owned(),
                            )),
                        });
                    };
                    if instr.dest.is_none() || instr.ty != "str" {
                        return Err(BackendError::InFunction {
                            function: function.context.name.to_owned(),
                            error: Box::new(BackendError::InvalidOperand(
                                "str_const requires a str destination".to_owned(),
                            )),
                        });
                    }
                    // LANG83 PR5b: CIR has no byte-string operand, so every raw-byte
                    // `Operand::Bytes` literal lifts to the one reserved name
                    // `RAW_BYTES_LITERAL_NAME`. Taking that name's text as the
                    // literal would emit "\0<raw-byte literal>" for every such
                    // literal (PR5b security re-review, L2-a), so it is refused.
                    if literal == RAW_BYTES_LITERAL_NAME {
                        return Err(BackendError::InFunction {
                            function: function.context.name.to_owned(),
                            error: Box::new(BackendError::InvalidOperand(
                                "str_const of a raw-byte (Operand::Bytes) literal is not supported \
                                 on this backend"
                                    .to_owned(),
                            )),
                        });
                    }
                    if !layout.images.contains_key(literal) {
                        let bytes = literal.as_bytes().to_vec();
                        let offset = layout.byte_len;
                        layout.byte_len = layout
                            .byte_len
                            .checked_add(bytes.len())
                            .ok_or(BackendError::ImmediateOutOfRange(i64::MAX))?;
                        layout
                            .images
                            .insert(literal.clone(), DataImage { offset, bytes });
                    }
                }
                if instr.op != "alloc_bytes" {
                    continue;
                }
                let destination = instr.dest.as_ref().ok_or_else(|| BackendError::InFunction {
                    function: function.context.name.to_owned(),
                    error: Box::new(BackendError::InvalidOperand(
                        "alloc_bytes requires a dest".to_owned(),
                    )),
                })?;
                if !matches!(instr.ty.as_str(), "i64" | "u64") {
                    return Err(BackendError::InFunction {
                        function: function.context.name.to_owned(),
                        error: Box::new(BackendError::UnsupportedType(instr.ty.clone())),
                    });
                }
                let Some(CIROperand::Var(size_name)) = instr.srcs.first() else {
                    return Err(BackendError::InFunction {
                        function: function.context.name.to_owned(),
                        error: Box::new(BackendError::InvalidOperand(
                            "alloc_bytes srcs[0] must be a prior integer const Var".to_owned(),
                        )),
                    });
                };
                let key = (function.context.name.to_owned(), destination.clone());
                if layout.slots.contains_key(&key) || layout.dynamic_slots.contains_key(&key) {
                    return Err(BackendError::InFunction {
                        function: function.context.name.to_owned(),
                        error: Box::new(BackendError::InvalidOperand(format!(
                            "alloc_bytes destination {destination:?} is declared more than once"
                        ))),
                    });
                }
                if let Some(size) = constants.get(size_name).copied() {
                    let size = usize::try_from(size).map_err(|_| BackendError::InFunction {
                        function: function.context.name.to_owned(),
                        error: Box::new(BackendError::InvalidOperand(
                            "alloc_bytes size must be non-negative".to_owned(),
                        )),
                    })?;
                    let offset = layout.byte_len;
                    layout.byte_len = layout
                        .byte_len
                        .checked_add(size)
                        .ok_or(BackendError::ImmediateOutOfRange(i64::MAX))?;
                    layout.slots.insert(key, ByteAllocation { offset, size });
                } else {
                    layout.byte_len = align_data_word(layout.byte_len)?;
                    let size_offset = layout.byte_len;
                    layout.byte_len = layout
                        .byte_len
                        .checked_add(4)
                        .ok_or(BackendError::ImmediateOutOfRange(i64::MAX))?;
                    layout
                        .dynamic_slots
                        .insert(key, DynamicByteAllocation { size_offset });
                }
            }
        }
        if !layout.dynamic_slots.is_empty() {
            layout.byte_len = align_data_word(layout.byte_len)?;
            layout.heap_cursor_offset = Some(layout.byte_len);
            layout.byte_len = layout
                .byte_len
                .checked_add(4)
                .ok_or(BackendError::ImmediateOutOfRange(i64::MAX))?;
        }
        Ok(layout)
    }
}

impl GlobalLayout {
    fn collect(functions: &[&ModuleFunction<'_>]) -> Result<Self, BackendError> {
        let mut layout = Self::default();
        for function in functions {
            for instr in function.cir {
                if !matches!(instr.op.as_str(), "global_load" | "global_store") {
                    continue;
                }
                let Some(CIROperand::Var(name)) = instr.srcs.first() else {
                    return Err(BackendError::InFunction {
                        function: function.context.name.to_owned(),
                        error: Box::new(BackendError::InvalidOperand(format!(
                            "{} srcs[0] must be Var(global_name)",
                            instr.op
                        ))),
                    });
                };
                if !is_rv32_value_type(&instr.ty) {
                    return Err(BackendError::InFunction {
                        function: function.context.name.to_owned(),
                        error: Box::new(unsupported_type_error(
                            &instr.ty,
                            &format!("{} global {name:?}", instr.op),
                        )),
                    });
                }
                if let Some(slot) = layout.slots.get(name) {
                    if slot.ty != instr.ty {
                        return Err(BackendError::InFunction {
                            function: function.context.name.to_owned(),
                            error: Box::new(BackendError::InvalidOperand(format!(
                                "global {name:?} has incompatible storage types {:?} and {:?}",
                                slot.ty, instr.ty
                            ))),
                        });
                    }
                    continue;
                }
                let offset = layout.byte_len;
                layout.byte_len = layout
                    .byte_len
                    .checked_add(8)
                    .ok_or(BackendError::ImmediateOutOfRange(i64::MAX))?;
                layout.slots.insert(
                    name.clone(),
                    GlobalSlot {
                        offset,
                        ty: instr.ty.clone(),
                    },
                );
            }
        }
        Ok(layout)
    }
}

impl Lowerer {
    /// Lay out the frame and emit the prologue.
    ///
    /// ```text
    ///   sp + 0 ..          host-service argument words (f64 services)
    ///   then               saved `ra` (only in a function that calls)
    ///   then, 8 bytes each one slot per parameter and per destination
    /// ```
    fn new(
        ctx: &FunctionContext<'_>,
        cir: &[CIRInstr],
        allow_direct_calls: bool,
        call_signatures: Option<&HashMap<String, FunctionSignature>>,
        global_layout: Option<&GlobalLayout>,
        allocation_layout: Option<&ByteAllocationLayout>,
    ) -> Result<Self, BackendError> {
        let needs_return_address_slot =
            allow_direct_calls && cir.iter().any(|instr| instr.op == "call");
        let host_words = max_host_argument_words(cir);
        let return_address_offset =
            needs_return_address_slot.then_some((host_words * 4) as i32);
        let slots_start = ((host_words + usize::from(needs_return_address_slot)) * 4) as i32;

        let mut slots = HashMap::new();
        for name in ctx
            .params
            .iter()
            .map(|(name, _)| name)
            .chain(cir.iter().filter_map(|instr| instr.dest.as_ref()))
        {
            let next = slots_start + slots.len() as i32 * SLOT_BYTES;
            slots.entry(name.clone()).or_insert(next);
        }
        let frame_bytes = slots_start as usize + slots.len() * SLOT_BYTES as usize;
        if frame_bytes > MAX_FRAME_BYTES {
            return Err(BackendError::FrameTooLarge(frame_bytes));
        }

        let mut lowerer = Self {
            words: Vec::new(),
            slots,
            defined: HashSet::new(),
            env: Vec::new(),
            result: None,
            read: read_variables(cir),
            labels: HashMap::new(),
            branches: Vec::new(),
            calls: Vec::new(),
            global_layout: global_layout.cloned(),
            allocation_layout: allocation_layout.cloned(),
            function_name: ctx.name.to_owned(),
            pending_globals: Vec::new(),
            allow_direct_calls,
            call_signatures: call_signatures.cloned().unwrap_or_default(),
            next_internal_label: 0,
            frame_size: ((frame_bytes + 15) & !15) as i32,
            return_address_offset,
            stack_guard: None,
        };
        lowerer.adjust_stack_pointer(-lowerer.frame_size);
        if global_layout.is_some() && lowerer.frame_size != 0 {
            lowerer.guard_stack();
        }
        if let Some(offset) = return_address_offset {
            lowerer.words.push(encode_sw(X1_RA, STACK_POINTER, offset));
        }

        // Move the parameters from the ABI registers into their slots.
        let mut next_argument = 0;
        for (name, ty) in ctx.params {
            if !is_rv32_value_type(ty) {
                return Err(unsupported_type_error(ty, &format!("parameter {name:?}")));
            }
            let words = abi_word_count(ty);
            if next_argument + words > ARG_REGISTERS.len() {
                return Err(BackendError::TooManyArguments(next_argument + words));
            }
            let value = if words == 2 {
                ValueLocation::Pair {
                    lo: ARG_REGISTERS[next_argument],
                    hi: ARG_REGISTERS[next_argument + 1],
                }
            } else {
                ValueLocation::Word(ARG_REGISTERS[next_argument])
            };
            next_argument += words;
            lowerer.store_slot(name, value, ty);
        }
        Ok(lowerer)
    }

    /// Stop the program if this frame reaches into the image or the heap.
    ///
    /// ```text
    ///   0 [ stub | code | data ] image_end [ heap -> ... free ... <- frames ]
    /// ```
    ///
    /// A flat image starts at address 0 and the stack grows down towards it.
    /// Without a check, a large image or a deep recursion lets a store to a
    /// slot overwrite code, and the program goes on to compute something else.
    /// The comparison is signed so that an `sp` that went below zero also
    /// fails it.  The failure is the memory-bounds exit, status 2.
    fn guard_stack(&mut self) {
        self.stack_guard = Some(self.words.len());
        self.words.extend([0, 0]);
        // With a heap, the floor is the heap cursor, read at run time: it
        // starts at the image's end and only moves up.
        if let Some(offset) = self
            .allocation_layout
            .as_ref()
            .and_then(|layout| layout.heap_cursor_offset)
        {
            self.reserve_data_address(offset);
            self.words
                .push(encode_lw(SCRATCH_REGISTER, SCRATCH_REGISTER, 0));
        }
        // Skip the failure path: `bge` over itself and the exit's four words.
        self.words
            .push(encode_bge(STACK_POINTER, SCRATCH_REGISTER, 20));
        self.emit_memory_exit();
        // An `ecall` that returns (no exit service) must not run on.
        self.words.push(encode_jal(X0_ZERO, 0));
    }

    fn resolve_stack_guard(&mut self, image_end: i32) {
        if let Some(word_index) = self.stack_guard {
            self.load_constant_fixed_at(word_index, SCRATCH_REGISTER, image_end);
        }
    }

    /// Lower one instruction: load its operands, emit the operation, store its
    /// result.
    fn lower_instruction(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        self.env.clear();
        self.result = None;
        // A call reads its arguments from their slots straight into the ABI
        // registers, so it may take more of them than there are value registers.
        if instr.op != "call" {
            for (index, operand) in instr.srcs.iter().enumerate() {
                let CIROperand::Var(name) = operand else {
                    continue;
                };
                if !is_value_source(instr, index)
                    || self.env.iter().any(|(loaded, _)| loaded == name)
                {
                    continue;
                }
                // An undefined operand is reported by the lowering that asks for
                // it, after it has judged the op and its types.
                let Ok(slot) = self.defined_slot(name) else {
                    continue;
                };
                let &(lo, hi) = VALUE_REGISTER_PAIRS
                    .get(self.env.len())
                    .ok_or(BackendError::OutOfRegisters)?;
                self.load_frame_word(lo, slot);
                self.load_frame_word(hi, slot + 4);
                self.env.push((name.clone(), ValueLocation::Pair { lo, hi }));
            }
        }
        self.lower(instr)?;
        if let (Some(name), Some(result)) = (instr.dest.as_deref(), self.result.take()) {
            // `any` says nothing about signedness, so use the op's own suffix.
            let ty = match instr.ty.as_str() {
                "any" | "void" => instr.op.rsplit('_').next().unwrap_or_default(),
                ty => ty,
            };
            self.store_slot(name, result, ty);
        }
        Ok(())
    }

    fn defined_slot(&self, name: &str) -> Result<i32, BackendError> {
        self.defined
            .contains(name)
            .then(|| self.slots[name])
            .ok_or_else(|| BackendError::UndefinedVariable(name.to_owned()))
    }

    /// Write `value` to `name`'s slot.  A one-word value is extended to 64 bits
    /// by its type's signedness, so every later reader sees the same number.
    fn store_slot(&mut self, name: &str, value: ValueLocation, ty: &str) {
        let slot = self.slots[name];
        self.store_frame_word(value.low(), slot);
        let high = match value {
            ValueLocation::Pair { hi, .. } => hi,
            ValueLocation::Word(lo) if is_signed(ty) => {
                self.words.push(encode_srai(SECOND_SCRATCH_REGISTER, lo, 31));
                SECOND_SCRATCH_REGISTER
            }
            ValueLocation::Word(_) => X0_ZERO,
        };
        self.store_frame_word(high, slot + 4);
        self.defined.insert(name.to_owned());
    }

    /// `lw rd, offset(sp)`, for any offset.  Offsets past the 12-bit immediate
    /// form the address in the scratch register first.
    fn load_frame_word(&mut self, rd: u32, offset: i32) {
        if offset <= 2047 {
            self.words.push(encode_lw(rd, STACK_POINTER, offset));
        } else {
            self.frame_address(offset);
            self.words.push(encode_lw(rd, SCRATCH_REGISTER, 0));
        }
    }

    /// `sw rs, offset(sp)`, for any offset.
    fn store_frame_word(&mut self, rs: u32, offset: i32) {
        if offset <= 2047 {
            self.words.push(encode_sw(rs, STACK_POINTER, offset));
        } else {
            self.frame_address(offset);
            self.words.push(encode_sw(rs, SCRATCH_REGISTER, 0));
        }
    }

    fn frame_address(&mut self, offset: i32) {
        self.load_constant(SCRATCH_REGISTER, offset as u32);
        self.words
            .push(encode_add(SCRATCH_REGISTER, SCRATCH_REGISTER, STACK_POINTER));
    }

    fn adjust_stack_pointer(&mut self, delta: i32) {
        if delta == 0 {
            return;
        }
        if (-2048..=2047).contains(&delta) {
            self.words
                .push(encode_addi(STACK_POINTER, STACK_POINTER, delta));
        } else {
            self.load_constant(SCRATCH_REGISTER, delta as u32);
            self.words
                .push(encode_add(STACK_POINTER, STACK_POINTER, SCRATCH_REGISTER));
        }
    }

    fn lower(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        let op = instr.op.as_str();
        if op == "ret_void" {
            // A void function has no result, but `a0` is what a runner reads
            // when a void `main` halts, and NIB00 N11 says it reads as 0.
            self.words.push(encode_addi(A0, X0_ZERO, 0));
            self.restore_stack_frame();
            self.words.push(RET_WORD);
            return Ok(());
        }
        if let Some(ty) = op.strip_prefix("ret_") {
            self.require_scalar_type(ty, op)?;
            match self.var_location(instr, 0, op)? {
                ValueLocation::Word(src) => self.words.push(encode_addi(A0, src, 0)),
                ValueLocation::Pair { lo, hi } => {
                    self.words.push(encode_addi(A0, lo, 0));
                    self.words.push(encode_addi(A1, hi, 0));
                }
            }
            self.restore_stack_frame();
            self.words.push(RET_WORD);
            return Ok(());
        }
        if let Some(ty) = op.strip_prefix("const_") {
            self.require_scalar_type(ty, op)?;
            if ty == "f64" {
                let Some(CIROperand::Float(value)) = instr.srcs.first() else {
                    return Err(BackendError::InvalidOperand(
                        "const_f64 srcs[0] must be Float".to_owned(),
                    ));
                };
                let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
                    unreachable!("dest_pair always returns a pair")
                };
                let bits = value.to_bits();
                self.load_constant(lo, bits as u32);
                self.load_constant(hi, (bits >> 32) as u32);
            } else if matches!(ty, "i64" | "u64")
                && !wide_literal_fits_word(instr.srcs.first(), ty)?
            {
                let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
                    unreachable!("dest_pair always returns a pair")
                };
                let (low, high) = wide_literal_words(instr.srcs.first())?;
                self.load_constant(lo, low);
                self.load_constant(hi, high);
            } else {
                let rd = self.dest(instr, op)?;
                self.load_constant(rd, literal_word(instr.srcs.first(), ty)?);
                self.mask_unsigned(rd, ty);
            }
            return Ok(());
        }

        if op == "str_const" {
            return self.lower_str_const(instr);
        }

        if op == "label" {
            let label = self.label_src(instr, 0, op)?;
            self.labels.insert(label, self.words.len() * 4);
            return Ok(());
        }

        if op == "jmp" {
            self.record_branch(instr, 0, BranchKind::Jump, op)?;
            return Ok(());
        }

        // A conditional branch reaches only 4 KiB, so branch around a `jal`:
        // the inverted test skips it, and the `jal` reaches 1 MiB.
        if matches!(op, "jmp_if_false" | "br_false_bool") {
            let condition = self.var_src(instr, 0, op)?;
            self.words.push(encode_bne(condition, X0_ZERO, 8));
            self.record_branch(instr, 1, BranchKind::Jump, op)?;
            return Ok(());
        }

        if matches!(op, "jmp_if_true" | "br_true_bool") {
            let condition = self.var_src(instr, 0, op)?;
            self.words.push(encode_beq(condition, X0_ZERO, 8));
            self.record_branch(instr, 1, BranchKind::Jump, op)?;
            return Ok(());
        }

        if op == "call" {
            return self.lower_direct_call(instr);
        }

        if op == "call_builtin" {
            return self.lower_host_builtin(instr);
        }

        if op == "global_load" {
            return self.lower_global_load(instr);
        }

        if op == "global_store" {
            return self.lower_global_store(instr);
        }

        if op == "alloc_bytes" {
            return self.lower_alloc_bytes(instr);
        }

        if op == "load_byte" {
            return self.lower_load_byte(instr);
        }

        if op == "store_byte" {
            return self.lower_store_byte(instr);
        }

        if let Some(ty) = op.strip_prefix("mov_") {
            self.require_scalar_type(ty, op)?;
            return self.lower_move(instr, ty, op);
        }

        for family in ["add", "sub", "mul", "div", "mod", "and", "or", "xor", "shl", "shr"] {
            if let Some(ty) = op.strip_prefix(&format!("{family}_")) {
                if ty == "f64" {
                    let service = match family {
                        "add" => HOST_ECALL_F64_ADD,
                        "sub" => HOST_ECALL_F64_SUB,
                        "mul" => HOST_ECALL_F64_MUL,
                        "div" => HOST_ECALL_F64_DIV,
                        _ => return Err(BackendError::UnsupportedOp(op.to_owned())),
                    };
                    return self.lower_f64_binary(instr, op, service);
                }
                if matches!(ty, "i64" | "u64") {
                    return match family {
                        "add" => self.lower_wide_add(instr, op, is_signed(ty)),
                        "sub" => self.lower_wide_sub(instr, op, is_signed(ty)),
                        "mul" => self.lower_wide_mul(instr, op, is_signed(ty)),
                        "div" | "mod" if !is_signed(ty) => {
                            self.lower_wide_unsigned_divmod(instr, op, family)
                        }
                        "div" | "mod" => self.lower_wide_signed_divmod(instr, op, family),
                        "and" | "or" | "xor" => {
                            self.lower_wide_bitwise(instr, op, family, is_signed(ty))
                        }
                        "shl" => self.lower_wide_shift(instr, op, true, false),
                        "shr" => self.lower_wide_shift(instr, op, false, is_signed(ty)),
                        _ => Err(BackendError::UnsupportedType(ty.to_owned())),
                    };
                }
                self.require_operation_type(ty, op)?;
                let rd = self.dest(instr, op)?;
                let lhs = self.var_src(instr, 0, op)?;
                let rhs = self.var_src(instr, 1, op)?;
                let word = match family {
                    "add" => encode_add(rd, lhs, rhs),
                    "sub" => encode_sub(rd, lhs, rhs),
                    "mul" => encode_mul(rd, lhs, rhs),
                    "div" if is_signed(ty) => encode_div(rd, lhs, rhs),
                    "div" => encode_divu(rd, lhs, rhs),
                    "mod" if is_signed(ty) => encode_rem(rd, lhs, rhs),
                    "mod" => encode_remu(rd, lhs, rhs),
                    "and" => encode_and(rd, lhs, rhs),
                    "or" => encode_or(rd, lhs, rhs),
                    "xor" => encode_xor(rd, lhs, rhs),
                    "shl" => encode_sll(rd, lhs, rhs),
                    "shr" if is_signed(ty) => encode_sra(rd, lhs, rhs),
                    "shr" => encode_srl(rd, lhs, rhs),
                    _ => unreachable!(),
                };
                self.words.push(word);
                // RV32 shifts by the count modulo 32.  A narrow unsigned value
                // shifted by its width or more is 0 (NIB00 N4): counts 8..31
                // already give that after the mask, counts from 32 need this.
                if matches!(family, "shl" | "shr") && matches!(ty, "u4" | "u8" | "u16") {
                    self.words
                        .push(riscv_encoder::encode_sltiu(SCRATCH_REGISTER, rhs, 32));
                    self.words
                        .push(encode_sub(SCRATCH_REGISTER, X0_ZERO, SCRATCH_REGISTER));
                    self.words.push(encode_and(rd, rd, SCRATCH_REGISTER));
                }
                self.mask_unsigned(rd, ty);
                return Ok(());
            }
        }

        for family in ["neg", "not"] {
            if let Some(ty) = op.strip_prefix(&format!("{family}_")) {
                if matches!(ty, "i64" | "u64") {
                    return match family {
                        "not" => self.lower_wide_not(instr, op, is_signed(ty)),
                        _ => Err(BackendError::UnsupportedType(ty.to_owned())),
                    };
                }
                self.require_operation_type(ty, op)?;
                let rd = self.dest(instr, op)?;
                let src = self.var_src(instr, 0, op)?;
                self.words.push(match family {
                    "neg" => encode_sub(rd, X0_ZERO, src),
                    "not" => encode_xori(rd, src, -1),
                    _ => unreachable!(),
                });
                self.mask_unsigned(rd, ty);
                return Ok(());
            }
        }

        if let Some((relation, ty)) = comparison_parts(op) {
            if ty == "f64" {
                return self.lower_f64_comparison(instr, op, relation);
            }
            if matches!(ty, "i64" | "u64") {
                return self.lower_wide_comparison(instr, op, relation, is_signed(ty));
            }
            // A `bool` suffix names the comparison's RESULT, not its operands
            // (`aot-core`'s `spec_type` prefers the type hint, and Twig hints
            // every `(< a b)` `bool`).  The operands may be 64-bit values, so
            // reading only their low words would give `3e9 < 1` (#18453
            // review, #18463).  A `bool` comparison compares all 64 bits.
            // Narrow suffixes (`cmp_lt_u8`, …) keep reading the low word: that
            // is the documented contract for frontends such as Nib that widen
            // signatures to `i64` but keep narrow body operations.
            if ty == "bool" {
                return self.lower_wide_comparison(instr, op, relation, is_signed(ty));
            }
            self.require_operation_type(ty, op)?;
            let rd = self.dest(instr, op)?;
            let lhs = self.var_src(instr, 0, op)?;
            let rhs = self.var_src(instr, 1, op)?;
            let signed = is_signed(ty);
            match relation {
                "eq" => {
                    self.words.push(encode_xor(SCRATCH_REGISTER, lhs, rhs));
                    self.words
                        .push(riscv_encoder::encode_sltiu(rd, SCRATCH_REGISTER, 1));
                }
                "ne" => {
                    self.words.push(encode_xor(SCRATCH_REGISTER, lhs, rhs));
                    self.words.push(encode_sltu(rd, X0_ZERO, SCRATCH_REGISTER));
                }
                "lt" => self.words.push(if signed {
                    encode_slt(rd, lhs, rhs)
                } else {
                    encode_sltu(rd, lhs, rhs)
                }),
                "gt" => self.words.push(if signed {
                    encode_slt(rd, rhs, lhs)
                } else {
                    encode_sltu(rd, rhs, lhs)
                }),
                "le" => {
                    self.words.push(if signed {
                        encode_slt(SCRATCH_REGISTER, rhs, lhs)
                    } else {
                        encode_sltu(SCRATCH_REGISTER, rhs, lhs)
                    });
                    self.words.push(encode_xori(rd, SCRATCH_REGISTER, 1));
                }
                "ge" => {
                    self.words.push(if signed {
                        encode_slt(SCRATCH_REGISTER, lhs, rhs)
                    } else {
                        encode_sltu(SCRATCH_REGISTER, lhs, rhs)
                    });
                    self.words.push(encode_xori(rd, SCRATCH_REGISTER, 1));
                }
                _ => return Err(BackendError::UnsupportedOp(op.to_string())),
            }
            return Ok(());
        }

        if op == "int_to_real" {
            return self.lower_i64_to_f64(instr);
        }

        if op == "real_to_int_trunc" {
            return self.lower_f64_to_i64_trunc(instr);
        }

        if op == "real_to_int_floor" {
            return self.lower_f64_to_i64_floor(instr);
        }

        Err(BackendError::UnsupportedOp(op.to_string()))
    }

    fn resolve_branches(&mut self) -> Result<(), BackendError> {
        for branch in &self.branches {
            let target = self
                .labels
                .get(&branch.label)
                .copied()
                .ok_or_else(|| BackendError::UndefinedLabel(branch.label.clone()))?;
            let offset = target as i64 - (branch.word_index * 4) as i64;
            let word = match branch.kind {
                BranchKind::EqZero { rs1 } => {
                    Self::check_branch_offset(&branch.label, offset, 4096)?;
                    encode_beq(rs1, X0_ZERO, offset as i32)
                }
                BranchKind::NeZero { rs1 } => {
                    Self::check_branch_offset(&branch.label, offset, 4096)?;
                    encode_bne(rs1, X0_ZERO, offset as i32)
                }
                BranchKind::Jump => {
                    Self::check_branch_offset(&branch.label, offset, 1 << 20)?;
                    encode_jal(X0_ZERO, offset as i32)
                }
            };
            self.words[branch.word_index] = word;
        }
        Ok(())
    }

    fn resolve_calls(
        &mut self,
        function_offset: usize,
        function_offsets: &HashMap<String, usize>,
    ) -> Result<(), BackendError> {
        for call in &self.calls {
            let target = function_offsets
                .get(&call.function)
                .copied()
                .ok_or_else(|| BackendError::UndefinedLabel(call.function.clone()))?;
            let call_site = function_offset + call.word_index * 4;
            let offset = target as i64 - call_site as i64;
            if !(-(1 << 20)..(1 << 20)).contains(&offset) {
                return Err(BackendError::CallOutOfRange {
                    function: call.function.clone(),
                    offset,
                });
            }
            self.words[call.word_index] = encode_jal(X1_RA, offset as i32);
        }
        Ok(())
    }

    fn resolve_data_addresses(&mut self, data_offset: usize) -> Result<(), BackendError> {
        for global in self.pending_globals.clone() {
            let address = data_offset
                .checked_add(global.slot_offset)
                .ok_or(BackendError::ImmediateOutOfRange(i64::MAX))?;
            let address = i32::try_from(address)
                .map_err(|_| BackendError::ImmediateOutOfRange(address as i64))?;
            self.load_constant_fixed_at(global.word_index, SCRATCH_REGISTER, address);
        }
        Ok(())
    }

    fn lower_direct_call(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if !self.allow_direct_calls {
            return Err(BackendError::UnsupportedOp(
                "call (module linking required)".to_owned(),
            ));
        }
        let Some(CIROperand::Var(function)) = instr.srcs.first() else {
            return Err(BackendError::InvalidOperand(
                "call srcs[0] must be Var(function_name)".to_owned(),
            ));
        };
        let signature = self
            .call_signatures
            .get(function)
            .cloned()
            .ok_or_else(|| BackendError::UndefinedLabel(function.clone()))?;
        let arguments = &instr.srcs[1..];
        if arguments.len() != signature.params.len() {
            return Err(BackendError::InvalidOperand(format!(
                "call to {function:?} supplies {} arguments, but its signature requires {}",
                arguments.len(),
                signature.params.len()
            )));
        }
        let argument_words: usize = signature.params.iter().map(|ty| abi_word_count(ty)).sum();
        if argument_words > ARG_REGISTERS.len() {
            return Err(BackendError::TooManyArguments(argument_words));
        }
        // Every caller value is safe in its frame slot, so the arguments are
        // loaded straight into the ABI registers and nothing is saved around
        // the call.
        let mut argument_word = 0;
        for (operand, ty) in arguments.iter().zip(&signature.params) {
            self.require_scalar_type(ty, "call argument")?;
            let CIROperand::Var(name) = operand else {
                return Err(BackendError::InvalidOperand(
                    "call arguments must be Var".to_owned(),
                ));
            };
            let slot = self.defined_slot(name)?;
            for word in 0..abi_word_count(ty) {
                self.load_frame_word(ARG_REGISTERS[argument_word], slot + 4 * word as i32);
                argument_word += 1;
            }
        }
        self.calls.push(PendingCall {
            word_index: self.words.len(),
            function: function.clone(),
        });
        self.words.push(0);
        let return_type = if instr.ty == "any" {
            signature.return_type
        } else {
            instr.ty.clone()
        };
        match (instr.dest.as_deref(), return_type.as_str()) {
            (None, "void") => Ok(()),
            // Nib emits `_n = call f` for a statement call of a void function.
            // Nothing may read `_n`, because there is no value to read.
            (Some(name), "void") if !self.read.contains(name) => Ok(()),
            (Some(_), "void") => Err(BackendError::InvalidOperand(
                "the result of a void call is read".to_owned(),
            )),
            (Some(_), ty) if is_pair_type(ty) => {
                let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, "call")? else {
                    unreachable!("dest_pair always returns a pair")
                };
                self.words.push(encode_addi(lo, A0, 0));
                self.words.push(encode_addi(hi, A1, 0));
                Ok(())
            }
            (Some(_), ty) => {
                self.require_operation_type(ty, "call")?;
                let destination = self.dest(instr, "call")?;
                self.words.push(encode_addi(destination, A0, 0));
                Ok(())
            }
            (None, _) => Err(BackendError::InvalidOperand(
                "non-void call requires a destination".to_owned(),
            )),
        }
    }

    fn lower_host_builtin(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        let Some(CIROperand::Var(name)) = instr.srcs.first() else {
            return Err(BackendError::InvalidOperand(
                "call_builtin srcs[0] must be Var(builtin_name)".to_owned(),
            ));
        };
        match name.as_str() {
            "print_i64" => {
                if instr.dest.is_some() || instr.ty != "void" || instr.srcs.len() != 2 {
                    return Err(BackendError::InvalidOperand(
                        "call_builtin print_i64 requires one argument and returns void".to_owned(),
                    ));
                }
                let value = self.var_location(instr, 1, "call_builtin print_i64")?;
                self.words.push(encode_addi(A0, value.low(), 0));
                self.copy_or_extend_high(A1, value, true);
                self.load_constant(HOST_ECALL_SERVICE_REGISTER as u32, HOST_ECALL_WRITE_I64);
            }
            "putchar" => {
                if instr.dest.is_some() || instr.ty != "void" || instr.srcs.len() != 2 {
                    return Err(BackendError::InvalidOperand(
                        "call_builtin putchar requires one argument and returns void".to_owned(),
                    ));
                }
                let value = self.var_src(instr, 1, "call_builtin putchar")?;
                self.words.push(encode_addi(A0, value, 0));
                self.load_constant(HOST_ECALL_SERVICE_REGISTER as u32, HOST_ECALL_WRITE_BYTE);
            }
            "print_f64" => {
                if instr.dest.is_some() || instr.ty != "void" || instr.srcs.len() != 2 {
                    return Err(BackendError::InvalidOperand(
                        "call_builtin print_f64 requires one f64 argument and returns void"
                            .to_owned(),
                    ));
                }
                self.stage_f64_argument(instr, 1, "call_builtin print_f64", 0)?;
                self.load_host_argument_pair(A0, A1, 0);
                self.load_constant(HOST_ECALL_SERVICE_REGISTER as u32, HOST_ECALL_WRITE_F64);
            }
            "getchar" => {
                if instr.dest.is_none() || instr.ty != "i64" || instr.srcs.len() != 1 {
                    return Err(BackendError::InvalidOperand(
                        "call_builtin getchar takes no arguments and returns i64".to_owned(),
                    ));
                }
                self.load_constant(HOST_ECALL_SERVICE_REGISTER as u32, HOST_ECALL_READ_BYTE);
                self.words.push(encode_ecall());
                let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, "call_builtin getchar")? else {
                    unreachable!("getchar returns an i64 pair")
                };
                self.words.push(encode_addi(lo, A0, 0));
                self.words.push(encode_addi(hi, A1, 0));
                        return Ok(());
            }
            _ => return Err(BackendError::UnsupportedOp(format!("call_builtin {name}"))),
        }
        self.words.push(encode_ecall());
        Ok(())
    }

    fn lower_f64_binary(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        service: u32,
    ) -> Result<(), BackendError> {
        self.stage_f64_argument(instr, 0, op, 0)?;
        self.stage_f64_argument(instr, 1, op, 2)?;
        self.load_host_argument_pair(A0, A1, 0);
        self.load_host_argument_pair(A2, A3, 2);
        self.load_constant(HOST_ECALL_SERVICE_REGISTER as u32, service);
        self.words.push(encode_ecall());
        self.words.push(encode_sw(A0, STACK_POINTER, 0));
        self.words.push(encode_sw(A1, STACK_POINTER, 4));
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("f64 results always use a pair")
        };
        self.words.push(encode_lw(lo, STACK_POINTER, 0));
        self.words.push(encode_lw(hi, STACK_POINTER, 4));
        Ok(())
    }

    fn lower_f64_comparison(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        relation: &str,
    ) -> Result<(), BackendError> {
        self.stage_f64_argument(instr, 0, op, 0)?;
        self.stage_f64_argument(instr, 1, op, 2)?;
        self.load_host_argument_pair(A0, A1, 0);
        self.load_host_argument_pair(A2, A3, 2);
        self.load_constant(HOST_ECALL_SERVICE_REGISTER as u32, HOST_ECALL_F64_CMP);
        self.words.push(encode_ecall());
        self.words.push(encode_sw(A0, STACK_POINTER, 0));
        let destination = self.dest(instr, op)?;
        self.words.push(encode_lw(destination, STACK_POINTER, 0));
        match relation {
            "eq" => self.words.push(riscv_encoder::encode_sltiu(destination, destination, 1)),
            "ne" => self.words.push(encode_sltu(destination, X0_ZERO, destination)),
            "lt" => self.words.push(encode_slt(destination, destination, X0_ZERO)),
            "gt" => self.words.push(encode_slt(destination, X0_ZERO, destination)),
            "le" => {
                self.words.push(encode_slt(destination, X0_ZERO, destination));
                self.words.push(encode_xori(destination, destination, 1));
            }
            "ge" => {
                self.words.push(encode_slt(destination, destination, X0_ZERO));
                self.words.push(encode_xori(destination, destination, 1));
            }
            _ => return Err(BackendError::UnsupportedOp(op.to_owned())),
        }
        Ok(())
    }

    fn lower_i64_to_f64(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if instr.ty != "f64" || instr.srcs.len() != 1 {
            return Err(BackendError::InvalidOperand(
                "int_to_real requires one i64 source and an f64 destination".to_owned(),
            ));
        }
        let value = self.var_location(instr, 0, "int_to_real")?;
        self.words.push(encode_sw(value.low(), STACK_POINTER, 0));
        self.copy_or_extend_high(SECOND_SCRATCH_REGISTER, value, true);
        self.words
            .push(encode_sw(SECOND_SCRATCH_REGISTER, STACK_POINTER, 4));
        self.load_host_argument_pair(A0, A1, 0);
        self.load_constant(HOST_ECALL_SERVICE_REGISTER as u32, HOST_ECALL_I64_TO_F64);
        self.words.push(encode_ecall());
        self.words.push(encode_sw(A0, STACK_POINTER, 0));
        self.words.push(encode_sw(A1, STACK_POINTER, 4));
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, "int_to_real")? else {
            unreachable!("f64 results always use a pair")
        };
        self.words.push(encode_lw(lo, STACK_POINTER, 0));
        self.words.push(encode_lw(hi, STACK_POINTER, 4));
        Ok(())
    }

    fn lower_f64_to_i64_trunc(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if instr.ty != "i64" || instr.srcs.len() != 1 {
            return Err(BackendError::InvalidOperand(
                "real_to_int_trunc requires one f64 source and an i64 destination".to_owned(),
            ));
        }
        self.stage_f64_argument(instr, 0, "real_to_int_trunc", 0)?;
        self.load_host_argument_pair(A0, A1, 0);
        self.load_constant(
            HOST_ECALL_SERVICE_REGISTER as u32,
            HOST_ECALL_F64_TO_I64_TRUNC,
        );
        self.words.push(encode_ecall());
        self.words.push(encode_sw(A0, STACK_POINTER, 0));
        self.words.push(encode_sw(A1, STACK_POINTER, 4));
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, "real_to_int_trunc")?
        else {
            unreachable!("i64 results always use a pair")
        };
        self.words.push(encode_lw(lo, STACK_POINTER, 0));
        self.words.push(encode_lw(hi, STACK_POINTER, 4));
        Ok(())
    }

    fn lower_f64_to_i64_floor(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if instr.ty != "i64" || instr.srcs.len() != 1 {
            return Err(BackendError::InvalidOperand(
                "real_to_int_floor requires one f64 source and an i64 destination".to_owned(),
            ));
        }

        self.stage_f64_argument(instr, 0, "real_to_int_floor", 0)?;
        self.load_host_argument_pair(A0, A1, 0);
        self.load_constant(HOST_ECALL_SERVICE_REGISTER as u32, HOST_ECALL_F64_FLOOR);
        self.words.push(encode_ecall());
        self.words.push(encode_sw(A0, STACK_POINTER, 0));
        self.words.push(encode_sw(A1, STACK_POINTER, 4));

        self.load_host_argument_pair(A0, A1, 0);
        self.load_constant(
            HOST_ECALL_SERVICE_REGISTER as u32,
            HOST_ECALL_F64_TO_I64_TRUNC,
        );
        self.words.push(encode_ecall());
        self.words.push(encode_sw(A0, STACK_POINTER, 0));
        self.words.push(encode_sw(A1, STACK_POINTER, 4));
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, "real_to_int_floor")?
        else {
            unreachable!("i64 results always use a pair")
        };
        self.words.push(encode_lw(lo, STACK_POINTER, 0));
        self.words.push(encode_lw(hi, STACK_POINTER, 4));
        Ok(())
    }

    fn stage_f64_argument(
        &mut self,
        instr: &CIRInstr,
        index: usize,
        op: &str,
        word_index: usize,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { lo, hi } = self.var_location(instr, index, op)? else {
            return Err(BackendError::InvalidOperand(format!(
                "{op} srcs[{index}] must be an f64 pair"
            )));
        };
        let offset = (word_index * 4) as i32;
        self.words.push(encode_sw(lo, STACK_POINTER, offset));
        self.words.push(encode_sw(hi, STACK_POINTER, offset + 4));
        Ok(())
    }

    fn load_host_argument_pair(
        &mut self,
        low_register: u32,
        high_register: u32,
        word_index: usize,
    ) {
        let offset = (word_index * 4) as i32;
        self.words.push(encode_lw(low_register, STACK_POINTER, offset));
        self.words
            .push(encode_lw(high_register, STACK_POINTER, offset + 4));
    }

    fn lower_global_load(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if instr.srcs.len() != 1 {
            return Err(BackendError::InvalidOperand(format!(
                "global_load requires one global name, got {} operands",
                instr.srcs.len()
            )));
        }
        let slot = self.global_slot(instr, "global_load")?;
        if matches!(slot.ty.as_str(), "i64" | "u64" | "str") {
            let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, "global_load")? else {
                unreachable!("dest_pair always returns a pair")
            };
            self.reserve_global_address(slot.offset);
            self.words.push(encode_lw(lo, SCRATCH_REGISTER, 0));
            self.words.push(encode_lw(hi, SCRATCH_REGISTER, 4));
        } else {
            let destination = self.dest(instr, "global_load")?;
            self.reserve_global_address(slot.offset);
            self.words.push(encode_lw(destination, SCRATCH_REGISTER, 0));
            self.mask_unsigned(destination, &slot.ty);
        }
        Ok(())
    }

    fn lower_global_store(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if instr.dest.is_some() {
            return Err(BackendError::InvalidOperand(
                "global_store must not have a destination".to_owned(),
            ));
        }
        if instr.srcs.len() != 2 {
            return Err(BackendError::InvalidOperand(format!(
                "global_store requires a global name and one value, got {} operands",
                instr.srcs.len()
            )));
        }
        let slot = self.global_slot(instr, "global_store")?;
        if matches!(slot.ty.as_str(), "i64" | "u64" | "str") {
            let source = self.var_location(instr, 1, "global_store")?;
            self.reserve_global_address(slot.offset);
            self.words.push(encode_sw(source.low(), SCRATCH_REGISTER, 0));
            self.copy_or_extend_high(SECOND_SCRATCH_REGISTER, source, is_signed(&slot.ty));
            self.words
                .push(encode_sw(SECOND_SCRATCH_REGISTER, SCRATCH_REGISTER, 4));
        } else {
            let source = self.var_src(instr, 1, "global_store")?;
            self.reserve_global_address(slot.offset);
            self.words.push(encode_sw(source, SCRATCH_REGISTER, 0));
        }
        Ok(())
    }

    fn lower_alloc_bytes(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if instr.srcs.len() != 1 {
            return Err(BackendError::InvalidOperand(format!(
                "alloc_bytes requires one size operand, got {}",
                instr.srcs.len()
            )));
        }
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, "alloc_bytes")? else {
            unreachable!("alloc_bytes requires an i64/u64 destination")
        };
        if let Some(slot) = self.byte_allocation(instr)? {
            self.reserve_data_address(slot.offset);
            self.words.push(encode_addi(lo, SCRATCH_REGISTER, 0));
            self.load_constant(hi, slot.size as u32);
            return Ok(());
        }
        let dynamic = self.dynamic_byte_allocation(instr, "alloc_bytes")?;
        let size = self.var_location(instr, 0, "alloc_bytes")?;
        self.guard_high_word_is_zero(size);
        let cursor_offset = self.heap_cursor_offset()?;
        self.reserve_data_address(cursor_offset);
        self.words
            .push(encode_lw(SECOND_SCRATCH_REGISTER, SCRATCH_REGISTER, 0));
        self.words
            .push(encode_add(DIVISION_TEMP_REGISTER, SECOND_SCRATCH_REGISTER, size.low()));
        self.words.push(encode_sltu(
            DIVISION_BORROW_REGISTER,
            DIVISION_TEMP_REGISTER,
            SECOND_SCRATCH_REGISTER,
        ));
        let no_overflow = self.internal_label("alloc_no_overflow");
        self.record_named_branch(
            no_overflow.clone(),
            BranchKind::EqZero {
                rs1: DIVISION_BORROW_REGISTER,
            },
        );
        self.emit_memory_exit();
        self.mark_label(no_overflow);
        self.load_constant(DIVISION_BORROW_REGISTER, (DEFAULT_MEMORY_SIZE - 15) as u32);
        self.words.push(encode_sltu(
            SCRATCH_REGISTER,
            DIVISION_TEMP_REGISTER,
            DIVISION_BORROW_REGISTER,
        ));
        let fits_memory = self.internal_label("alloc_fits_memory");
        self.record_named_branch(
            fits_memory.clone(),
            BranchKind::NeZero {
                rs1: SCRATCH_REGISTER,
            },
        );
        self.emit_memory_exit();
        self.mark_label(fits_memory);
        // ... and below the frames on the stack right now.
        self.words.push(encode_sltu(
            SCRATCH_REGISTER,
            STACK_POINTER,
            DIVISION_TEMP_REGISTER,
        ));
        let below_stack = self.internal_label("alloc_below_stack");
        self.record_named_branch(
            below_stack.clone(),
            BranchKind::EqZero {
                rs1: SCRATCH_REGISTER,
            },
        );
        self.emit_memory_exit();
        self.mark_label(below_stack);
        self.reserve_data_address(cursor_offset);
        self.words
            .push(encode_sw(DIVISION_TEMP_REGISTER, SCRATCH_REGISTER, 0));
        self.reserve_data_address(dynamic.size_offset);
        self.words.push(encode_sw(size.low(), SCRATCH_REGISTER, 0));
        self.words
            .push(encode_addi(lo, SECOND_SCRATCH_REGISTER, 0));
        self.words.push(encode_addi(hi, size.low(), 0));
        Ok(())
    }

    fn lower_str_const(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if instr.ty != "str" || instr.srcs.len() != 1 {
            return Err(BackendError::InvalidOperand(
                "str_const requires one literal operand and a str destination".to_owned(),
            ));
        }
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, "str_const")? else {
            unreachable!("str_const uses an address/length pair")
        };
        let image = self.data_image(instr)?;
        self.reserve_data_address(image.offset);
        self.words.push(encode_addi(lo, SCRATCH_REGISTER, 0));
        self.load_constant(hi, image.bytes.len() as u32);
        Ok(())
    }

    fn lower_load_byte(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if instr.srcs.len() != 2 {
            return Err(BackendError::InvalidOperand(format!(
                "load_byte requires base and offset operands, got {}",
                instr.srcs.len()
            )));
        }
        if instr.ty == "str" {
            return Err(BackendError::UnsupportedType("str".to_owned()));
        }
        self.require_scalar_type(&instr.ty, "load_byte")?;
        let base = self.var_location(instr, 0, "load_byte")?;
        let offset = self.var_location(instr, 1, "load_byte")?;
        self.guard_byte_access(base, offset, "load_byte")?;
        self.words
            .push(encode_add(SCRATCH_REGISTER, base.low(), offset.low()));
        if matches!(instr.ty.as_str(), "i64" | "u64") {
            let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, "load_byte")? else {
                unreachable!("load_byte wide destination uses a register pair")
            };
            self.words.push(encode_lbu(lo, SCRATCH_REGISTER, 0));
            self.words.push(encode_addi(hi, X0_ZERO, 0));
        } else {
            let destination = self.dest(instr, "load_byte")?;
            self.words.push(encode_lbu(destination, SCRATCH_REGISTER, 0));
            self.mask_unsigned(destination, &instr.ty);
        }
        Ok(())
    }

    fn lower_store_byte(&mut self, instr: &CIRInstr) -> Result<(), BackendError> {
        if instr.dest.is_some() {
            return Err(BackendError::InvalidOperand(
                "store_byte must not have a destination".to_owned(),
            ));
        }
        if instr.srcs.len() != 3 {
            return Err(BackendError::InvalidOperand(format!(
                "store_byte requires base, offset, and value operands, got {}",
                instr.srcs.len()
            )));
        }
        let base = self.var_location(instr, 0, "store_byte")?;
        let offset = self.var_location(instr, 1, "store_byte")?;
        let value = self.var_src(instr, 2, "store_byte")?;
        self.guard_byte_access(base, offset, "store_byte")?;
        self.words
            .push(encode_add(SCRATCH_REGISTER, base.low(), offset.low()));
        self.words.push(encode_sb(value, SCRATCH_REGISTER, 0));
        Ok(())
    }

    /// Copy a value.  A narrow destination keeps only the low word (masked if
    /// unsigned); `store_slot` extends it again.
    fn lower_move(&mut self, instr: &CIRInstr, ty: &str, op: &str) -> Result<(), BackendError> {
        let source = self.var_location(instr, 0, op)?;
        if !is_pair_type(ty) {
            let destination = self.dest(instr, op)?;
            self.words.push(encode_addi(destination, source.low(), 0));
            self.mask_unsigned(destination, ty);
            return Ok(());
        }
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("dest_pair always returns a pair")
        };
        self.words.push(encode_addi(lo, source.low(), 0));
        self.copy_or_extend_high(hi, source, is_signed(ty));
        Ok(())
    }

    fn check_branch_offset(label: &str, offset: i64, max: i64) -> Result<(), BackendError> {
        if offset < -max || offset >= max {
            return Err(BackendError::BranchOutOfRange {
                label: label.to_owned(),
                offset,
            });
        }
        Ok(())
    }

    fn record_branch(
        &mut self,
        instr: &CIRInstr,
        label_index: usize,
        kind: BranchKind,
        op: &str,
    ) -> Result<(), BackendError> {
        let label = self.label_src(instr, label_index, op)?;
        self.branches.push(PendingBranch {
            word_index: self.words.len(),
            label,
            kind,
        });
        self.words.push(0);
        Ok(())
    }

    fn record_named_branch(&mut self, label: String, kind: BranchKind) {
        self.branches.push(PendingBranch {
            word_index: self.words.len(),
            label,
            kind,
        });
        self.words.push(0);
    }

    fn mark_label(&mut self, label: String) {
        self.labels.insert(label, self.words.len() * 4);
    }

    fn internal_label(&mut self, suffix: &str) -> String {
        let label = format!(".__riscv_wide_cmp_{}_{}", self.next_internal_label, suffix);
        self.next_internal_label += 1;
        label
    }

    /// Registers for the result of the current instruction.  They never overlap
    /// its operands, so `x = x + y` reads the old `x` to the end.
    fn dest(&mut self, instr: &CIRInstr, op: &str) -> Result<u32, BackendError> {
        if instr.dest.is_none() {
            return Err(BackendError::InvalidOperand(format!("{op} requires a dest")));
        }
        let (lo, _) = self.free_pair()?;
        self.result = Some(ValueLocation::Word(lo));
        Ok(lo)
    }

    fn dest_pair(&mut self, instr: &CIRInstr, op: &str) -> Result<ValueLocation, BackendError> {
        if instr.dest.is_none() {
            return Err(BackendError::InvalidOperand(format!("{op} requires a dest")));
        }
        let (lo, hi) = self.free_pair()?;
        let location = ValueLocation::Pair { lo, hi };
        self.result = Some(location);
        Ok(location)
    }

    fn free_pair(&self) -> Result<(u32, u32), BackendError> {
        VALUE_REGISTER_PAIRS
            .get(self.env.len())
            .copied()
            .ok_or(BackendError::OutOfRegisters)
    }

    /// The low word of an operand: what a narrow operation consumes.
    fn var_src(&mut self, instr: &CIRInstr, index: usize, op: &str) -> Result<u32, BackendError> {
        Ok(self.var_location(instr, index, op)?.low())
    }

    fn var_location(
        &self,
        instr: &CIRInstr,
        index: usize,
        op: &str,
    ) -> Result<ValueLocation, BackendError> {
        let name = match instr.srcs.get(index) {
            Some(CIROperand::Var(name)) => name,
            _ => {
                return Err(BackendError::InvalidOperand(format!(
                    "{op} srcs[{index}] must be Var"
                )))
            }
        };
        self.env
            .iter()
            .find_map(|(existing, location)| (existing == name).then_some(*location))
            .ok_or_else(|| BackendError::UndefinedVariable(name.to_owned()))
    }

    fn label_src(&self, instr: &CIRInstr, index: usize, op: &str) -> Result<String, BackendError> {
        match instr.srcs.get(index) {
            Some(CIROperand::Var(name)) => Ok(name.clone()),
            _ => Err(BackendError::InvalidOperand(format!(
                "{op} srcs[{index}] must be a label Var"
            ))),
        }
    }

    fn restore_stack_frame(&mut self) {
        if let Some(offset) = self.return_address_offset {
            self.words.push(encode_lw(X1_RA, STACK_POINTER, offset));
        }
        self.adjust_stack_pointer(self.frame_size);
    }

    fn lower_wide_add(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        signed: bool,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("dest_pair always returns a pair")
        };
        let lhs = self.var_location(instr, 0, op)?;
        let rhs = self.var_location(instr, 1, op)?;
        let lhs_lo = lhs.low();
        self.words.push(encode_add(lo, lhs_lo, rhs.low()));
        self.words.push(encode_sltu(SCRATCH_REGISTER, lo, lhs_lo));
        self.copy_or_extend_high(hi, lhs, signed);
        self.words.push(encode_add(hi, hi, SCRATCH_REGISTER));
        self.add_or_extend_high(hi, rhs, signed);
        Ok(())
    }

    fn lower_wide_sub(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        signed: bool,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("dest_pair always returns a pair")
        };
        let lhs = self.var_location(instr, 0, op)?;
        let rhs = self.var_location(instr, 1, op)?;
        let lhs_lo = lhs.low();
        self.words.push(encode_sub(lo, lhs_lo, rhs.low()));
        self.copy_or_extend_high(hi, lhs, signed);
        self.sub_or_extend_high(hi, rhs, signed);
        self.words
            .push(encode_sltu(SCRATCH_REGISTER, lhs_lo, rhs.low()));
        self.words.push(encode_sub(hi, hi, SCRATCH_REGISTER));
        Ok(())
    }

    fn lower_wide_mul(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        signed: bool,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("dest_pair always returns a pair")
        };
        let lhs = self.var_location(instr, 0, op)?;
        let rhs = self.var_location(instr, 1, op)?;
        self.words.push(encode_addi(DIVISION_COUNTER_REGISTER, rhs.low(), 0));
        let rhs_lo = DIVISION_COUNTER_REGISTER;

        // (a_hi * 2^32 + a_lo) * (b_hi * 2^32 + b_lo), modulo 2^64.
        // Only the low word of each cross product contributes to the result.
        self.copy_or_extend_high(SECOND_SCRATCH_REGISTER, lhs, signed);
        self.copy_or_extend_high(SCRATCH_REGISTER, rhs, signed);
        self.words.push(encode_mul(lo, lhs.low(), rhs_lo));
        self.words.push(encode_mulhu(hi, lhs.low(), rhs_lo));
        self.words.push(encode_mul(SCRATCH_REGISTER, lhs.low(), SCRATCH_REGISTER));
        self.words.push(encode_add(hi, hi, SCRATCH_REGISTER));
        self.words.push(encode_mul(SCRATCH_REGISTER, SECOND_SCRATCH_REGISTER, rhs_lo));
        self.words.push(encode_add(hi, hi, SCRATCH_REGISTER));
        Ok(())
    }

    /// Lower unsigned 64-bit division and remainder with the standard
    /// restoring algorithm. The quotient lives in the destination pair while
    /// `x31`/`x27` hold the low/high running remainder, leaving the divisor
    /// untouched.
    /// A zero divisor deliberately needs no special branch: every remainder is
    /// greater than or equal to zero, so the loop produces all-one quotient
    /// bits and preserves the dividend as the remainder, matching RV32M.
    fn lower_wide_unsigned_divmod(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        family: &str,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("dest_pair always returns a pair")
        };
        let lhs = self.var_location(instr, 0, op)?;
        let rhs = self.var_location(instr, 1, op)?;

        self.words.push(encode_addi(lo, lhs.low(), 0));
        self.copy_or_extend_high(hi, lhs, false);
        self.lower_wide_unsigned_divmod_values(ValueLocation::Pair { lo, hi }, rhs, family);
        Ok(())
    }

    fn lower_wide_signed_divmod(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        family: &str,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("dest_pair always returns a pair")
        };
        let lhs = self.var_location(instr, 0, op)?;
        let rhs = self.var_location(instr, 1, op)?;

        self.words.push(encode_addi(lo, lhs.low(), 0));
        self.copy_or_extend_high(hi, lhs, true);
        self.copy_or_extend_high(DIVISION_LHS_SIGN_REGISTER, lhs, true);
        self.words.push(encode_srai(
            DIVISION_LHS_SIGN_REGISTER,
            DIVISION_LHS_SIGN_REGISTER,
            31,
        ));

        self.words
            .push(encode_addi(DIVISION_DIVISOR_LOW_REGISTER, rhs.low(), 0));
        self.copy_or_extend_high(DIVISION_DIVISOR_HIGH_REGISTER, rhs, true);
        self.words.push(encode_srai(
            DIVISION_QUOTIENT_SIGN_REGISTER,
            DIVISION_DIVISOR_HIGH_REGISTER,
            31,
        ));
        self.words.push(encode_xor(
            DIVISION_QUOTIENT_SIGN_REGISTER,
            DIVISION_QUOTIENT_SIGN_REGISTER,
            DIVISION_LHS_SIGN_REGISTER,
        ));
        self.words.push(encode_or(
            DIVISION_TEMP_REGISTER,
            DIVISION_DIVISOR_LOW_REGISTER,
            DIVISION_DIVISOR_HIGH_REGISTER,
        ));
        self.words.push(encode_sltu(
            DIVISION_DIVISOR_NONZERO_REGISTER,
            X0_ZERO,
            DIVISION_TEMP_REGISTER,
        ));

        let lhs_magnitude = self.internal_label("sdiv_lhs_magnitude");
        self.record_named_branch(
            lhs_magnitude.clone(),
            BranchKind::EqZero {
                rs1: DIVISION_LHS_SIGN_REGISTER,
            },
        );
        self.negate_pair(lo, hi);
        self.mark_label(lhs_magnitude);

        let rhs_magnitude = self.internal_label("sdiv_rhs_magnitude");
        // Preserve the quotient sign above, then reconstruct the divisor sign
        // from its original high word before normalization.
        self.words.push(encode_srai(
            DIVISION_TEMP_REGISTER,
            DIVISION_DIVISOR_HIGH_REGISTER,
            31,
        ));
        self.record_named_branch(
            rhs_magnitude.clone(),
            BranchKind::EqZero {
                rs1: DIVISION_TEMP_REGISTER,
            },
        );
        self.negate_pair(
            DIVISION_DIVISOR_LOW_REGISTER,
            DIVISION_DIVISOR_HIGH_REGISTER,
        );
        self.mark_label(rhs_magnitude);

        self.lower_wide_unsigned_divmod_values(
            ValueLocation::Pair { lo, hi },
            ValueLocation::Pair {
                lo: DIVISION_DIVISOR_LOW_REGISTER,
                hi: DIVISION_DIVISOR_HIGH_REGISTER,
            },
            family,
        );

        let sign_done = self.internal_label("sdiv_sign_done");
        if family == "div" {
            self.record_named_branch(
                sign_done.clone(),
                BranchKind::EqZero {
                    rs1: DIVISION_DIVISOR_NONZERO_REGISTER,
                },
            );
            self.record_named_branch(
                sign_done.clone(),
                BranchKind::EqZero {
                    rs1: DIVISION_QUOTIENT_SIGN_REGISTER,
                },
            );
        } else {
            self.record_named_branch(
                sign_done.clone(),
                BranchKind::EqZero {
                    rs1: DIVISION_LHS_SIGN_REGISTER,
                },
            );
        }
        self.negate_pair(lo, hi);
        self.mark_label(sign_done);
        Ok(())
    }

    fn lower_wide_unsigned_divmod_values(
        &mut self,
        destination: ValueLocation,
        rhs: ValueLocation,
        family: &str,
    ) {
        let ValueLocation::Pair { lo, hi } = destination else {
            unreachable!("wide division always has a pair destination")
        };
        let rhs_hi = match rhs {
            ValueLocation::Pair { hi, .. } => hi,
            ValueLocation::Word(_) => X0_ZERO,
        };

        self.words.push(encode_addi(SCRATCH_REGISTER, X0_ZERO, 0));
        self.words
            .push(encode_addi(SECOND_SCRATCH_REGISTER, X0_ZERO, 0));
        self.words
            .push(encode_addi(DIVISION_COUNTER_REGISTER, X0_ZERO, 64));

        let loop_label = self.internal_label("udiv_loop");
        let subtract_label = self.internal_label("udiv_subtract");
        let next_label = self.internal_label("udiv_next");
        self.mark_label(loop_label.clone());

        // Shift the next quotient bit into the remainder, then left-shift
        // the quotient so its low bit can record whether subtraction occurs.
        self.words
            .push(encode_srli(DIVISION_TEMP_REGISTER, hi, 31));
        self.words.push(encode_srli(
            DIVISION_BORROW_REGISTER,
            SCRATCH_REGISTER,
            31,
        ));
        self.words.push(encode_slli(
            SECOND_SCRATCH_REGISTER,
            SECOND_SCRATCH_REGISTER,
            1,
        ));
        self.words.push(encode_or(
            SECOND_SCRATCH_REGISTER,
            SECOND_SCRATCH_REGISTER,
            DIVISION_BORROW_REGISTER,
        ));
        self.words
            .push(encode_slli(SCRATCH_REGISTER, SCRATCH_REGISTER, 1));
        self.words.push(encode_or(
            SCRATCH_REGISTER,
            SCRATCH_REGISTER,
            DIVISION_TEMP_REGISTER,
        ));
        self.words
            .push(encode_srli(DIVISION_TEMP_REGISTER, lo, 31));
        self.words.push(encode_slli(hi, hi, 1));
        self.words
            .push(encode_or(hi, hi, DIVISION_TEMP_REGISTER));
        self.words.push(encode_slli(lo, lo, 1));

        // Compare the two-word remainder with the divisor without needing a
        // branch kind beyond "nonzero". A high-word difference decides first;
        // equal highs fall through to the unsigned low-word comparison.
        self.words.push(encode_sltu(
            DIVISION_TEMP_REGISTER,
            SECOND_SCRATCH_REGISTER,
            rhs_hi,
        ));
        self.record_named_branch(
            next_label.clone(),
            BranchKind::NeZero {
                rs1: DIVISION_TEMP_REGISTER,
            },
        );
        self.words.push(encode_sltu(
            DIVISION_TEMP_REGISTER,
            rhs_hi,
            SECOND_SCRATCH_REGISTER,
        ));
        self.record_named_branch(
            subtract_label.clone(),
            BranchKind::NeZero {
                rs1: DIVISION_TEMP_REGISTER,
            },
        );
        self.words.push(encode_sltu(
            DIVISION_TEMP_REGISTER,
            SCRATCH_REGISTER,
            rhs.low(),
        ));
        self.record_named_branch(
            next_label.clone(),
            BranchKind::NeZero {
                rs1: DIVISION_TEMP_REGISTER,
            },
        );

        self.mark_label(subtract_label);
        self.words.push(encode_sltu(
            DIVISION_BORROW_REGISTER,
            SCRATCH_REGISTER,
            rhs.low(),
        ));
        self.words
            .push(encode_sub(SCRATCH_REGISTER, SCRATCH_REGISTER, rhs.low()));
        self.words.push(encode_sub(
            SECOND_SCRATCH_REGISTER,
            SECOND_SCRATCH_REGISTER,
            rhs_hi,
        ));
        self.words.push(encode_sub(
            SECOND_SCRATCH_REGISTER,
            SECOND_SCRATCH_REGISTER,
            DIVISION_BORROW_REGISTER,
        ));
        self.words.push(encode_ori(lo, lo, 1));

        self.mark_label(next_label);
        self.words.push(encode_addi(
            DIVISION_COUNTER_REGISTER,
            DIVISION_COUNTER_REGISTER,
            -1,
        ));
        self.record_named_branch(
            loop_label,
            BranchKind::NeZero {
                rs1: DIVISION_COUNTER_REGISTER,
            },
        );

        if family == "mod" {
            self.words.push(encode_addi(lo, SCRATCH_REGISTER, 0));
            self.words
                .push(encode_addi(hi, SECOND_SCRATCH_REGISTER, 0));
        }
    }

    fn negate_pair(&mut self, lo: u32, hi: u32) {
        self.words.push(encode_sub(lo, X0_ZERO, lo));
        self.words
            .push(encode_sltu(DIVISION_TEMP_REGISTER, X0_ZERO, lo));
        self.words.push(encode_sub(hi, X0_ZERO, hi));
        self.words
            .push(encode_sub(hi, hi, DIVISION_TEMP_REGISTER));
    }

    fn lower_wide_bitwise(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        family: &str,
        signed: bool,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("dest_pair always returns a pair")
        };
        let lhs = self.var_location(instr, 0, op)?;
        let rhs = self.var_location(instr, 1, op)?;
        let encode = |rd, left, right| match family {
            "and" => encode_and(rd, left, right),
            "or" => encode_or(rd, left, right),
            "xor" => encode_xor(rd, left, right),
            _ => unreachable!("only bitwise families use this helper"),
        };
        self.words.push(encode(lo, lhs.low(), rhs.low()));
        self.copy_or_extend_high(SCRATCH_REGISTER, lhs, signed);
        self.copy_or_extend_high(SECOND_SCRATCH_REGISTER, rhs, signed);
        self.words
            .push(encode(hi, SCRATCH_REGISTER, SECOND_SCRATCH_REGISTER));
        Ok(())
    }

    fn lower_wide_not(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        signed: bool,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("dest_pair always returns a pair")
        };
        let src = self.var_location(instr, 0, op)?;
        self.words.push(encode_xori(lo, src.low(), -1));
        self.copy_or_extend_high(SCRATCH_REGISTER, src, signed);
        self.words.push(encode_xori(hi, SCRATCH_REGISTER, -1));
        Ok(())
    }

    fn lower_wide_shift(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        left: bool,
        arithmetic_right: bool,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { lo, hi } = self.dest_pair(instr, op)? else {
            unreachable!("dest_pair always returns a pair")
        };
        let value = self.var_location(instr, 0, op)?;
        // A 64-bit count with any high bit set is past the width: saturate it
        // to 64 in a register of its own (the count may be the value itself).
        let count = match self.var_location(instr, 1, op)? {
            ValueLocation::Word(register) => register,
            ValueLocation::Pair { lo, hi } => {
                self.words.push(encode_addi(DIVISION_BORROW_REGISTER, lo, 0));
                self.words.push(encode_beq(hi, X0_ZERO, 8));
                self.words
                    .push(encode_addi(DIVISION_BORROW_REGISTER, X0_ZERO, 64));
                DIVISION_BORROW_REGISTER
            }
        };
        let signed_value = arithmetic_right;
        self.copy_or_extend_high(SECOND_SCRATCH_REGISTER, value, signed_value);

        let in_range_label = self.internal_label("shift_in_range");
        let under_word_label = self.internal_label("shift_under_word");
        let zero_label = self.internal_label("shift_zero");
        let end_label = self.internal_label("shift_end");

        self.words
            .push(riscv_encoder::encode_sltiu(SCRATCH_REGISTER, count, 64));
        self.record_named_branch(
            in_range_label.clone(),
            BranchKind::NeZero {
                rs1: SCRATCH_REGISTER,
            },
        );
        if arithmetic_right {
            self.words
                .push(encode_srai(lo, SECOND_SCRATCH_REGISTER, 31));
            self.words
                .push(encode_srai(hi, SECOND_SCRATCH_REGISTER, 31));
        } else {
            self.words.push(encode_addi(lo, X0_ZERO, 0));
            self.words.push(encode_addi(hi, X0_ZERO, 0));
        }
        self.record_named_branch(end_label.clone(), BranchKind::Jump);

        self.mark_label(in_range_label);
        self.words
            .push(riscv_encoder::encode_sltiu(SCRATCH_REGISTER, count, 32));
        self.record_named_branch(
            under_word_label.clone(),
            BranchKind::NeZero {
                rs1: SCRATCH_REGISTER,
            },
        );
        self.words.push(encode_addi(SCRATCH_REGISTER, count, -32));
        if left {
            self.words
                .push(encode_sll(hi, value.low(), SCRATCH_REGISTER));
            self.words.push(encode_addi(lo, X0_ZERO, 0));
        } else {
            let shift = if arithmetic_right {
                encode_sra
            } else {
                encode_srl
            };
            self.words
                .push(shift(lo, SECOND_SCRATCH_REGISTER, SCRATCH_REGISTER));
            if arithmetic_right {
                self.words
                    .push(encode_srai(hi, SECOND_SCRATCH_REGISTER, 31));
            } else {
                self.words.push(encode_addi(hi, X0_ZERO, 0));
            }
        }
        self.record_named_branch(end_label.clone(), BranchKind::Jump);

        self.mark_label(under_word_label);
        self.record_named_branch(zero_label.clone(), BranchKind::EqZero { rs1: count });
        if left {
            self.words.push(encode_sll(lo, value.low(), count));
            self.words
                .push(encode_sll(hi, SECOND_SCRATCH_REGISTER, count));
            self.words
                .push(encode_sub(SCRATCH_REGISTER, X0_ZERO, count));
            self.words
                .push(encode_addi(SCRATCH_REGISTER, SCRATCH_REGISTER, 32));
            self.words
                .push(encode_srl(SCRATCH_REGISTER, value.low(), SCRATCH_REGISTER));
            self.words.push(encode_or(hi, hi, SCRATCH_REGISTER));
        } else {
            let shift = if arithmetic_right {
                encode_sra
            } else {
                encode_srl
            };
            self.words.push(shift(lo, value.low(), count));
            self.words
                .push(encode_sub(SCRATCH_REGISTER, X0_ZERO, count));
            self.words
                .push(encode_addi(SCRATCH_REGISTER, SCRATCH_REGISTER, 32));
            self.words.push(encode_sll(
                SCRATCH_REGISTER,
                SECOND_SCRATCH_REGISTER,
                SCRATCH_REGISTER,
            ));
            self.words.push(encode_or(lo, lo, SCRATCH_REGISTER));
            self.words.push(shift(hi, SECOND_SCRATCH_REGISTER, count));
        }
        self.record_named_branch(end_label.clone(), BranchKind::Jump);

        self.mark_label(zero_label);
        self.words.push(encode_addi(lo, value.low(), 0));
        self.words.push(encode_addi(hi, SECOND_SCRATCH_REGISTER, 0));
        self.mark_label(end_label);
        Ok(())
    }

    fn lower_wide_comparison(
        &mut self,
        instr: &CIRInstr,
        op: &str,
        relation: &str,
        signed: bool,
    ) -> Result<(), BackendError> {
        let rd = self.dest(instr, op)?;
        let lhs = self.var_location(instr, 0, op)?;
        let rhs = self.var_location(instr, 1, op)?;

        if matches!(relation, "eq" | "ne") {
            self.words.push(encode_xor(rd, lhs.low(), rhs.low()));
            self.copy_or_extend_high(SCRATCH_REGISTER, lhs, signed);
            self.copy_or_extend_high(COMPARISON_HIGH_REGISTER, rhs, signed);
            self.words.push(encode_xor(
                SCRATCH_REGISTER,
                SCRATCH_REGISTER,
                COMPARISON_HIGH_REGISTER,
            ));
            self.words.push(encode_or(rd, rd, SCRATCH_REGISTER));
            self.words.push(match relation {
                "eq" => riscv_encoder::encode_sltiu(rd, rd, 1),
                "ne" => encode_sltu(rd, X0_ZERO, rd),
                _ => unreachable!(),
            });
            return Ok(());
        }

        let different_label = self.internal_label("different");
        let end_label = self.internal_label("end");
        self.copy_or_extend_high(SCRATCH_REGISTER, lhs, signed);
        self.copy_or_extend_high(COMPARISON_HIGH_REGISTER, rhs, signed);
        self.words.push(encode_xor(
            rd,
            SCRATCH_REGISTER,
            COMPARISON_HIGH_REGISTER,
        ));
        self.record_named_branch(
            different_label.clone(),
            BranchKind::NeZero {
                rs1: rd,
            },
        );

        self.emit_compare_words(rd, lhs.low(), rhs.low(), relation, false);
        self.record_named_branch(end_label.clone(), BranchKind::Jump);
        self.mark_label(different_label);
        self.emit_compare_words(
            rd,
            SCRATCH_REGISTER,
            COMPARISON_HIGH_REGISTER,
            relation,
            signed,
        );
        self.mark_label(end_label);
        Ok(())
    }

    fn emit_compare_words(&mut self, rd: u32, lhs: u32, rhs: u32, relation: &str, signed: bool) {
        let less = |lhs, rhs| {
            if signed {
                encode_slt(rd, lhs, rhs)
            } else {
                encode_sltu(rd, lhs, rhs)
            }
        };
        match relation {
            "lt" => self.words.push(less(lhs, rhs)),
            "gt" => self.words.push(less(rhs, lhs)),
            "le" => {
                self.words.push(less(rhs, lhs));
                self.words.push(encode_xori(rd, rd, 1));
            }
            "ge" => {
                self.words.push(less(lhs, rhs));
                self.words.push(encode_xori(rd, rd, 1));
            }
            _ => unreachable!("equality uses the non-branching pair path"),
        }
    }

    fn copy_or_extend_high(&mut self, dest: u32, location: ValueLocation, signed: bool) {
        match location {
            ValueLocation::Pair { hi, .. } => self.words.push(encode_addi(dest, hi, 0)),
            ValueLocation::Word(lo) if signed => self.words.push(encode_srai(dest, lo, 31)),
            ValueLocation::Word(_) => self.words.push(encode_addi(dest, X0_ZERO, 0)),
        }
    }

    fn global_slot(&self, instr: &CIRInstr, op: &str) -> Result<GlobalSlot, BackendError> {
        let Some(layout) = &self.global_layout else {
            return Err(BackendError::UnsupportedOp(format!(
                "{op} (module linking required)"
            )));
        };
        let Some(CIROperand::Var(name)) = instr.srcs.first() else {
            return Err(BackendError::InvalidOperand(format!(
                "{op} srcs[0] must be Var(global_name)"
            )));
        };
        let slot = layout
            .slots
            .get(name)
            .cloned()
            .ok_or_else(|| BackendError::InvalidOperand(format!(
                "{op}: global {name:?} has no allocated storage"
            )))?;
        if slot.ty != instr.ty {
            return Err(BackendError::InvalidOperand(format!(
                "{op}: global {name:?} has storage type {:?}, not {:?}",
                slot.ty, instr.ty
            )));
        }
        Ok(slot)
    }

    fn byte_allocation(&self, instr: &CIRInstr) -> Result<Option<ByteAllocation>, BackendError> {
        let Some(layout) = &self.allocation_layout else {
            return Err(BackendError::UnsupportedOp(
                "alloc_bytes (module linking required)".to_owned(),
            ));
        };
        let destination = instr.dest.as_ref().ok_or_else(|| {
            BackendError::InvalidOperand("alloc_bytes requires a dest".to_owned())
        })?;
        Ok(layout
            .slots
            .get(&(self.function_name.clone(), destination.clone()))
            .cloned())
    }

    fn dynamic_byte_allocation(
        &self,
        instr: &CIRInstr,
        op: &str,
    ) -> Result<DynamicByteAllocation, BackendError> {
        let Some(layout) = &self.allocation_layout else {
            return Err(BackendError::UnsupportedOp(format!(
                "{op} (module linking required)"
            )));
        };
        let destination = instr.dest.as_ref().ok_or_else(|| {
            BackendError::InvalidOperand(format!("{op} requires a dest"))
        })?;
        layout
            .dynamic_slots
            .get(&(self.function_name.clone(), destination.clone()))
            .cloned()
            .ok_or_else(|| {
                BackendError::InvalidOperand(format!(
                    "{op}: destination {destination:?} has no dynamic allocation"
                ))
            })
    }

    fn data_image(&self, instr: &CIRInstr) -> Result<DataImage, BackendError> {
        let Some(layout) = &self.allocation_layout else {
            return Err(BackendError::UnsupportedOp(
                "str_const (module linking required)".to_owned(),
            ));
        };
        let Some(CIROperand::Var(literal)) = instr.srcs.first() else {
            return Err(BackendError::InvalidOperand(
                "str_const srcs[0] must be Var(literal)".to_owned(),
            ));
        };
        layout.images.get(literal).cloned().ok_or_else(|| {
            BackendError::InvalidOperand(format!("str_const literal {literal:?} has no data image"))
        })
    }

    fn heap_cursor_offset(&self) -> Result<usize, BackendError> {
        self.allocation_layout
            .as_ref()
            .and_then(|layout| layout.heap_cursor_offset)
            .ok_or_else(|| BackendError::InvalidOperand("dynamic alloc_bytes has no heap cursor".to_owned()))
    }

    fn guard_byte_access(
        &mut self,
        base: ValueLocation,
        offset: ValueLocation,
        op: &str,
    ) -> Result<(), BackendError> {
        let ValueLocation::Pair { hi: length, .. } = base else {
            return Err(BackendError::InvalidOperand(format!(
                "{op} base must be an alloc_bytes descriptor"
            )));
        };
        self.guard_high_word_is_zero(offset);
        self.words.push(encode_sltu(
            SCRATCH_REGISTER,
            offset.low(),
            length,
        ));
        let in_bounds = self.internal_label("byte_in_bounds");
        self.record_named_branch(
            in_bounds.clone(),
            BranchKind::NeZero {
                rs1: SCRATCH_REGISTER,
            },
        );
        self.emit_memory_exit();
        self.mark_label(in_bounds);
        Ok(())
    }

    fn guard_high_word_is_zero(&mut self, value: ValueLocation) {
        let ValueLocation::Pair { hi, .. } = value else {
            return;
        };
        let low_word_only = self.internal_label("byte_offset_low_word");
        self.record_named_branch(low_word_only.clone(), BranchKind::EqZero { rs1: hi });
        self.emit_memory_exit();
        self.mark_label(low_word_only);
    }

    fn emit_memory_exit(&mut self) {
        self.load_constant(A0, MEMORY_BOUNDS_EXIT_CODE as u32);
        self.load_constant(HOST_ECALL_SERVICE_REGISTER as u32, HOST_ECALL_EXIT);
        self.words.push(encode_ecall());
    }

    fn reserve_global_address(&mut self, slot_offset: usize) {
        self.reserve_data_address(slot_offset);
    }

    fn reserve_data_address(&mut self, slot_offset: usize) {
        let word_index = self.words.len();
        // Keep this pair fixed-width so module-data placement can be resolved
        // after every function has been lowered.
        self.words.extend([0, 0]);
        self.pending_globals.push(PendingGlobal {
            word_index,
            slot_offset,
        });
    }

    fn add_or_extend_high(&mut self, dest: u32, location: ValueLocation, signed: bool) {
        match location {
            ValueLocation::Pair { hi, .. } => self.words.push(encode_add(dest, dest, hi)),
            ValueLocation::Word(lo) if signed => {
                self.words.push(encode_srai(SCRATCH_REGISTER, lo, 31));
                self.words.push(encode_add(dest, dest, SCRATCH_REGISTER));
            }
            ValueLocation::Word(_) => {}
        }
    }

    fn sub_or_extend_high(&mut self, dest: u32, location: ValueLocation, signed: bool) {
        match location {
            ValueLocation::Pair { hi, .. } => self.words.push(encode_sub(dest, dest, hi)),
            ValueLocation::Word(lo) if signed => {
                self.words.push(encode_srai(SCRATCH_REGISTER, lo, 31));
                self.words.push(encode_sub(dest, dest, SCRATCH_REGISTER));
            }
            ValueLocation::Word(_) => {}
        }
    }

    fn load_constant(&mut self, rd: u32, value: u32) {
        let value = value as i32;
        if (-2048..=2047).contains(&value) {
            self.words.push(encode_addi(rd, X0_ZERO, value));
            return;
        }
        let upper = ((value as i64 + 0x800) >> 12) as i32;
        let lower = value as i64 - ((upper as i64) << 12);
        self.words.push(encode_lui(rd, upper as u32));
        if lower != 0 {
            self.words.push(encode_addi(rd, rd, lower as i32));
        }
    }

    fn load_constant_fixed_at(&mut self, word_index: usize, rd: u32, value: i32) {
        let upper = ((value as i64 + 0x800) >> 12) as i32;
        let lower = value as i64 - ((upper as i64) << 12);
        self.words[word_index] = encode_lui(rd, upper as u32);
        self.words[word_index + 1] = encode_addi(rd, rd, lower as i32);
    }

    fn mask_unsigned(&mut self, rd: u32, ty: &str) {
        let mask = match ty {
            "u4" => Some(0x0f),
            "u8" => Some(0xff),
            "u16" => None,
            _ => None,
        };
        if let Some(mask) = mask {
            self.words.push(encode_andi(rd, rd, mask));
        }
        if ty == "u16" {
            self.load_constant(SCRATCH_REGISTER, 0xffff);
            self.words.push(encode_and(rd, rd, SCRATCH_REGISTER));
        }
    }

    fn require_scalar_type(&self, ty: &str, op: &str) -> Result<(), BackendError> {
        if is_rv32_value_type(ty) {
            Ok(())
        } else {
            Err(unsupported_type_error(ty, &format!("op {op:?}")))
        }
    }

    fn require_operation_type(&self, ty: &str, op: &str) -> Result<(), BackendError> {
        if is_rv32_operation_type(ty) {
            Ok(())
        } else {
            Err(unsupported_type_error(ty, &format!("op {op:?}")))
        }
    }
}

/// The variables some instruction of the function reads.
fn read_variables(cir: &[CIRInstr]) -> HashSet<String> {
    cir.iter()
        .flat_map(|instr| {
            instr
                .srcs
                .iter()
                .enumerate()
                .filter(|(index, _)| is_value_source(instr, *index))
                .filter_map(|(_, operand)| operand.as_var().map(str::to_owned))
        })
        .collect()
}

fn abi_word_count(ty: &str) -> usize {
    usize::from(is_pair_type(ty)) + 1
}

fn max_host_argument_words(cir: &[CIRInstr]) -> usize {
    cir.iter()
        .filter_map(|instr| match instr.op.as_str() {
            "int_to_real" | "real_to_int_trunc" | "real_to_int_floor" => Some(2),
            "call_builtin"
                if instr.srcs.first().and_then(CIROperand::as_var) == Some("print_f64") =>
            {
                Some(2)
            }
            op if op.ends_with("_f64")
                && (op.starts_with("add_")
                    || op.starts_with("sub_")
                    || op.starts_with("mul_")
                    || op.starts_with("div_")
                    || op.starts_with("cmp_")) => Some(4),
            _ => None,
        })
        .max()
        .unwrap_or_default()
}

fn align_data_word(offset: usize) -> Result<usize, BackendError> {
    offset
        .checked_add(3)
        .map(|aligned| aligned & !3)
        .ok_or(BackendError::ImmediateOutOfRange(i64::MAX))
}

fn is_value_source(instr: &CIRInstr, index: usize) -> bool {
    match instr.op.as_str() {
        "label" | "jmp" | "str_const" => false,
        "call" | "call_builtin" => index != 0,
        "global_load" => false,
        "global_store" => index == 1,
        "alloc_bytes" => index == 0,
        "load_byte" => index < 2,
        "store_byte" => index < 3,
        "jmp_if_false" | "br_false_bool" | "jmp_if_true" | "br_true_bool" => index == 0,
        _ => true,
    }
}

fn comparison_parts(op: &str) -> Option<(&str, &str)> {
    let rest = op.strip_prefix("cmp_")?;
    for relation in ["eq", "ne", "lt", "le", "gt", "ge"] {
        if let Some(ty) = rest.strip_prefix(&format!("{relation}_")) {
            return Some((relation, ty));
        }
    }
    None
}

/// Is a CIR type suffix compared, divided, shifted and widened as a
/// **signed** integer?
///
/// `i*` types are signed and `u*` types unsigned, as the names say.  `bool`
/// is signed too.  A comparison's suffix is its *result* type when the
/// frontend gave one (`aot-core`'s `spec_type` prefers the type hint), and
/// Twig types every `(< a b)` / `string<?` result `bool` over signed
/// operands — `string<?` compares `str_cmp`'s -1 / 0 / 1 against 0.  With
/// `bool` unsigned, `cmp_lt_bool -1, 0` became `sltu` and returned 0, so
/// `(< -5 0)` and `(string<? "a" "b")` were `#f` (#18453; the x86-64 and
/// AArch64 backends had the same rule and the same fix).  A genuine 0 / 1
/// boolean compares and sign-extends identically either way.
///
/// | suffix          | signed? | `cmp_lt -1, 0` |
/// |-----------------|---------|----------------|
/// | `i8` … `i64`    | yes     | 1 (`slt`)      |
/// | `bool`          | yes     | 1 (`slt`)      |
/// | `u4` … `u64`    | no      | 0 (`sltu`)     |
fn is_signed(ty: &str) -> bool {
    ty.starts_with('i') || ty == "bool"
}

/// Is `ty` a floating-point CIR scalar type?
///
/// `aot-core`'s inference spells every literal `Float` as `"f64"` and its
/// type lattice also knows `"f32"`, so those are the two names that can reach
/// a backend today; the wider IEEE-754 names are listed for the day the
/// lattice grows them.
///
/// # Why this deserves its own error
///
/// RV32I is the RISC-V **base integer** ISA.  Its entire architectural state
/// is 32 general-purpose *integer* registers — there is no `f0`..`f31` bank,
/// no `fadd.d`, no way to even name a double.  Floating point is a separate,
/// optional standard extension: `F` (single precision, adds RV32F) and `D`
/// (double precision, adds RV32D). `f64` is therefore represented as an
/// integer pair and only the host-backed operations explicitly lowered here
/// can execute on RV32I; other float forms still need more soft-float work or
/// a different target. Saying that plainly beats a generic "unsupported type".
fn is_floating_point_type(ty: &str) -> bool {
    matches!(ty, "f16" | "f32" | "f64" | "f128")
}

/// Build the right "this type does not fit RV32I" error for `ty`.
///
/// Floats get the specific [`BackendError::UnsupportedFloat`] refusal (the
/// fix is retarget-or-add-soft-float support); everything else stays the generic
/// [`BackendError::UnsupportedType`] (the fix is "implement the lowering").
fn unsupported_type_error(ty: &str, site: &str) -> BackendError {
    if is_floating_point_type(ty) {
        BackendError::UnsupportedFloat {
            site: site.to_owned(),
            ty: ty.to_owned(),
        }
    } else {
        BackendError::UnsupportedType(ty.to_owned())
    }
}

fn is_rv32_value_type(ty: &str) -> bool {
    matches!(
        ty,
        "u4" | "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" | "bool" | "str" | "f64"
    )
}

/// Values represented in RV32I integer registers as low/high 32-bit pairs.
///
/// `f64` joins the existing wide integer and string ABI here. Its raw bits stay
/// opaque except at simulator host soft-float service boundaries.
fn is_pair_type(ty: &str) -> bool {
    matches!(ty, "i64" | "u64" | "str" | "f64")
}

fn is_rv32_operation_type(ty: &str) -> bool {
    matches!(
        ty,
        "u4" | "u8" | "u16" | "u32" | "i8" | "i16" | "i32" | "bool"
    )
}

fn literal_word(operand: Option<&CIROperand>, ty: &str) -> Result<u32, BackendError> {
    match operand {
        Some(CIROperand::Int(value)) if ty.starts_with('u') => {
            if *value < 0 {
                Ok(
                    i32::try_from(*value).map_err(|_| BackendError::ImmediateOutOfRange(*value))?
                        as u32,
                )
            } else {
                u32::try_from(*value).map_err(|_| BackendError::ImmediateOutOfRange(*value))
            }
        }
        Some(CIROperand::Int(value)) => Ok(i32::try_from(*value)
            .map_err(|_| BackendError::ImmediateOutOfRange(*value))?
            as u32),
        Some(CIROperand::Bool(value)) => Ok(u32::from(*value)),
        _ => Err(BackendError::InvalidOperand(
            "const_* srcs[0] must be Int or Bool".to_owned(),
        )),
    }
}

fn wide_literal_fits_word(operand: Option<&CIROperand>, ty: &str) -> Result<bool, BackendError> {
    let value = match operand {
        Some(CIROperand::Int(value)) => *value,
        _ => {
            return Err(BackendError::InvalidOperand(
                "const_* srcs[0] must be Int".to_owned(),
            ))
        }
    };
    Ok(match ty {
        "i64" => i32::try_from(value).is_ok(),
        "u64" => u32::try_from(value).is_ok(),
        _ => false,
    })
}

fn wide_literal_words(operand: Option<&CIROperand>) -> Result<(u32, u32), BackendError> {
    let value = match operand {
        Some(CIROperand::Int(value)) => *value as u64,
        _ => {
            return Err(BackendError::InvalidOperand(
                "const_i64/const_u64 srcs[0] must be Int".to_owned(),
            ))
        }
    };
    Ok((value as u32, (value >> 32) as u32))
}

fn value_to_rv32(value: &Value) -> Result<u32, BackendError> {
    match value {
        Value::Int(value) => Ok(i32::try_from(*value)
            .map_err(|_| BackendError::ImmediateOutOfRange(*value))?
            as u32),
        Value::Bool(value) => Ok(u32::from(*value)),
        _ => Err(BackendError::InvalidOperand(
            "RV32I runner accepts only integer and boolean arguments".to_owned(),
        )),
    }
}

impl Backend for Riscv32Backend {
    fn name(&self) -> &str {
        "riscv32"
    }

    fn compile(&self, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        compile(
            &FunctionContext {
                name: "<anonymous>",
                params: &[],
                return_type: "void",
            },
            ir,
        )
        .ok()
    }

    fn compile_function(&self, ctx: &FunctionContext<'_>, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        compile(ctx, ir).ok()
    }

    fn run(&self, binary: &[u8], args: &[Value]) -> Value {
        run_binary(binary, args)
            .map(|result| Value::Int(result.return_value as i64))
            .unwrap_or(Value::Null)
    }
}

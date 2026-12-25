//! Run an `IIRModule` through `aarch64-backend` on `aarch64-simulator`.
//!
//! ```text
//!   IIRModule ─► aot_core infer + specialise ─► CIR
//!             ─► aarch64-backend (one buffer per function)
//!             ─► link: concatenate, patch BL and ADRP/ADD
//!             ─► aarch64-simulator, native profile ─► Outcome
//! ```
//!
//! ## Memory map (the simulator's 64 KiB)
//!
//! | range | holds |
//! |---|---|
//! | `0x0000..` | linked code |
//! | `0x8000..0x8800` | the module's global slots |
//! | `0x9000..0xC000` | a bump-allocated heap for `__twig_alloc*` |
//! | `..0xF000` | the stack, growing down |
//! | `0xFF00..` | host stubs (never fetched from) |
//!
//! ## What the host checks
//!
//! The host is a test double for the C runtime, and it is strict: an unknown
//! external symbol is refused before anything runs; SP must be 16-byte aligned
//! at every call (AAPCS64); the caller-saved registers are filled with garbage
//! after a returning call, so code that relies on one surviving fails; and the
//! entry function must give back SP and X19..X29 unchanged.

use std::collections::HashMap;

use aarch64_backend::compile_with_globals;
use aarch64_simulator::{AArch64Error, AArch64Simulator, HostCalls, HostControl};
use aot_core::infer::infer_types;
use aot_core::specialise::aot_specialise;
use interpreter_ir::exception_kind::trap_kind_name;
use interpreter_ir::IIRModule;
use jit_core::backend::FunctionContext;

const GLOBALS: u64 = 0x8000;
const HEAP: u64 = 0x9000;
const HEAP_END: u64 = 0xC000;
const STACK_TOP: u64 = 0xF000;
const STUBS: u64 = 0xFF00;
/// The entry function's return address.
const EXIT: u64 = 0xFFF0;
const MAX_STEPS: usize = 20_000;

/// The runtime symbols the host models. Anything else is refused at link time.
const RUNTIME: &[&str] = &[
    "__twig_trap",
    "__twig_print_i64",
    "__twig_putchar",
    "__twig_write_i64",
    "__twig_alloc_bytes",
    "__twig_alloc_ref_array_bytes",
    "__twig_gc_alloc",
    "__twig_gc_alloc_pair",
    "__twig_gc_write_barrier",
    "__twig_gc_safepoint",
];

/// How a simulated program ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The entry function returned this value in X0.
    Returned(i64),
    /// It called `__twig_trap` with this kind.
    Trapped(String),
    /// It executed `UDF #imm` (the back end's inline checks).
    Udf(u16),
}

#[derive(Debug)]
pub struct Run {
    pub outcome: Outcome,
    pub stdout: String,
}

/// Why a module could not be run. Never a silent skip.
#[derive(Debug)]
#[allow(dead_code)] // the fields are read through `Debug`
pub enum SimError {
    Compile(String),
    Link(String),
    Execute(AArch64Error),
    /// The entry function changed SP or a callee-saved register.
    Abi(String),
}

/// A linked module.
pub struct Image {
    pub code: Vec<u8>,
    entry: u64,
    /// Stub `i` stands for `externs[i]`.
    externs: Vec<String>,
}

/// Compile and link every function of `module`.
pub fn link(module: &IIRModule) -> Result<Image, SimError> {
    let mut global_slots = HashMap::new();
    for instr in module.functions.iter().flat_map(|f| &f.instructions) {
        if matches!(instr.op.as_str(), "global_load" | "global_store") {
            let name = match instr.srcs.first() {
                Some(interpreter_ir::Operand::Str(s) | interpreter_ir::Operand::Var(s)) => s,
                other => return Err(SimError::Compile(format!("global name: {other:?}"))),
            };
            let next = global_slots.len();
            global_slots.entry(name.clone()).or_insert(next);
        }
    }

    let mut code: Vec<u32> = Vec::new();
    let mut offsets = HashMap::new();
    let mut calls = Vec::new();
    let mut globals = Vec::new();
    for function in &module.functions {
        let inferred = infer_types(function);
        let cir = aot_specialise(function, Some(&inferred));
        let ctx = FunctionContext {
            name: &function.name,
            params: &function.params,
            return_type: &function.return_type,
        };
        let (bytes, relocs, global_relocs) =
            compile_with_globals(&ctx, &cir, &global_slots).map_err(SimError::Compile)?;
        let base = code.len();
        offsets.insert(function.name.clone(), base);
        calls.extend(relocs.into_iter().map(|r| (base + r.word_idx, r.symbol)));
        globals.extend(
            global_relocs
                .iter()
                .map(|g| (base + g.adrp_word, base + g.add_word)),
        );
        code.extend(
            bytes
                .chunks(4)
                .map(|w| u32::from_le_bytes(w.try_into().unwrap())),
        );
    }

    let mut externs: Vec<String> = Vec::new();
    for (at, symbol) in calls {
        let target = match offsets.get(&symbol) {
            Some(word) => *word as i64 * 4,
            None if RUNTIME.contains(&symbol.as_str()) => {
                let index = externs
                    .iter()
                    .position(|s| *s == symbol)
                    .unwrap_or_else(|| {
                        externs.push(symbol.clone());
                        externs.len() - 1
                    });
                (STUBS + 8 * index as u64) as i64
            }
            None => return Err(SimError::Link(format!("unknown symbol {symbol}"))),
        };
        let words = (target - at as i64 * 4) / 4;
        code[at] = 0x9400_0000 | (words as u32 & 0x03FF_FFFF);
    }
    for (adrp, add) in globals {
        // ADRP imm = target page - PC page; ADD imm = offset within the page.
        let pages = (GLOBALS >> 12) - ((adrp as u64 * 4) >> 12);
        let (lo, hi) = ((pages & 3) as u32, (pages >> 2) as u32);
        code[adrp] |= (lo << 29) | (hi << 5);
        code[add] |= ((GLOBALS & 0xFFF) as u32) << 10;
    }

    let entry = module.entry_point.as_deref().unwrap_or("main");
    let entry = offsets
        .get(entry)
        .map(|word| *word as u64 * 4)
        .ok_or_else(|| SimError::Link(format!("no entry function {entry}")))?;
    let code: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    if code.len() as u64 > GLOBALS {
        return Err(SimError::Link(format!(
            "{} code bytes do not fit",
            code.len()
        )));
    }
    Ok(Image {
        code,
        entry,
        externs,
    })
}

/// The C runtime's stand-in.
struct Runtime {
    externs: Vec<String>,
    heap: u64,
    stdout: String,
    trap: Option<String>,
}

impl Runtime {
    fn alloc(&mut self, bytes: u64) -> Result<u64, String> {
        let at = self.heap;
        let end = bytes
            .checked_next_multiple_of(16)
            .and_then(|n| at.checked_add(n.max(16)))
            .filter(|end| *end <= HEAP_END)
            .ok_or("out of heap")?;
        self.heap = end;
        Ok(at)
    }
}

impl HostCalls for Runtime {
    fn is_stub(&self, address: u64) -> bool {
        address == EXIT
            || (address >= STUBS
                && (address - STUBS).is_multiple_of(8)
                && ((address - STUBS) / 8) < self.externs.len() as u64)
    }

    fn call(&mut self, address: u64, cpu: &mut AArch64Simulator) -> Result<HostControl, String> {
        if address == EXIT {
            return Ok(HostControl::Stop);
        }
        if !cpu.stack_pointer().is_multiple_of(16) {
            return Err(format!("SP {:#x} unaligned at a call", cpu.stack_pointer()));
        }
        let x0 = cpu.read_register(0).map_err(|e| e.to_string())?;
        let symbol = self.externs[((address - STUBS) / 8) as usize].clone();
        let result = match symbol.as_str() {
            "__twig_trap" => {
                let kind = trap_kind_name(x0 as u32).ok_or(format!("unknown trap id {x0}"))?;
                self.trap = Some(kind.to_string());
                return Ok(HostControl::Stop);
            }
            "__twig_print_i64" => {
                self.stdout += &format!("{}\n", x0 as i64);
                None
            }
            "__twig_write_i64" => {
                self.stdout += &(x0 as i64).to_string();
                None
            }
            "__twig_putchar" => {
                self.stdout.push(char::from(x0 as u8));
                None
            }
            "__twig_alloc_bytes" | "__twig_alloc_ref_array_bytes" | "__twig_gc_alloc" => {
                Some(self.alloc(x0)?)
            }
            "__twig_gc_alloc_pair" => Some(self.alloc(16)?),
            "__twig_gc_write_barrier" | "__twig_gc_safepoint" => None,
            other => return Err(format!("unmodelled symbol {other}")),
        };
        // AAPCS64: X0..X17 do not survive a call.
        for register in 0..18 {
            cpu.write_register(register, 0xDEAD_BEEF_0000_0000 | register as u64)
                .map_err(|e| e.to_string())?;
        }
        if let Some(value) = result {
            cpu.write_register(0, value).map_err(|e| e.to_string())?;
        }
        Ok(HostControl::Return)
    }
}

/// Link `module`, run its entry function and report how it ended.
pub fn run(module: &IIRModule) -> Result<Run, SimError> {
    let image = link(module)?;
    let mut cpu = AArch64Simulator::native();
    cpu.load_checked(&image.code).map_err(SimError::Execute)?;
    let mut state = cpu.get_state();
    state.pc = image.entry;
    state.sp = STACK_TOP;
    state.registers[30] = EXIT;
    for (register, value) in state.registers.iter_mut().enumerate().take(30).skip(19) {
        *value = 0x5AFE_0000 + register as u64;
    }
    cpu.restore(&state).map_err(SimError::Execute)?;

    let mut host = Runtime {
        externs: image.externs,
        heap: HEAP,
        stdout: String::new(),
        trap: None,
    };
    let outcome = match cpu.run_hosted(MAX_STEPS, &mut host) {
        Ok(_) => match host.trap.take() {
            Some(kind) => Outcome::Trapped(kind),
            None => {
                let end = cpu.get_state();
                if end.sp != STACK_TOP || end.registers[19..30] != state.registers[19..30] {
                    return Err(SimError::Abi(
                        "SP or a callee-saved register changed".into(),
                    ));
                }
                Outcome::Returned(end.registers[0] as i64)
            }
        },
        Err(AArch64Error::PermanentlyUndefined { imm, .. }) => Outcome::Udf(imm),
        Err(error) => return Err(SimError::Execute(error)),
    };
    Ok(Run {
        outcome,
        stdout: host.stdout,
    })
}

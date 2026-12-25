//! `alloc_array` never turns a bad element count into a small block (#22993),
//! proved by **running** the emitted AArch64 code on any host.
//!
//! The block is `8 + count * 8` bytes, and `count = 2^61` wraps that to 8 while
//! the header records 2^61 elements. So the lowering must refuse a count before
//! multiplying it: negative is `Trap.Bounds`, too large is the heap limit
//! (LANG83 amendment A2). `lang-aot/tests/array_alloc_bounds.rs` is the
//! end-to-end twin; it runs natively on the macOS arm64 leg.
//!
//! ## What the harness supplies
//!
//! | Need | Supplied by |
//! |------|-------------|
//! | big-endian instruction transport | each emitted word is byte-swapped on load |
//! | `STP x29, x30, [sp, #-n]!` / `LDP …, [sp], #n` (not in the subset) | executed here |
//! | 64-bit `ADD` / `SUB` immediate, with register 31 meaning SP (not in the subset) | executed here |
//! | the allocator (`BL __twig_alloc_*`) | a fake that records the size asked for |
//! | `BL __twig_trap`, `BL __twig_heap_limit_exceeded` | the relocation site ends the run |

use aarch64_backend::compile_with_relocs;
use aarch64_simulator::{AArch64Simulator, AArch64State};
use jit_core::backend::FunctionContext;
use jit_core::cir::{CIRInstr, CIROperand};

const BLOCK: usize = 0x8000;
/// The fake allocator refuses (returns null) above this many bytes.
const HEAP: u64 = 4096;
const STACK_TOP: u64 = 0xF000;
/// Stable id of `Trap.Bounds` (`interpreter_ir::exception_kind`).
const TRAP_BOUNDS: u64 = 1;

#[derive(Debug, PartialEq)]
enum Outcome {
    /// Returned normally, with the length word the block header holds.
    Returned { len: u64 },
    /// Called `__twig_trap(kind)`.
    Trapped(u64),
    /// Called `__twig_heap_limit_exceeded()`.
    HeapLimit,
}

fn instr(op: &str, dest: Option<&str>, srcs: &[&str], ty: &str) -> CIRInstr {
    CIRInstr {
        op: op.into(),
        dest: dest.map(Into::into),
        srcs: srcs.iter().map(|s| CIROperand::Var((*s).into())).collect(),
        ty: ty.into(),
        deopt_to: None,
    }
}

/// Run `f(n) { a = <op> n; return a }`. Returns how it ended and every size the
/// allocator was asked for.
fn run(op: &str, count: i64) -> (Outcome, Vec<u64>) {
    let params = vec![("n".to_string(), "i64".to_string())];
    let ctx = FunctionContext { name: "f", params: &params, return_type: "i64" };
    let body = [instr(op, Some("a"), &["n"], "any"), instr("ret_i64", None, &["a"], "i64")];
    let (code, relocs) = compile_with_relocs(&ctx, &body).expect("compile");

    // The code, then an all-zero word: the simulator's halt, used as the
    // return address.
    let mut image: Vec<u8> = code
        .chunks(4)
        .flat_map(|w| u32::from_le_bytes(w.try_into().unwrap()).to_be_bytes())
        .collect();
    let halt_at = image.len() as u64;
    image.extend([0; 4]);

    let mut cpu = AArch64Simulator::new();
    cpu.load_at_checked(&image, 0).expect("load");
    let mut state = cpu.get_state();
    state.registers[0] = count as u64;
    state.registers[30] = halt_at;
    state.sp = STACK_TOP;
    cpu.restore(&state).expect("restore");

    let mut asked = Vec::new();
    for _ in 0..1_000 {
        let mut state = cpu.get_state();
        if state.halted {
            assert_eq!(state.registers[0], BLOCK as u64, "the handle is the block");
            let header = state.memory[BLOCK..BLOCK + 8].try_into().unwrap();
            return (Outcome::Returned { len: u64::from_be_bytes(header) }, asked);
        }
        let pc = state.pc as usize;
        if let Some(call) = relocs.iter().find(|r| r.word_idx * 4 == pc) {
            match call.symbol.as_str() {
                "__twig_trap" => return (Outcome::Trapped(state.registers[0]), asked),
                "__twig_heap_limit_exceeded" => return (Outcome::HeapLimit, asked),
                "__twig_alloc_bytes" | "__twig_alloc_ref_array_bytes" => {
                    let size = state.registers[0];
                    asked.push(size);
                    // A call clobbers the caller-saved registers.
                    for register in state.registers.iter_mut().take(18).skip(1) {
                        *register = 0xDEAD_DEAD;
                    }
                    state.registers[0] = if size <= HEAP { BLOCK as u64 } else { 0 };
                    state.pc += 4;
                    cpu.restore(&state).expect("restore");
                }
                other => panic!("unexpected call to {other}"),
            }
            continue;
        }
        let word = u32::from_be_bytes(state.memory[pc..pc + 4].try_into().unwrap());
        if pair(&mut state, word) || add_sub_immediate(&mut state, word) {
            state.pc += 4;
            cpu.restore(&state).expect("restore");
        } else {
            cpu.step_checked().unwrap_or_else(|e| panic!("word {word:08X} at {pc:#x}: {e}"));
        }
    }
    panic!("did not finish");
}

/// The 64-bit pre-indexed `STP` and post-indexed `LDP` of the prologue and
/// epilogue. Returns `false` for any other instruction.
fn pair(state: &mut AArch64State, word: u32) -> bool {
    let load = match word & 0xFFC0_0000 {
        0xA980_0000 => false, // STP, pre-index
        0xA8C0_0000 => true,  // LDP, post-index
        _ => return false,
    };
    let imm = i64::from((((word >> 15) & 0x7F) as i32) << 25 >> 25) * 8;
    let (rt, rn, rt2) = (word as usize & 31, (word >> 5) & 31, (word >> 10) as usize & 31);
    assert_eq!(rn, 31, "the pair ops frame against SP");
    let at = if load { state.sp } else { state.sp.wrapping_add_signed(imm) } as usize;
    for (k, reg) in [rt, rt2].into_iter().enumerate() {
        let slot = at + 8 * k..at + 8 * k + 8;
        if load {
            state.registers[reg] = u64::from_be_bytes(state.memory[slot].try_into().unwrap());
        } else {
            state.memory[slot].copy_from_slice(&state.registers[reg].to_be_bytes());
        }
    }
    state.sp = state.sp.wrapping_add_signed(imm);
    true
}

/// `ADD Xd|SP, Xn|SP, #imm12` and `SUB …`, unshifted: the frame-pointer set-up
/// and the `SUB` that reaches the size word. Returns `false` otherwise.
fn add_sub_immediate(state: &mut AArch64State, word: u32) -> bool {
    let subtract = match word & 0xFFC0_0000 {
        0x9100_0000 => false,
        0xD100_0000 => true,
        _ => return false,
    };
    let imm = u64::from((word >> 10) & 0xFFF);
    let (rd, rn) = (word as usize & 31, (word >> 5) as usize & 31);
    let left = if rn == 31 { state.sp } else { state.registers[rn] };
    let value = if subtract { left.wrapping_sub(imm) } else { left.wrapping_add(imm) };
    if rd == 31 {
        state.sp = value;
    } else {
        state.registers[rd] = value;
    }
    true
}

const OPS: [&str; 2] = ["alloc_array", "alloc_ref_array"];

/// The largest count whose `8 + count * 8` still fits in an `i64`.
const LARGEST: i64 = (i64::MAX - 8) / 8;

#[test]
fn a_negative_count_traps_bounds_without_allocating() {
    for op in OPS {
        for count in [-1, -2, i64::MIN, i64::MIN + 1] {
            let (outcome, asked) = run(op, count);
            assert_eq!((outcome, asked), (Outcome::Trapped(TRAP_BOUNDS), vec![]), "{op} {count}");
        }
    }
}

#[test]
fn a_count_whose_size_would_wrap_never_reaches_the_allocator() {
    for op in OPS {
        for count in [LARGEST + 1, 1 << 60, 1 << 61, (1 << 61) + 1, i64::MAX] {
            let (outcome, asked) = run(op, count);
            assert_eq!((outcome, asked), (Outcome::HeapLimit, vec![]), "{op} {count}");
        }
    }
}

/// A size that does not wrap is the allocator's decision: its null result must
/// not be written through.
#[test]
fn a_refused_allocation_is_the_heap_limit() {
    for op in OPS {
        for count in [1 << 50, LARGEST] {
            let (outcome, asked) = run(op, count);
            let size = 8 + count as u64 * 8;
            assert_eq!((outcome, asked), (Outcome::HeapLimit, vec![size]), "{op} {count}");
        }
    }
}

#[test]
fn an_ordinary_count_allocates_header_plus_elements() {
    for op in OPS {
        for count in [0, 1, 100] {
            let (outcome, asked) = run(op, count);
            let size = 8 + count as u64 * 8;
            assert_eq!((outcome, asked), (Outcome::Returned { len: count as u64 }, vec![size]));
        }
    }
}

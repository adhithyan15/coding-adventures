//! `load_byte` / `store_byte` stay inside their buffer (issue #22958), proved by
//! **running** the emitted AArch64 code on any host.
//!
//! The inline unit tests can only say which instructions were emitted. Here the
//! bytes are executed by the repository's `aarch64-simulator`, so the check's
//! behaviour is observed: which indices reach memory and which raise
//! `Trap.Bounds`. The same programs also run natively on the macOS arm64 leg
//! (`lang-aot/tests/byte_tape_bounds.rs`).
//!
//! ## What the harness supplies
//!
//! The simulator is a teaching subset, so four things are provided around it:
//!
//! | Need | Supplied by |
//! |------|-------------|
//! | big-endian instruction transport | each emitted word is byte-swapped on load |
//! | `STP x29, x30, [sp, #-n]!` / `LDP …, [sp], #n` (not in the subset) | executed here |
//! | 64-bit `ADD` / `SUB` immediate, with register 31 meaning SP (not in the subset) | executed here |
//! | `BL __twig_trap` (an external symbol) | the relocation site ends the run |
//!
//! The buffer is laid out as gc-core lays one out: the size word sits
//! `PAYLOAD_SIZE_BACK_OFFSET` bytes before the payload.

use aarch64_backend::compile_with_relocs;
use aarch64_simulator::{AArch64Simulator, AArch64State};
use jit_core::backend::FunctionContext;
use jit_core::cir::{CIRInstr, CIROperand};

const BUFFER: usize = 0x8000;
const LEN: usize = 16;
const STACK_TOP: u64 = 0xF000;
/// Stable id of `Trap.Bounds` (`interpreter_ir::exception_kind`).
const TRAP_BOUNDS: u64 = 1;

#[derive(Debug, PartialEq)]
enum Outcome {
    /// Returned normally with this value in X0; the memory is the final image.
    Returned(u64, Vec<u8>),
    /// Called `__twig_trap(kind)`; the memory is the image at the trap.
    Trapped(u64, Vec<u8>),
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

/// Run `f(buf, i, x)` where `f`'s body is `body`, with `buf` pointing at a
/// buffer of `LEN` bytes numbered `100..`, or null when `null` is set.
fn run(body: &[CIRInstr], index: i64, null: bool) -> Outcome {
    let params: Vec<(String, String)> =
        ["buf", "i", "x"].iter().map(|p| (p.to_string(), "i64".to_string())).collect();
    let ctx = FunctionContext { name: "f", params: &params, return_type: "i64" };
    let (code, relocs) = compile_with_relocs(&ctx, body).expect("compile");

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
    let size_at = BUFFER - gc_core::PAYLOAD_SIZE_BACK_OFFSET;
    state.memory[size_at..size_at + 8].copy_from_slice(&(LEN as u64).to_be_bytes());
    for k in 0..LEN {
        state.memory[BUFFER + k] = 100 + k as u8;
    }
    state.registers[0] = if null { 0 } else { BUFFER as u64 };
    state.registers[1] = index as u64;
    state.registers[2] = 65;
    state.registers[30] = halt_at;
    state.sp = STACK_TOP;
    cpu.restore(&state).expect("restore");

    for _ in 0..1_000 {
        let mut state = cpu.get_state();
        if state.halted {
            return Outcome::Returned(state.registers[0], state.memory);
        }
        let pc = state.pc as usize;
        if let Some(call) = relocs.iter().find(|r| r.word_idx * 4 == pc) {
            assert_eq!(call.symbol, "__twig_trap", "the only call these bodies make");
            return Outcome::Trapped(state.registers[0], state.memory);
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

fn load() -> Vec<CIRInstr> {
    vec![instr("load_byte", Some("v"), &["buf", "i"], "i64"), instr("ret_i64", None, &["v"], "i64")]
}

fn store() -> Vec<CIRInstr> {
    vec![instr("store_byte", None, &["buf", "i", "x"], "void"), instr("ret_i64", None, &["x"], "i64")]
}

const OUTSIDE: [i64; 6] = [-1, LEN as i64, LEN as i64 + 4096, -4096, i64::MIN, i64::MAX];

#[test]
fn load_byte_reads_only_inside_the_buffer() {
    for i in [0, LEN - 1] {
        match run(&load(), i as i64, false) {
            Outcome::Returned(v, _) => assert_eq!(v, 100 + i as u64, "index {i}"),
            other => panic!("index {i}: {other:?}"),
        }
    }
    for i in OUTSIDE {
        assert!(matches!(run(&load(), i, false), Outcome::Trapped(TRAP_BOUNDS, _)), "load at {i}");
    }
}

#[test]
fn store_byte_writes_only_inside_the_buffer() {
    let untouched: Vec<u8> = (0..LEN as u8).map(|k| 100 + k).collect();
    for i in [0, LEN - 1] {
        let Outcome::Returned(_, memory) = run(&store(), i as i64, false) else {
            panic!("store at {i} did not return");
        };
        assert_eq!(memory[BUFFER + i], 65);
    }
    for i in OUTSIDE {
        let Outcome::Trapped(TRAP_BOUNDS, memory) = run(&store(), i, false) else {
            panic!("store at {i} did not trap Trap.Bounds");
        };
        // A trapping store has no effect, inside the buffer or beside it.
        assert_eq!(&memory[BUFFER..BUFFER + LEN], &untouched[..], "store at {i}");
        for beside in [BUFFER - 1, BUFFER + LEN] {
            assert_eq!(memory[beside], 0, "store at {i} wrote beside the buffer");
        }
    }
}

/// `alloc_bytes 0` yields the null word: no index is legal, and the check must
/// not read a size word from before address 0.
#[test]
fn a_null_buffer_has_no_legal_index() {
    for body in [load(), store()] {
        assert!(matches!(run(&body, 0, true), Outcome::Trapped(TRAP_BOUNDS, _)));
    }
}

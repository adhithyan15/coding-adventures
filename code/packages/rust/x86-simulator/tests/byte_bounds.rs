//! The simulated allocator records a block's size as gc-core does, and the
//! `x86_64-backend` bounds check reads it: `load_byte` / `store_byte` outside
//! `0 <= i < len` (issue #22958) must reach `__twig_trap`, not memory.
//!
//! The harness provides no `__twig_trap` shim, so a raised trap surfaces as
//! [`Trap::UnresolvedExternal`] naming it, with the kind id still in RDI. That
//! is enough to tell a bounds trap from a completed or faulting access.

use jit_core::backend::FunctionContext;
use jit_core::cir::{CIRInstr, CIROperand};
use x86_64_backend::{compile_function_with_relocs, X86_64Abi};
use x86_simulator::harness::{MachineCodeHarness, Reloc};
use x86_simulator::{Reg, Trap};

/// Not a multiple of 8 or 16, so a size rounded up by the allocator would show.
const LEN: i64 = 17;
/// Stable id of `Trap.Bounds` (`interpreter_ir::exception_kind`).
const TRAP_BOUNDS: u64 = 1;

fn instr(op: &str, dest: Option<&str>, srcs: Vec<CIROperand>, ty: &str) -> CIRInstr {
    CIRInstr { op: op.into(), dest: dest.map(Into::into), srcs, ty: ty.into(), deopt_to: None }
}

fn konst(dest: &str, n: i64) -> CIRInstr {
    instr("const_u64", Some(dest), vec![CIROperand::Int(n)], "u64")
}

fn var(name: &str) -> CIROperand {
    CIROperand::Var(name.into())
}

/// `buf = alloc_bytes LEN; [store_byte buf, index, 65;] v = load_byte buf, index; ret v`.
/// Returns how the run ended, and RDI (the trap kind when it ended at a trap).
fn run(index: i64, store: bool) -> (Result<i32, Trap>, u64) {
    let mut cir = vec![
        konst("n", LEN),
        instr("alloc_bytes", Some("buf"), vec![var("n")], "u64"),
        konst("i", index),
    ];
    if store {
        cir.push(konst("x", 65));
        cir.push(instr("store_byte", None, vec![var("buf"), var("i"), var("x")], "void"));
    }
    cir.push(instr("load_byte", Some("v"), vec![var("buf"), var("i")], "u64"));
    cir.push(instr("ret_u64", None, vec![var("v")], "u64"));

    let ctx = FunctionContext { name: "main", params: &[], return_type: "u64" };
    let (bytes, relocs) = compile_function_with_relocs(&ctx, &cir, X86_64Abi::SysV).unwrap();
    let relocs: Vec<Reloc> = relocs
        .into_iter()
        .map(|r| Reloc { patch_offset: r.patch_offset, symbol: r.symbol })
        .collect();
    let mut sim = MachineCodeHarness::new().function("main", &bytes, &relocs).build("main").unwrap();
    let ended = sim.run();
    (ended, sim.state.get(Reg::Rdi))
}

#[test]
fn the_first_and_last_bytes_are_legal() {
    for index in [0, LEN - 1] {
        assert_eq!(run(index, false).0, Ok(0), "load at {index}");
        assert_eq!(run(index, true).0, Ok(65), "store at {index}");
    }
}

#[test]
fn an_index_outside_the_buffer_traps_bounds() {
    for index in [-1, LEN, LEN + 4096, i64::MIN, i64::MAX] {
        for store in [false, true] {
            let (ended, rdi) = run(index, store);
            assert_eq!(ended, Err(Trap::UnresolvedExternal("__twig_trap".into())), "{index} store={store}");
            assert_eq!(rdi, TRAP_BOUNDS, "{index} store={store}");
        }
    }
}

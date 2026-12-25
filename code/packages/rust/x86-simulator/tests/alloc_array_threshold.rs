//! The exact count at which the `x86_64-backend` stops sizing an array (#22993).
//!
//! An array is `8 + count * 8` bytes. The largest `count` whose size fits an
//! `i64` is `(i64::MAX - 8) / 8`: that one goes to the allocator, and the next
//! ends the run as the heap limit without multiplying. Only running the code
//! shows an off-by-one in either the constant or the compare. The AArch64 twin
//! is `aarch64-backend/tests/alloc_array_bounds_simulator.rs`.
//!
//! The harness has no shim for `__twig_heap_limit_exceeded`, so reaching it
//! surfaces as [`Trap::UnresolvedExternal`]. Its simulated allocator cannot
//! supply an exabyte, so reaching *it* surfaces as [`Trap::MemoryFault`].

use jit_core::backend::FunctionContext;
use jit_core::cir::{CIRInstr, CIROperand};
use x86_64_backend::{compile_function_with_relocs, X86_64Abi};
use x86_simulator::harness::{MachineCodeHarness, Reloc};
use x86_simulator::Trap;

/// `(i64::MAX - 8) / 8`, spelled out so a change to the formula is noticed.
const LARGEST: i64 = 1_152_921_504_606_846_974;

fn instr(op: &str, dest: Option<&str>, srcs: Vec<CIROperand>) -> CIRInstr {
    CIRInstr { op: op.into(), dest: dest.map(Into::into), srcs, ty: "u64".into(), deopt_to: None }
}

/// `n = count; a = <op> n; ret n`.
fn run(op: &str, count: i64) -> Result<i32, Trap> {
    let cir = vec![
        instr("const_u64", Some("n"), vec![CIROperand::Int(count)]),
        instr(op, Some("a"), vec![CIROperand::Var("n".into())]),
        instr("ret_u64", None, vec![CIROperand::Var("n".into())]),
    ];
    let ctx = FunctionContext { name: "main", params: &[], return_type: "u64" };
    let (bytes, relocs) = compile_function_with_relocs(&ctx, &cir, X86_64Abi::SysV).unwrap();
    let relocs: Vec<Reloc> = relocs
        .into_iter()
        .map(|r| Reloc { patch_offset: r.patch_offset, symbol: r.symbol })
        .collect();
    MachineCodeHarness::new().function("main", &bytes, &relocs).build("main").unwrap().run()
}

#[test]
fn the_largest_sizable_count_reaches_the_allocator() {
    // `alloc_ref_array` shares the lowering, but the harness only shims the
    // plain allocator.
    let ended = run("alloc_array", LARGEST);
    assert!(matches!(ended, Err(Trap::MemoryFault(_))), "{ended:?}");
}

#[test]
fn one_more_is_the_heap_limit_before_any_allocation() {
    for op in ["alloc_array", "alloc_ref_array"] {
        assert_eq!(
            run(op, LARGEST + 1),
            Err(Trap::UnresolvedExternal("__twig_heap_limit_exceeded".into())),
            "{op}"
        );
    }
}

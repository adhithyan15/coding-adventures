//! End-to-end: compile a function with the REAL `x86_64-backend`, then run its
//! machine code on the simulator — locally, on whatever host arch this is.

use jit_core::backend::FunctionContext;
use jit_core::cir::{CIRInstr, CIROperand};
use x86_64_backend::{compile_function_with_relocs, X86_64Abi};
use x86_simulator::harness::{MachineCodeHarness, Reloc};
use x86_simulator::Trap;

fn run(cir: Vec<CIRInstr>) -> i32 {
    run_result(cir).unwrap()
}

fn run_result(cir: Vec<CIRInstr>) -> Result<i32, Trap> {
    let ctx = FunctionContext {
        name: "main",
        params: &[],
        return_type: "u64",
    };
    let (bytes, relocs) = compile_function_with_relocs(&ctx, &cir, X86_64Abi::SysV).unwrap();
    let relocs: Vec<Reloc> = relocs
        .into_iter()
        .map(|r| Reloc {
            patch_offset: r.patch_offset,
            symbol: r.symbol,
        })
        .collect();
    let mut sim = MachineCodeHarness::new()
        .function("main", &bytes, &relocs)
        .build("main")
        .unwrap();
    sim.run()
}

fn konst(dest: &str, n: i64) -> CIRInstr {
    CIRInstr {
        op: "const_u64".into(),
        dest: Some(dest.into()),
        srcs: vec![CIROperand::Int(n)],
        ty: "u64".into(),
        deopt_to: None,
    }
}
fn ret(src: &str) -> CIRInstr {
    CIRInstr {
        op: "ret_u64".into(),
        dest: None,
        srcs: vec![CIROperand::Var(src.into())],
        ty: "u64".into(),
        deopt_to: None,
    }
}

#[test]
fn const_ret() {
    assert_eq!(run(vec![konst("v", 42), ret("v")]), 42);
}

#[test]
fn integer_add() {
    // c = 40 + 2 ; ret c
    let cir = vec![
        konst("a", 40),
        konst("b", 2),
        CIRInstr {
            op: "add_u64".into(),
            dest: Some("c".into()),
            srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
            ty: "u64".into(),
            deopt_to: None,
        },
        ret("c"),
    ];
    assert_eq!(run(cir), 42, "the simulator runs real x86_64 add codegen");
}

#[test]
fn arrays_use_checked_simulated_allocations() {
    let run_array = |op: &str, count| {
        run_result(vec![
            konst("n", count),
            CIRInstr {
                op: op.into(),
                dest: Some("arr".into()),
                srcs: vec![CIROperand::Var("n".into())],
                ty: "any".into(),
                deopt_to: None,
            },
            CIRInstr {
                op: "array_len".into(),
                dest: Some("len".into()),
                srcs: vec![CIROperand::Var("arr".into())],
                ty: "i64".into(),
                deopt_to: None,
            },
            ret("len"),
        ])
    };
    for op in ["alloc_array", "alloc_ref_array"] {
        assert_eq!(run_array(op, 0), Ok(0));
        assert_eq!(run_array(op, 3), Ok(3));
        assert_eq!(run_array(op, -1), Err(Trap::LanguageTrap("Trap.Bounds")));
        assert!(matches!(run_array(op, i64::MAX), Err(Trap::MemoryFault(_))));
        assert!(matches!(run_array(op, 1_000_000_000), Err(Trap::MemoryFault(_))));
    }
}

#[test]
fn cells_round_trip_words_with_both_allocation_layouts() {
    let var = |name: &str| CIROperand::Var(name.into());
    for (size, slot) in [(vec![], 1), (vec![CIROperand::Int(24)], 2)] {
        let cir = vec![
            CIRInstr {
                op: "alloc".into(),
                dest: Some("cell".into()),
                srcs: size,
                ty: "ref<Cell>".into(),
                deopt_to: None,
            },
            konst("value", 206),
            CIRInstr {
                op: "field_store".into(),
                dest: None,
                srcs: vec![var("cell"), CIROperand::Int(slot), var("value")],
                ty: "void".into(),
                deopt_to: None,
            },
            CIRInstr {
                op: "field_load".into(),
                dest: Some("value_back".into()),
                srcs: vec![var("cell"), CIROperand::Int(slot)],
                ty: "u64".into(),
                deopt_to: None,
            },
            ret("value_back"),
        ];
        assert_eq!(run(cir), 206);
    }
}

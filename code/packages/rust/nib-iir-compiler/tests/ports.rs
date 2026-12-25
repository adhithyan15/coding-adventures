//! NIB00 N18: the port built-ins in the IIR (#22963).
//!
//! * the shape: `io_in dest, [port]` and `io_out [port, value]`;
//! * effects: one instruction per source call, in source order, inside the
//!   loop body when the call is in a loop, and never removed;
//! * execution on `vm-core`, the loop-back port model, including loops;
//! * the print-only backends refuse the port form with `target.<name>.no-ports`.

use coding_adventures_nib_parser::parse_nib;
use interpreter_ir::{IIRInstr, IIRModule, Operand};
use nib_iir_compiler::{compile_source, compile_typed};
use nib_type_checker::TypedAst;
use vm_core::core::VMCore;

fn module(src: &str) -> IIRModule {
    compile_source(src, "ports").expect("Nib source compiles")
}

/// The body of `main`.
fn main_body(src: &str) -> Vec<IIRInstr> {
    let m = module(src);
    let main = m.functions.iter().find(|f| f.name == "main").expect("main");
    main.instructions.clone()
}

fn io(src: &str) -> Vec<(String, Option<i64>)> {
    main_body(src)
        .iter()
        .filter(|i| i.op == "io_in" || i.op == "io_out")
        .map(|i| {
            let port = match i.srcs.first() {
                Some(Operand::Int(n)) => Some(*n),
                _ => None,
            };
            (i.op.clone(), port)
        })
        .collect()
}

#[test]
fn the_three_built_ins_use_the_two_io_operations() {
    let body = main_body(
        "fn main() { let v: u4 = port_read(5); port_write(6, v); ram_port_write(3, v); }",
    );
    let read = body.iter().find(|i| i.op == "io_in").expect("io_in");
    assert_eq!(read.srcs, vec![Operand::Int(5)]);
    assert!(read.dest.is_some());
    assert_eq!(read.type_hint, "u4");
    let writes: Vec<_> = body.iter().filter(|i| i.op == "io_out").collect();
    assert_eq!(writes.len(), 2);
    for (write, port) in writes.iter().zip([6, 19]) {
        assert_eq!(write.dest, None);
        assert_eq!(write.srcs.len(), 2);
        assert_eq!(write.srcs[0], Operand::Int(port));
        assert!(matches!(write.srcs[1], Operand::Var(_)));
    }
    assert!(!body
        .iter()
        .any(|i| i.op == "call" || i.op == "call_builtin"));
}

#[test]
fn equal_writes_are_not_merged_and_order_follows_the_source() {
    let got = io("fn main() { port_write(0, 1); port_write(0, 1); port_read(2); port_write(1, port_read(0)); }");
    let want = [
        ("io_out", 0),
        ("io_out", 0),
        ("io_in", 2),
        ("io_in", 0),
        ("io_out", 1),
    ];
    assert_eq!(got, want.map(|(op, p)| (op.to_string(), Some(p))).to_vec());
}

#[test]
fn a_read_in_a_loop_is_not_hoisted() {
    let body = main_body("fn main() { for i: u4 in 0..3 { ram_port_write(0, port_read(0)); } }");
    let at = |op: &str| body.iter().position(|i| i.op == op).expect(op);
    let (top, read, back) = (at("label"), at("io_in"), at("jmp"));
    assert!(
        top < read && read < back,
        "label {top}, io_in {read}, jmp {back}"
    );
}

/// Loop forms run on `vm-core`: the port latch is read back on every
/// iteration, so the sum sees each write.
#[test]
fn a_counter_loop_runs_on_the_vm_with_loop_back_ports() {
    let mut m = module(
        "fn main() -> u8 { let sum: u8 = 0; for i: u4 in 0..10 { port_write(2, i); \
         sum = sum + widen(port_read(2)); } ram_port_write(1, lo(sum)); return sum; }",
    );
    let got = VMCore::new()
        .execute(&mut m, "main", &[])
        .expect("vm runs")
        .and_then(|v| v.as_i64());
    assert_eq!(got, Some(45));
}

/// A blink loop is a finite run of alternating writes; the latch ends low.
#[test]
fn a_blink_loop_runs_on_the_vm() {
    let mut m = module(
        "fn main() -> u4 { for i: u4 in 0..5 { port_write(0, 1); port_write(0, 0); } \
         return port_read(0); }",
    );
    let got = VMCore::new()
        .execute(&mut m, "main", &[])
        .expect("vm runs")
        .and_then(|v| v.as_i64());
    assert_eq!(got, Some(0));
}

/// The generic JIT does not compile port operations; it must fall back to the
/// interpreter and give the same answer, not drop or rewrite them.
#[test]
fn the_jit_falls_back_to_the_vm_for_ports() {
    let mut m = module("fn main() -> u4 { port_write(1, 9); port_read(1); return port_read(1); }");
    let mut vm = VMCore::new();
    let mut jit = jit_core::core::JITCore::new(&mut vm, Box::new(jit_core::GenericCirJit::new()));
    let got = jit
        .execute_with_jit(&mut vm, &mut m, "main", &[])
        .expect("runs")
        .and_then(|v| v.as_i64());
    assert_eq!(got, Some(9));
}

/// Each backend that lowers `print` as a one-operand `io_out` must refuse the
/// port form rather than print the port number.
#[test]
fn print_only_backends_refuse_port_operations() {
    for src in [
        "fn main() { port_write(0, 1); }",
        "fn main() { ram_port_write(0, 1); }",
        "fn main() { port_read(0); }",
    ] {
        let m = module(src);
        for (target, errors) in [
            ("wasm", iir_to_wasm::validate_for_wasm(&m)),
            ("jvm", iir_to_jvm_class_file::validate_for_jvm(&m)),
            ("clr", iir_to_cil_bytecode::validate_iir_for_clr(&m)),
            ("beam", iir_to_beam::validate_for_beam(&m)),
        ] {
            let want = format!("target.{target}.no-ports");
            assert!(
                errors.iter().any(|e| e.contains(&want)),
                "{target}: {errors:?} for {src}"
            );
        }
    }
}

/// The type checker refuses these, so only a caller that lowers an unchecked
/// tree reaches them: the lowering still returns an error, never a wrong port.
#[test]
fn an_unchecked_tree_with_a_bad_port_call_is_an_error() {
    for src in [
        "fn main() { port_write(16, 1); }",
        "fn main() { ram_port_write(4, 1); }",
        "fn main() { port_write(0); }",
        "fn main() { let p: u4 = 0; port_write(p, 1); }",
    ] {
        let typed = TypedAst {
            root: parse_nib(src).expect("parses"),
            types: Default::default(),
        };
        assert!(compile_typed(typed, "unchecked").is_err(), "{src}");
    }
}

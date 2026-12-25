//! `load_byte` / `store_byte` stay inside their buffer (issue #22958).
//!
//! ## What is at stake
//!
//! A byte buffer is `n` bytes from `alloc_bytes n`. Its legal indices are
//! `0 <= i < n`. A Brainfuck program controls the index completely (`<` and `>`
//! move it at will), so a native lowering that just adds `base + i` lets a
//! program read and write any byte of the process. That is memory-unsafe.
//!
//! ```text
//!        i = -1        i = 0 ............ i = n-1       i = n
//!     ┌──────────┐┌──────────────────────────────┐┌──────────┐
//!     │  header  ││         the n bytes          ││ neighbour│
//!     └──────────┘└──────────────────────────────┘└──────────┘
//!      Trap.Bounds            legal                Trap.Bounds
//! ```
//!
//! Each program here prints `7`, steps to an index, and then reads or writes.
//! Outside the buffer it must die with `trap: Trap.Bounds`, keeping the `7`.
//! The programs run on the two machine-code columns that can execute on the
//! host: native (x86-64 on Linux, AArch64 on Apple silicon; linked by
//! `lang-aot`) and LLVM (when `clang` is installed).
//!
//! `vm-core` does not appear: it holds its tape as a sparse map, so an
//! out-of-range index is not a memory-safety problem there, and it does not yet
//! trap (LANG83 amendment A2, divergence 17).

#![cfg(any(target_os = "linux", target_os = "macos"))]

mod common;

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use lang_aot::Language;
use std::path::Path;
use std::process::{Command, Output};

/// The buffer length every case uses.
const LEN: i64 = 16;

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn int(dest: &str, n: i64) -> IIRInstr {
    IIRInstr::new("const", Some(dest.into()), vec![Operand::Int(n)], "i64")
}

fn print_i64(v: &str) -> IIRInstr {
    IIRInstr::new("call_builtin", None, vec![var("print_i64"), var(v)], "void")
}

/// `main() -> i64 { <body>; return 0 }`.
fn main_module(mut body: Vec<IIRInstr>) -> IIRModule {
    body.push(int("zero", 0));
    body.push(IIRInstr::new("ret", None, vec![var("zero")], "i64"));
    let mut module = IIRModule::new("bounds", "iir");
    module.entry_point = Some("main".into());
    module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
    module
}

/// What a case does at the index under test.
#[derive(Clone, Copy, Debug)]
enum Access {
    /// Read the byte and print it.
    Load,
    /// Read the byte and never use it: the trap must survive dead-code
    /// elimination.
    UnusedLoad,
    /// Write 65, read it back and print it.
    Store,
}

/// Print 7, then apply `access` at `index` of a fresh `len`-byte buffer.
fn program(access: Access, len: i64, index: i64) -> IIRModule {
    let mut body = vec![
        int("p", 7),
        print_i64("p"),
        int("n", len),
        IIRInstr::new("alloc_bytes", Some("buf".into()), vec![var("n")], "i64"),
        int("i", index),
    ];
    let load = |dest: &str| {
        IIRInstr::new("load_byte", Some(dest.into()), vec![var("buf"), var("i")], "i64")
    };
    match access {
        Access::Load => body.extend([load("v"), print_i64("v")]),
        Access::UnusedLoad => body.push(load("unused")),
        Access::Store => {
            body.push(int("x", 65));
            body.push(IIRInstr::new("store_byte", None, vec![var("buf"), var("i"), var("x")], "void"));
            body.extend([load("v"), print_i64("v")]);
        }
    }
    main_module(body)
}

/// The indices just outside the buffer, far outside it, and at the `i64` edges.
const OUTSIDE: [i64; 6] = [-1, LEN, LEN + 4096, -4096, i64::MIN, i64::MAX];

fn build_native(module: &IIRModule, exe: &Path) {
    lang_aot::compile_iir_to_host_executable(module, exe).expect("native compile");
}

fn build_llvm(module: &IIRModule, exe: &Path) {
    let triple = Command::new("clang").arg("-dumpmachine").output().expect("clang").stdout;
    let triple = String::from_utf8(triple).expect("triple");
    let ll = lang_aot::compile_iir_to_llvm(module.clone(), "bounds", triple.trim()).expect("llvm compile");
    let ll_path = exe.with_extension("ll");
    std::fs::write(&ll_path, ll).expect("write .ll");
    // `print_i64` is a harness symbol on the LLVM column (as in `lang_matrix`).
    let print_rt = exe.with_extension("c");
    std::fs::write(
        &print_rt,
        "#include <stdio.h>\nvoid __print_i64(long long x){printf(\"%lld\\n\",x);}\n",
    )
    .expect("write print runtime");
    let runtime = |n: &str| Path::new(env!("CARGO_MANIFEST_DIR")).join("../twig-aot/runtime").join(n);
    let mut clang = Command::new("clang");
    clang
        .args(["-x", "ir"])
        .arg(&ll_path)
        .args(["-x", "c"])
        .arg(&print_rt)
        .args(["-x", "none"])
        .arg(runtime("dynval_runtime.c"))
        .args(common::gc_link_args())
        .arg(runtime("twig_runtime.c"));
    if cfg!(target_os = "linux") {
        clang.args(["-x", "none", "-lm"]);
    }
    let built = clang.arg("-o").arg(exe).output().expect("spawn clang");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
}

type Column = (&'static str, fn(&IIRModule, &Path));

fn columns() -> Vec<Column> {
    let mut columns: Vec<Column> = Vec::new();
    // `lang-aot` links a native executable for Linux x86-64 and for macOS.
    columns.push(("native", build_native));
    if Command::new("clang").arg("--version").output().is_ok_and(|o| o.status.success()) {
        columns.push(("llvm", build_llvm));
    }
    columns
}

fn run(build: fn(&IIRModule, &Path), module: &IIRModule) -> Output {
    let dir = tempfile::tempdir().expect("temp dir");
    let exe = dir.path().join("prog");
    build(module, &exe);
    Command::new(&exe).output().expect("run")
}

/// `Ok` when the run died with the typed bounds trap after writing `stdout`.
fn bounds_trap(output: &Output, stdout: &str) -> Result<(), String> {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let out = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() && stderr.contains("trap: Trap.Bounds") && out == stdout {
        return Ok(());
    }
    Err(format!("{:?}, stdout {out:?}, stderr {stderr:?}", output.status))
}

/// Run `access` at every index outside the buffer on every column, and report
/// every failure together rather than stopping at the first.
fn assert_traps_outside(access: Access) {
    let mut failures = Vec::new();
    for (column, build) in columns() {
        for index in OUTSIDE {
            let output = run(build, &program(access, LEN, index));
            if let Err(why) = bounds_trap(&output, "7\n") {
                failures.push(format!("{column} {access:?} at {index}: {why}"));
            }
        }
    }
    assert!(failures.is_empty(), "no bounds trap:\n{}", failures.join("\n"));
}

#[test]
fn load_outside_the_buffer_traps_bounds() {
    assert_traps_outside(Access::Load);
}

#[test]
fn store_outside_the_buffer_traps_bounds() {
    assert_traps_outside(Access::Store);
}

#[test]
fn an_unused_load_outside_the_buffer_still_traps() {
    assert_traps_outside(Access::UnusedLoad);
}

#[test]
fn a_zero_length_buffer_has_no_legal_index() {
    for (column, build) in columns() {
        for access in [Access::Load, Access::Store] {
            let output = run(build, &program(access, 0, 0));
            bounds_trap(&output, "7\n").unwrap_or_else(|e| panic!("{column} {access:?} of empty: {e}"));
        }
    }
}

#[test]
fn the_first_and_last_bytes_are_legal() {
    for (column, build) in columns() {
        for index in [0, LEN - 1] {
            for (access, printed) in [(Access::Load, "7\n0\n"), (Access::Store, "7\n65\n")] {
                let output = run(build, &program(access, LEN, index));
                assert!(output.status.success(), "{column} {access:?} at {index}: {output:?}");
                assert_eq!(String::from_utf8_lossy(&output.stdout), printed, "{column} {access:?} at {index}");
            }
        }
    }
}

/// The bound is the length asked for, not the capacity the allocator rounded it
/// up to: gc-core blocks are 16-aligned, so 17 bytes occupy 32, and index 17 is
/// inside the block but outside the buffer. This runs against the real
/// allocator, which is what records `len`.
#[test]
fn the_bound_is_the_requested_length_not_the_rounded_capacity() {
    const ODD: i64 = 17;
    for (column, build) in columns() {
        for (access, printed) in [(Access::Load, "7\n0\n"), (Access::Store, "7\n65\n")] {
            let output = run(build, &program(access, ODD, ODD - 1));
            assert!(output.status.success(), "{column} {access:?} at 16: {output:?}");
            assert_eq!(String::from_utf8_lossy(&output.stdout), printed, "{column} {access:?} at 16");
            let output = run(build, &program(access, ODD, ODD));
            bounds_trap(&output, "7\n").unwrap_or_else(|e| panic!("{column} {access:?} at 17: {e}"));
        }
    }
}

/// The whole chain from source: the Brainfuck AOT lowering's 30,000-cell tape.
/// `<` steps off the left end; 30,000 `>` step off the right end.
#[test]
fn brainfuck_leaving_the_tape_traps_bounds() {
    let right = |tail: &str| format!("{}{tail}", ">".repeat(30_000));
    let sources = ["<.".to_string(), "<+".to_string(), right("."), right("+")];
    let mut failures = Vec::new();
    for (column, build) in columns() {
        for source in &sources {
            let module = lang_aot::compile_source_to_iir(Language::Brainfuck, source, "bounds")
                .expect("brainfuck");
            let tail = &source[source.len() - 2..];
            if let Err(why) = bounds_trap(&run(build, &module), "") {
                failures.push(format!("{column} brainfuck ..{tail}: {why}"));
            }
        }
    }
    assert!(failures.is_empty(), "no bounds trap:\n{}", failures.join("\n"));
}

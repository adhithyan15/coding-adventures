//! `alloc_array` never turns a bad element count into a small block (#22993).
//!
//! ## What is at stake
//!
//! An array is one block, `[i64 len][elem 0]…`, and `array_get`/`array_set`
//! trust `len`. The block's size is `8 + count * elem_size`, and that is plain
//! 64-bit machine arithmetic: it wraps.
//!
//! ```text
//!   count = 2^61, elem_size = 8
//!   count * 8 + 8 = 2^64 + 8 = 8          (mod 2^64)
//!
//!     block actually allocated:  [len]                    8 bytes
//!     header actually written:   len = 2^61
//!     every index below 2^61 now passes the bounds check, and reads or
//!     writes whatever memory follows the block
//! ```
//!
//! So the count is checked **before** it is multiplied. LANG83 amendment A2
//! gives the two outcomes:
//!
//! | count | outcome | stderr |
//! |-------|---------|--------|
//! | negative | `Trap.Bounds` | `trap: Trap.Bounds` |
//! | too large to allocate | heap limit (not a trap) | `ending: HeapLimitExceeded` |
//!
//! Either way the run exits non-zero, keeps the output it already wrote, and
//! never gets a partial block. The programs run on the two machine-code columns
//! that can execute on the host: native (`lang-aot`'s linker) and LLVM (when
//! `clang` is installed). The AArch64 lowering is also executed on any host by
//! `aarch64-backend/tests/alloc_array_bounds_simulator.rs`.

#![cfg(any(target_os = "linux", target_os = "macos"))]

mod common;

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use std::path::Path;
use std::process::{Command, Output};

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn int(dest: &str, n: i64) -> IIRInstr {
    IIRInstr::new("const", Some(dest.into()), vec![Operand::Int(n)], "i64")
}

fn print_i64(v: &str) -> IIRInstr {
    IIRInstr::new("call_builtin", None, vec![var("print_i64"), var(v)], "void")
}

/// Print 7, allocate `count` elements of type `elem`, then (when `use_len`)
/// print the array's length. Without `use_len` the array is never used, so the
/// allocation's failure must survive dead-code elimination.
fn program(elem: &str, count: i64, use_len: bool) -> IIRModule {
    let ty = format!("array<{elem}>");
    let mut body = vec![
        int("p", 7),
        print_i64("p"),
        int("n", count),
        IIRInstr::new("alloc_array", Some("a".into()), vec![var("n")], &ty),
    ];
    if use_len {
        body.push(IIRInstr::new("array_len", Some("m".into()), vec![var("a")], "i64"));
        body.push(print_i64("m"));
    }
    body.push(int("zero", 0));
    body.push(IIRInstr::new("ret", None, vec![var("zero")], "i64"));
    let mut module = IIRModule::new("alloc_bounds", "iir");
    module.entry_point = Some("main".into());
    module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
    module
}

fn build_native(module: &IIRModule, exe: &Path) {
    lang_aot::compile_iir_to_host_executable(module, exe).expect("native compile");
}

fn build_llvm(module: &IIRModule, exe: &Path) {
    let triple = Command::new("clang").arg("-dumpmachine").output().expect("clang").stdout;
    let triple = String::from_utf8(triple).expect("triple");
    let ll = lang_aot::compile_iir_to_llvm(module.clone(), "alloc_bounds", triple.trim())
        .expect("llvm compile");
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
    let mut columns: Vec<Column> = vec![("native", build_native)];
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

/// Run every `(elem, count)` on every column, with the array used and unused,
/// and require a failing exit that printed only `7` and reported `report`.
/// Every failure is collected, so one run shows the whole picture.
fn assert_all_fail(elems: &[&str], counts: &[i64], report: &str) {
    let mut failures = Vec::new();
    for (column, build) in columns() {
        for &elem in elems {
            for &count in counts {
                for use_len in [true, false] {
                    let output = run(build, &program(elem, count, use_len));
                    let out = String::from_utf8_lossy(&output.stdout);
                    let err = String::from_utf8_lossy(&output.stderr);
                    // The whole of stderr is that one line: a budget ending never also
                    // prints a `trap:` line (LANG107 E7a).
                    if output.status.success() || err != format!("{report}\n") || out != "7\n" {
                        failures.push(format!(
                            "{column} array<{elem}> count {count} used={use_len}: {:?}, stdout {out:?}, stderr {err:?}",
                            output.status
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "expected `{report}`:\n{}", failures.join("\n"));
}

/// `i64` takes the plain allocator; `str` elements are GC references and take
/// the reference-tracing one (`alloc_ref_array` natively).
const ELEMS: [&str; 2] = ["i64", "str"];

#[test]
fn a_negative_count_traps_bounds() {
    assert_all_fail(&ELEMS, &[-1, -2, i64::MIN], "trap: Trap.Bounds");
}

/// `2^61` wraps `count * 8` to 0; `2^63 - 1` wraps it to -8; `2^60` makes it
/// negative. `2^50` does not wrap at all: the allocator itself refuses it.
#[test]
fn a_count_too_large_to_allocate_is_heap_limit_exceeded() {
    let counts = [1 << 50, (1 << 60) - 1, 1 << 60, 1 << 61, (1 << 61) + 1, i64::MAX];
    assert_all_fail(&ELEMS, &counts, "ending: HeapLimitExceeded");
}

/// Narrower elements (LLVM honours their size; native uses an 8-byte stride)
/// move the wrap-around point but not the rule.
#[test]
fn narrow_element_arrays_follow_the_same_rule() {
    assert_all_fail(&["u8", "i32"], &[-1, i64::MIN], "trap: Trap.Bounds");
    assert_all_fail(&["u8", "i32"], &[1 << 62, i64::MAX], "ending: HeapLimitExceeded");
}

#[test]
fn ordinary_counts_still_allocate() {
    for (column, build) in columns() {
        for elem in ELEMS {
            for count in [0, 1, 4096] {
                let output = run(build, &program(elem, count, true));
                assert!(output.status.success(), "{column} {elem} {count}: {output:?}");
                assert_eq!(
                    String::from_utf8_lossy(&output.stdout),
                    format!("7\n{count}\n"),
                    "{column} {elem} {count}"
                );
            }
        }
    }
}

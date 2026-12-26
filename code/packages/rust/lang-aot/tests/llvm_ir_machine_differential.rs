//! `llvm-ir-machine` against real `clang` (LANG110 SM02, SM03, SM03a).
//!
//! One `.ll` string is given to both: the machine interprets it, `clang`
//! compiles and runs it, and the two must write the same bytes and end the
//! same way. The text is always for the pinned triple.
//!
//! Where `clang` is missing, or the host cannot run the pinned triple, every
//! comparison is **not run**, and says so on standard error through a write
//! the test harness cannot swallow (SM41a). A green run of this file is not
//! evidence on such a host.

use std::io::Write as _;
use std::process::{Command, Stdio};

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use lang_aot::Language;
use llvm_ir_machine::{load, Host, Limits, Outcome, PINNED_TRIPLE};

mod common;

/// How a program ended, as a process shows it.
#[derive(Debug, PartialEq, Eq)]
enum End {
    Exit(u8),
    /// `abort()`: SIGABRT.
    Abort,
    /// `llvm.trap`: the CPU's illegal instruction.
    Trap,
}

/// What a run shows: the end, `stdout`, and the trap line of `stderr`.
#[derive(Debug, PartialEq, Eq)]
struct Observed {
    end: End,
    stdout: Vec<u8>,
    trap: Option<String>,
}

fn trap_line(stderr: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stderr).lines().find(|l| l.starts_with("trap: ")).map(str::to_string)
}

fn simulate(name: &str, ll: &str, input: &[u8]) -> Observed {
    let loaded = load(ll).unwrap_or_else(|e| panic!("{name}: sim: {e}\n{ll}"));
    let (mut stdin, mut stdout, mut stderr) = (input, Vec::new(), Vec::new());
    let report = loaded.run(
        "main",
        &[],
        Host { stdin: &mut stdin, stdout: &mut stdout, stderr: &mut stderr },
        Limits { steps: 5_000_000, memory: 64 << 20, frames: 10_000 },
    );
    let end = match report.outcome {
        Outcome::Returned(v) => End::Exit(v as u8),
        Outcome::Aborted => End::Abort,
        Outcome::Trapped => End::Trap,
        other => panic!("{name}: sim: {other:?} at line {}\n{ll}", report.line),
    };
    Observed { end, stdout, trap: trap_line(&stderr) }
}

// ── The real column ─────────────────────────────────────────────────────

/// The `not-run` line, written past libtest's capture.
fn not_run(tool: &str, test: &str) {
    let line = format!("not-run (tool missing: {tool}): {test}\n");
    let _ = std::io::stderr().write_all(line.as_bytes());
}

/// `Some` when this host's `clang` compiles and runs the pinned triple:
/// same architecture, system and environment; the vendor is ignored.
fn compatible_clang() -> Option<()> {
    let out = Command::new("clang").arg("-dumpmachine").output().ok()?;
    let triple = String::from_utf8(out.stdout).ok()?;
    let triple = triple.trim();
    (cfg!(target_os = "linux") && triple.starts_with("x86_64-") && triple.ends_with("-linux-gnu")).then_some(())
}

const CLANG: &str = "clang for x86_64-linux-gnu";

/// The harness print runtime, as `op_conformance` links it.
const PRINT_RUNTIME_C: &str = "#include <stdio.h>\n#include <stdint.h>\n\
void __print_i64(int64_t x){printf(\"%lld\\n\",(long long)x);}\n\
void __print_str(const char* p,int64_t len){if(len>0){fwrite(p,1,(size_t)len,stdout);}}\n";

#[cfg(unix)]
fn real(name: &str, ll: &str, input: &[u8]) -> Observed {
    use std::os::unix::process::ExitStatusExt as _;
    let dir = tempfile::tempdir().expect("temp dir");
    let (ll_path, exe) = (dir.path().join("prog.ll"), dir.path().join("prog"));
    std::fs::write(&ll_path, ll).expect("write .ll");
    let mut cmd = Command::new("clang");
    cmd.arg("-x").arg("ir").arg(&ll_path);
    if ll.contains("@__twig_") || ll.contains("@__dyn_") {
        let rt = |n: &str| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../twig-aot/runtime").join(n);
        cmd.arg("-x").arg("none").arg(rt("dynval_runtime.c")).args(common::gc_link_args()).arg(rt("twig_runtime.c"));
    }
    if ll.contains("@__print_") {
        let rt = dir.path().join("print_rt.c");
        std::fs::write(&rt, PRINT_RUNTIME_C).expect("write print runtime");
        cmd.arg("-x").arg("c").arg(rt);
    }
    let built = cmd.arg("-x").arg("none").arg("-lm").arg("-o").arg(&exe).output().expect("spawn clang");
    assert!(built.status.success(), "{name}: clang: {}", String::from_utf8_lossy(&built.stderr));
    let mut child = Command::new(&exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn program");
    child.stdin.take().expect("stdin").write_all(input).expect("feed stdin");
    let out = child.wait_with_output().expect("wait");
    let end = match (out.status.code(), out.status.signal()) {
        (Some(code), _) => End::Exit(code as u8),
        (None, Some(6)) => End::Abort,
        // SIGILL on x86-64 (`ud2`).
        (None, Some(4)) => End::Trap,
        other => panic!("{name}: the program died: {other:?}"),
    };
    Observed { end, stdout: out.stdout, trap: trap_line(&out.stderr) }
}

#[cfg(not(unix))]
fn real(name: &str, _: &str, _: &[u8]) -> Observed {
    unreachable!("{name}: no compatible clang on this host")
}

// ── The programs ────────────────────────────────────────────────────────

/// A module for the pinned triple whose `@main` prints what it computes.
fn edges(top: &str, body: &str) -> String {
    format!(
        "target triple = \"{PINNED_TRIPLE}\"\ndeclare void @__print_i64(i64)\n{top}\n\
         define i64 @main() {{\n{body}\n  ret i64 0\n}}\n"
    )
}

/// Print each `i64` expression (the right-hand side of an instruction).
fn printing(exprs: &[&str]) -> String {
    exprs
        .iter()
        .enumerate()
        .map(|(i, e)| format!("  %v{i} = {e}\n  call void @__print_i64(i64 %v{i})\n"))
        .collect()
}

/// Print the truth of each comparison (`icmp …`/`fcmp …`).
fn testing(exprs: &[&str]) -> String {
    exprs
        .iter()
        .enumerate()
        .map(|(i, e)| format!("  %c{i} = {e}\n  %v{i} = zext i1 %c{i} to i64\n  call void @__print_i64(i64 %v{i})\n"))
        .collect()
}

/// Print the bits of `a op b` for each row.
///
/// The operands go through memory, so `clang -O0` computes at run time. With
/// literal operands it folds instead, and a folded NaN has the other sign
/// from the one the CPU makes (LangRef leaves a new NaN's bits open; the
/// machine does what the pinned CPU does).
fn floating(rows: &[(&str, &str, &str)]) -> String {
    rows.iter()
        .enumerate()
        .map(|(i, (op, a, b))| {
            format!(
                "  %a{i} = alloca double\n  store double {a}, ptr %a{i}\n  %x{i} = load double, ptr %a{i}\n  \
                 %b{i} = alloca double\n  store double {b}, ptr %b{i}\n  %y{i} = load double, ptr %b{i}\n  \
                 %f{i} = {op} double %x{i}, %y{i}\n  %v{i} = bitcast double %f{i} to i64\n  \
                 call void @__print_i64(i64 %v{i})\n"
            )
        })
        .collect()
}

const STRINGS: &str = "declare void @__print_str(ptr, i64)\ndeclare i64 @__twig_str_concat(i64, i64, i64)\n\
declare i64 @__twig_str_cmp(i64, i64)\ndeclare i64 @__twig_str_index(i64, i64)\n\
@a = private unnamed_addr constant { i64, [2 x i8] } { i64 2, [2 x i8] c\"\\41\\FF\" }, align 8\n\
@b = private unnamed_addr constant { i64, [2 x i8] } { i64 2, [2 x i8] c\"\\00\\0A\" }, align 8";

fn programs() -> Vec<(&'static str, String)> {
    const NAN: &str = "0x7FF8000000000000";
    let cmp: Vec<String> = ["oeq", "one", "olt", "ole", "ogt", "oge"]
        .iter()
        .flat_map(|p| {
            [format!("fcmp {p} double {NAN}, {NAN}"), format!("fcmp {p} double 1.0e0, 2.0e0"), format!("fcmp {p} double 0.0e0, 0x8000000000000000")]
        })
        .collect();
    let string_body = "  %a = ptrtoint ptr @a to i64\n  %b = ptrtoint ptr @b to i64\n  \
        %c = call i64 @__twig_str_concat(i64 %a, i64 %b, i64 9)\n  %p = inttoptr i64 %c to ptr\n  \
        %n = load i64, ptr %p\n  %d = getelementptr inbounds i8, ptr %p, i64 8\n  \
        call void @__print_str(ptr %d, i64 %n)\n  %x = call i64 @__twig_str_cmp(i64 %a, i64 %b)\n  \
        call void @__print_i64(i64 %x)\n  %i = call i64 @__twig_str_index(i64 %c, i64 1)\n  \
        call void @__print_i64(i64 %i)\n  %o = call i64 @__twig_str_index(i64 %c, i64 4)";
    vec![
        (
            "integer edges",
            edges(
                "",
                &printing(&[
                    "add i64 9223372036854775807, 1",
                    "mul i64 -9223372036854775808, -1",
                    "sdiv i64 -7, 2",
                    "srem i64 -7, 2",
                    "udiv i64 -7, 2",
                    "urem i64 -7, 10",
                    "shl i64 1, 63",
                    "lshr i64 -1, 63",
                    "ashr i64 -16, 63",
                ]),
            ),
        ),
        ("unsigned at-most", edges("", &testing(&["icmp ule i64 -1, 0", "icmp ule i64 0, 0"]))),
        ("float comparisons", edges("", &testing(&cmp.iter().map(String::as_str).collect::<Vec<_>>()))),
        (
            "float bits, NaN and signed zero",
            edges(
                "",
                &floating(&[
                    ("fdiv", "0.0e0", "0.0e0"),
                    ("fdiv", "1.0e0", "0x8000000000000000"),
                    ("fadd", "0x7FF8000000000001", "1.0e0"),
                    ("fadd", "1.0e0", "0xFFF4000000000002"),
                    ("fsub", "0x7FF0000000000000", "0x7FF0000000000000"),
                    ("fmul", "0x0000000000000001", "5.0e-1"),
                    ("frem", "-7.0e0", "2.0e0"),
                    ("frem", "1.0e0", "0.0e0"),
                ]),
            ),
        ),
        ("strings and a bounds trap", edges(STRINGS, string_body)),
        (
            "a bare llvm.trap loses buffered output",
            edges("declare void @llvm.trap()", "  call void @__print_i64(i64 1)\n  call void @llvm.trap()\n  unreachable\ndead:"),
        ),
        ("exit status", edges("define i64 @f() {\n  ret i64 0\n}", "  %x = call i64 @f()\n  ret i64 259\ndead:")),
    ]
}

/// Source programs through the real compiler, with input.
fn sources() -> Vec<(&'static str, String, &'static [u8])> {
    let compile = |language, source| {
        lang_aot::compile_source_to_llvm(language, source, "differential").expect("compiles")
    };
    vec![
        ("brainfuck echo", compile(Language::Brainfuck, ",[.,]+."), b"hi\x00there".as_slice()),
        ("basic input", compile(Language::DartmouthBasic, "10 INPUT X\n20 PRINT X * X\n30 END\n"), b"-12\n"),
    ]
}

/// IIR whose LLVM lowering disagrees with the VM: float `ne` of two NaNs
/// (#23613, `fcmp one`).
fn nan_ne() -> IIRModule {
    let nan = |d: &str| IIRInstr::new("const", Some(d.into()), vec![Operand::Float(f64::NAN)], "f64");
    let body = vec![
        nan("a"),
        nan("b"),
        IIRInstr::new("cmp_ne", Some("c".into()), vec![Operand::Var("a".into()), Operand::Var("b".into())], "f64"),
        IIRInstr::new("call_builtin", None, vec![Operand::Var("print_i64".into()), Operand::Var("c".into())], "void"),
        IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i64"),
    ];
    let main = IIRFunction::new("main", vec![], "i64", body);
    let mut module = IIRModule::new("ne", "test");
    module.entry_point = Some("main".into());
    module.functions.push(main);
    module
}

// ── The tests ───────────────────────────────────────────────────────────

#[test]
fn the_machine_and_clang_agree() {
    let all: Vec<(&str, String, &[u8])> = programs()
        .into_iter()
        .map(|(n, ll)| (n, ll, b"".as_slice()))
        .chain(sources())
        .collect();
    let have = compatible_clang();
    if have.is_none() {
        not_run(CLANG, "the_machine_and_clang_agree");
    }
    for (name, ll, input) in &all {
        let sim = simulate(name, ll, input);
        if have.is_some() {
            assert_eq!(sim, real(name, ll, input), "{name}\n{ll}");
        }
    }
}

/// The listed expected disagreement: the oracle says NaN `!=` NaN is true,
/// and the IR the back end writes says false. The machine reads `fcmp one` as
/// LLVM does, so it agrees with `clang` and not with the oracle. When #23613
/// is fixed this fails; delete it then.
#[test]
fn expected_disagreement_float_ne_on_nan_23613() {
    let ll = lang_aot::compile_iir_to_llvm(nan_ne(), "ne", PINNED_TRIPLE).expect("compiles");
    assert!(ll.contains("fcmp one double"), "{ll}");
    let sim = simulate("nan ne", &ll, b"");
    assert_eq!(sim.stdout, b"0\n", "sim/llvm follows fcmp one");

    let out = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut vm = vm_core::VMCore::new();
    let sink = std::sync::Arc::clone(&out);
    vm.builtins_mut().register("print_i64", move |args| {
        sink.lock().expect("sink").push(args.first().and_then(|v| v.as_i64()));
        Ok(vm_core::Value::Null)
    });
    vm.execute(&mut nan_ne(), "main", &[]).expect("vm runs");
    assert_eq!(*out.lock().expect("sink"), [Some(1)], "the oracle: NaN != NaN");

    if compatible_clang().is_some() {
        assert_eq!(sim, real("nan ne", &ll, b""));
    } else {
        not_run(CLANG, "expected_disagreement_float_ne_on_nan_23613");
    }
}

/// Negative control: the comparison notices a difference. The machine is
/// given the program with one instruction changed.
#[test]
fn a_changed_program_is_seen_to_differ() {
    let ll = edges("", &printing(&["sdiv i64 -7, 2"]));
    let other = ll.replace("sdiv", "udiv");
    assert_ne!(simulate("sdiv", &ll, b""), simulate("udiv", &other, b""));
    if compatible_clang().is_some() {
        assert_ne!(simulate("udiv", &other, b""), real("sdiv", &ll, b""));
    } else {
        not_run(CLANG, "a_changed_program_is_seen_to_differ");
    }
}

// ── SM41a: the skip line is visible ─────────────────────────────────────

#[test]
#[ignore = "run by `the_not_run_line_survives_capture`"]
fn child_reports_a_missing_tool() {
    not_run("no-such-tool", "child");
}

/// The sabotaged reporter: libtest captures this on a passing test.
#[test]
#[ignore = "run by `the_not_run_line_survives_capture`"]
fn child_reports_with_eprintln() {
    eprintln!("not-run (tool missing: no-such-tool): child");
}

#[test]
fn the_not_run_line_survives_capture() {
    let stderr_of = |test: &str| {
        let out = Command::new(std::env::current_exe().expect("this test binary"))
            .args(["--exact", test, "--ignored"])
            .output()
            .expect("spawn child");
        assert!(out.status.success(), "{test}");
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let line = "not-run (tool missing: no-such-tool): child";
    assert!(stderr_of("child_reports_a_missing_tool").contains(line));
    assert!(!stderr_of("child_reports_with_eprintln").contains(line), "capture no longer hides eprintln");
}

//! `clr-il-machine` against real CoreCLR (LANG110 SM26, SM10).
//!
//! One hand-written `.il` program exercises instructions and library shims at
//! their edges.  The same text goes to real `ilasm` + `dotnet` and to the
//! in-repo machine, and the bytes written must be equal.  This checks the
//! machine's *reading* of the specification, which its own unit tests cannot.
//!
//! Without `dotnet` or `ilasm` the comparison does not run, and says so on
//! standard error as `not-run (tool missing: …)`.

#[path = "clr_support/mod.rs"]
mod clr_support;

use clr_il_machine::{load, Host, Limits, Outcome};
use std::fmt::Write as _;
use std::process::Command;

const THIS_TEST: &str = "machine_and_dotnet_write_the_same_bytes";

const PRINT_I4: &str = "call void [System.Console]System.Console::WriteLine(int32)";
const PRINT_I8: &str = "call void [System.Console]System.Console::WriteLine(int64)";
const OUT: &str = "call class [System.Runtime]System.IO.TextWriter [System.Console]System.Console::get_Out()";
const WRITE: &str = "callvirt instance void [System.Runtime]System.IO.TextWriter::Write(string)";
const BITS: &str = "call int64 [System.Runtime]System.BitConverter::DoubleToInt64Bits(float64)";

fn r8(x: f64) -> String {
    let bytes: Vec<String> = x.to_le_bytes().iter().map(|b| format!("{b:02X}")).collect();
    format!("    ldc.r8 ({})\n", bytes.join(" "))
}

/// Doubles whose text we compare: the layout boundaries, then a fixed
/// pseudo-random walk over bit patterns.
fn doubles() -> Vec<f64> {
    let mut out = vec![
        0.0, -0.0, 1.0, 100.0, 0.1, 0.0001, 0.00001, 1.5e-7, 1e15, 1e16, 1e17, 1.5e17, -1e22,
        12_345_678_901_234_567.0, 5e-324, f64::MAX, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
        0.1 + 0.2,
    ];
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    for _ in 0..300 {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        out.push(f64::from_bits(state));
    }
    // Powers of two, where shortest round-trip digits are lopsided.
    out.extend((-1074..1024).step_by(37).map(|k: i32| {
        let bits = if k >= -1022 { ((k + 1023) as u64) << 52 } else { 1u64 << (k + 1074) };
        f64::from_bits(bits)
    }));
    out
}

fn program() -> String {
    let mut body = String::new();
    for x in doubles() {
        body.push_str(&r8(x));
        let _ = write!(
            body,
            "    stloc d\n    ldloca d\n    ldstr \"R\"\n    call class [System.Runtime]System.Globalization.CultureInfo \
             [System.Runtime]System.Globalization.CultureInfo::get_InvariantCulture()\n    call instance string \
             [System.Runtime]System.Double::ToString(string, class [System.Runtime]System.IFormatProvider)\n    \
             stloc s\n    {OUT}\n    ldloc s\n    {WRITE}\n    {OUT}\n    ldstr \"\\n\"\n    {WRITE}\n"
        );
    }
    // String escapes as `ilasm` reads them.
    let _ = write!(body, "    {OUT}\n    ldstr \"a\\rb\\tc\\\\d\\\"e\\qf\\n\"\n    {WRITE}\n");
    // NaN made by arithmetic, and every branch and comparison on NaN.
    let nan = r8(f64::NAN);
    let _ = write!(body, "{}{}    div\n    {BITS}\n    {PRINT_I8}\n", r8(0.0), r8(0.0));
    for op in ["ceq", "cgt", "clt", "cgt.un"] {
        let _ = write!(body, "{nan}{}    {op}\n    {PRINT_I4}\n", r8(1.0));
    }
    for (k, op) in ["beq", "bge", "bgt.un", "ble.un", "blt", "blt.un", "bne.un"].iter().enumerate() {
        let _ = write!(
            body,
            "{nan}{}    {op} T{k}\n    ldc.i4.0\n    {PRINT_I4}\n    br E{k}\n  T{k}:\n    ldc.i4.1\n    {PRINT_I4}\n  E{k}:\n",
            r8(1.0)
        );
    }
    // Integer edges.
    for (a, b, op) in [
        (i64::MAX, 1, "add"),
        (i64::MIN, 1, "sub"),
        (1 << 62, 4, "mul"),
        (-7, 2, "div"),
        (-7, 2, "rem"),
        (-1, 5, "xor"),
    ] {
        let _ = write!(body, "    ldc.i8 {a}\n    ldc.i8 {b}\n    {op}\n    {PRINT_I8}\n");
    }
    for (a, k, op) in [(-8, 1, "shr"), (-8, 1, "shr.un"), (3, 31, "shl")] {
        let _ = write!(body, "    ldc.i4 {a}\n    ldc.i4 {k}\n    {op}\n    {PRINT_I4}\n");
    }
    for (value, conv, print) in [
        ("ldc.i8 4294967298", "conv.i4", PRINT_I4),
        ("ldc.i4 -1", "conv.i8", PRINT_I8),
        ("ldc.i4 -1", "conv.u1", PRINT_I4),
        ("ldc.i4 -1", "conv.u2", PRINT_I4),
    ] {
        let _ = write!(body, "    {value}\n    {conv}\n    {print}\n");
    }
    for x in [-2.9, 2.9, -2_147_483_648.5] {
        let _ = write!(body, "{}    conv.ovf.i4\n    {PRINT_I4}\n", r8(x));
    }
    // Parsing: what `TryParse` accepts.
    for text in ["", " -42 ", "\\t7\\n", "4 2", "0x10", "+9", "99999999999999999999", "-9223372036854775808", "1_0"] {
        let _ = write!(
            body,
            "    ldstr \"{text}\"\n    ldloca l\n    call bool [System.Runtime]System.Int64::TryParse(string, int64&)\n    \
             {PRINT_I4}\n    ldloc l\n    {PRINT_I8}\n"
        );
    }
    // float32 arithmetic is single precision, and stays so through a local.
    let r4 = |x: f32| {
        let bytes: Vec<String> = x.to_le_bytes().iter().map(|b| format!("{b:02X}")).collect();
        format!("    ldc.r4 ({})\n", bytes.join(" "))
    };
    for op in ["add", "sub", "mul", "div", "rem"] {
        for (a, b) in [(0.1_f32, 0.2_f32), (16_777_216.0, 1.0), (1.0, 3.0), (f32::MAX, 0.5)] {
            let (a, b) = (r4(a), r4(b));
            let _ = write!(body, "{a}{b}    {op}\n    {BITS}\n    {PRINT_I8}\n");
            let _ = write!(body, "{a}    stloc f\n    ldloc f\n{b}    {op}\n    {BITS}\n    {PRINT_I8}\n");
        }
    }
    // A string[] is an object[] (array covariance).
    let _ = write!(
        body,
        "    ldc.i4 1\n    newarr object[]\n    ldc.i4.0\n    ldc.i4 1\n    \
         newarr [System.Runtime]System.String\n    stelem.ref\n"
    );
    // `CompareOrdinal` over every prefix length, both ways round: the value,
    // not only the sign.
    let alphabet: String = ('a'..='z').chain('A'..='Z').chain('0'..='9').collect();
    for n in 0..=40 {
        for extra in [1, 2, 3, 9] {
            let (short, long) = (&alphabet[..n], &alphabet[..n + extra]);
            for (a, b) in [(short, long), (long, short)] {
                let _ = write!(
                    body,
                    "    ldstr \"{a}\"\n    ldstr \"{b}\"\n    call int32 [System.Runtime]System.String::CompareOrdinal(string, string)\n    {PRINT_I4}\n"
                );
            }
        }
        // And a differing char at position `n`.
        let _ = write!(
            body,
            "    ldstr \"{0}!zz\"\n    ldstr \"{0}~\"\n    call int32 [System.Runtime]System.String::CompareOrdinal(string, string)\n    {PRINT_I4}\n",
            &alphabet[..n]
        );
    }
    for (a, b) in [
        ("ldstr \"a\"", "ldstr \"d\""),
        ("ldstr \"abcd\"", "ldstr \"a\""),
        ("ldstr \"a\"", "ldstr \"abc\""),
        ("ldnull", "ldstr \"abc\""),
        ("ldstr \"abc\"", "ldnull"),
    ] {
        let _ = write!(
            body,
            "    {a}\n    {b}\n    call int32 [System.Runtime]System.String::CompareOrdinal(string, string)\n    {PRINT_I4}\n"
        );
    }
    // Strings.
    for (args, call) in [
        ("    ldc.i4 1\n    ldc.i4 3\n", "instance string [System.Runtime]System.String::Substring(int32, int32)"),
        ("    ldc.i4 2\n", "instance string [System.Runtime]System.String::Substring(int32)"),
        ("    ldc.i4 1\n    ldc.i4 2\n", "instance string [System.Runtime]System.String::Remove(int32, int32)"),
        ("    ldc.i4 104\n", "instance string [System.Runtime]System.String::TrimStart(char)"),
        ("    ldc.i4 111\n", "instance string [System.Runtime]System.String::TrimEnd(char)"),
    ] {
        let _ = write!(body, "    ldstr \"hello\"\n{args}    callvirt {call}\n    stloc s\n    {OUT}\n    ldloc s\n    {WRITE}\n");
    }
    for (a, b) in [("a", "b"), ("b", "a"), ("ab", "a"), ("same", "same")] {
        let _ = write!(
            body,
            "    ldstr \"{a}\"\n    ldstr \"{b}\"\n    call int32 [System.Runtime]System.String::CompareOrdinal(string, string)\n    \
             call int32 [System.Runtime]System.Math::Sign(int32)\n    {PRINT_I4}\n"
        );
    }
    // A trap after buffered output.
    let _ = write!(
        body,
        "    ldstr \"Trap.Bounds\"\n    newobj instance void [System.Runtime]System.Exception::.ctor(string)\n    throw\n"
    );
    format!(
        ".assembly extern System.Runtime {{ .ver 9:0:0:0 }}\n.assembly extern System.Console {{ .ver 9:0:0:0 }}\n\
         .assembly Diff {{ }}\n.module Diff.dll\n\
         .class public auto ansi abstract sealed beforefieldinit DiffProgram extends [System.Runtime]System.Object {{\n\
         .method public static void Run() cil managed {{\n    .entrypoint\n    .maxstack 8\n    \
         .locals init (float64 d, int64 l, string s, float32 f)\n{body}  }}\n}}\n"
    )
}

#[test]
fn machine_and_dotnet_write_the_same_bytes() {
    let il = program();
    // The machine runs with or without a toolchain.
    let loaded = load(&il).unwrap_or_else(|e| panic!("machine: {e}"));
    let (mut input, mut stdout, mut stderr): (&[u8], Vec<u8>, Vec<u8>) = (b"", Vec::new(), Vec::new());
    let report = loaded.run(
        Host { stdin: &mut input, stdout: &mut stdout, stderr: &mut stderr },
        Limits { steps: 1_000_000, memory: 16 << 20, frames: 16 },
    );
    assert_eq!(report.outcome, Outcome::Threw("Trap.Bounds".to_string()), "{report:?}");

    if !clr_support::dotnet_ok() {
        clr_support::report_not_run("dotnet", THIS_TEST);
        return;
    }
    let Some(ilasm) = clr_support::find_ilasm() else {
        clr_support::report_not_run("ilasm", THIS_TEST);
        return;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let il_path = dir.path().join("Diff.il");
    std::fs::write(&il_path, &il).expect("write il");
    let dll = dir.path().join("Diff.dll");
    let asm = Command::new(ilasm)
        .arg("-exe")
        .arg(format!("-output={}", dll.display()))
        .arg(&il_path)
        .output()
        .expect("ilasm");
    assert!(asm.status.success(), "{}", String::from_utf8_lossy(&asm.stdout));
    std::fs::write(
        dir.path().join("Diff.runtimeconfig.json"),
        r#"{ "runtimeOptions": { "tfm": "net9.0", "framework": { "name": "Microsoft.NETCore.App", "version": "9.0.0" } } }"#,
    )
    .expect("runtimeconfig");
    let real = Command::new("dotnet").arg(&dll).output().expect("dotnet");
    assert!(!real.status.success());
    assert!(String::from_utf8_lossy(&real.stderr).contains("System.Exception: Trap.Bounds"));
    let ours = String::from_utf8_lossy(&stdout);
    let theirs = String::from_utf8_lossy(&real.stdout);
    for (i, (a, b)) in ours.split('\n').zip(theirs.split('\n')).enumerate() {
        assert_eq!(a, b, "line {i} differs (machine left, dotnet right)");
    }
    assert_eq!(stdout, real.stdout);
}

/// Run only by the test below, as a child process.
#[test]
#[ignore = "a child process of a_skip_is_visible_under_test_capture"]
fn reports_a_tool_that_does_not_exist() {
    clr_support::report_not_run("no-such-tool", "reports_a_tool_that_does_not_exist");
}

/// LANG110 SM41a: with libtest capturing output (no `--nocapture`), a passing
/// test's `not-run` line still reaches standard error.
#[test]
fn a_skip_is_visible_under_test_capture() {
    let child = Command::new(std::env::current_exe().expect("test binary"))
        .args(["--exact", "reports_a_tool_that_does_not_exist", "--ignored"])
        .output()
        .expect("child");
    assert!(child.status.success(), "{child:?}");
    let stderr = String::from_utf8_lossy(&child.stderr);
    let line = "not-run (tool missing: no-such-tool): reports_a_tool_that_does_not_exist\n";
    assert!(stderr.contains(line), "{stderr:?}");
}

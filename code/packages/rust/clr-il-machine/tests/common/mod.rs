//! Hand-written IL wrapped in the shape the back end emits, so a test is only
//! its instructions.  Expected values are written from ECMA-335 and .NET's
//! documentation, never from running a back end (LANG110 SM21).

#![allow(dead_code)]

use clr_il_machine::{load, Host, Limits, LoadCode, LoadError, Outcome, Report};

pub const LIMITS: Limits = Limits {
    steps: 100_000,
    memory: 1 << 20,
    frames: 64,
};

/// `ldc.r8 (…)`, the exact bytes of `x`, as the back end writes doubles.
pub fn r8(x: f64) -> String {
    let bytes: Vec<String> = x.to_le_bytes().iter().map(|b| format!("{b:02X}")).collect();
    format!("ldc.r8 ({})", bytes.join(" "))
}

pub fn r4(x: f32) -> String {
    let bytes: Vec<String> = x.to_le_bytes().iter().map(|b| format!("{b:02X}")).collect();
    format!("ldc.r4 ({})", bytes.join(" "))
}

/// Short spellings used in test bodies.
pub fn expand(body: &str) -> String {
    body.replace("{W4}", "call void [System.Console]System.Console::WriteLine(int32)")
        .replace("{W8}", "call void [System.Console]System.Console::WriteLine(int64)")
        .replace("{OUT}", "call class [System.Runtime]System.IO.TextWriter [System.Console]System.Console::get_Out()")
        .replace("{WS}", "callvirt instance void [System.Runtime]System.IO.TextWriter::Write(string)")
        .replace("{STR}", "[System.Runtime]System.String")
        .replace("{BITS}", "call int64 [System.Runtime]System.BitConverter::DoubleToInt64Bits(float64)")
        .replace("{CULTURE}", "call class [System.Runtime]System.Globalization.CultureInfo [System.Runtime]System.Globalization.CultureInfo::get_InvariantCulture()")
        .replace(';', "\n")
}

/// A module whose entry runs `body` and returns.  `members` adds fields and
/// methods.
pub fn module(body: &str, members: &str) -> String {
    format!(
        ".assembly extern System.Runtime {{ .ver 9:0:0:0 }}\n\
         .assembly extern System.Console {{ .ver 9:0:0:0 }}\n\
         .assembly t {{ }}\n\
         .module t.dll\n\
         .class public auto ansi abstract sealed beforefieldinit P extends [System.Runtime]System.Object {{\n\
         .field public static int64 G\n\
         .method public static int32 'twice'(int32 A_0) cil managed {{\n\
           ldarg 0\n ldarg 0\n add\n ret\n }}\n\
         {members}\n\
         .method public static void Run() cil managed {{\n\
           .entrypoint\n .maxstack 8\n\
           .locals init (int32 i, int64 l, float64 d, float32 f, object o, object[] a, int32[] ai, \
                         int64[] al, float64[] ad, float32[] af, uint8[] ab, string s)\n\
           {}\n\
         }}\n}}\n",
        expand(body)
    )
}

pub struct Ran {
    pub report: Report,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Load and run a whole source.
pub fn run_source(source: &str, input: &[u8], limits: Limits) -> Ran {
    let program = load(source).unwrap_or_else(|e| panic!("load: {e}\n{source}"));
    let (mut stdin, mut stdout, mut stderr) = (input, Vec::new(), Vec::new());
    let report = program.run(
        Host {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
        },
        limits,
    );
    Ran {
        report,
        stdout,
        stderr,
    }
}

/// Run a body that must complete; its stdout as text.
pub fn out(body: &str) -> String {
    let ran = run_source(&module(&format!("{body};ret"), ""), b"", LIMITS);
    assert_eq!(
        ran.report.outcome,
        Outcome::Completed,
        "{body}: {:?}",
        ran.report
    );
    String::from_utf8(ran.stdout).expect("utf-8")
}

/// Run a body and return how it ended.
pub fn ends(body: &str) -> Outcome {
    run_source(&module(&format!("{body};ret"), ""), b"", LIMITS)
        .report
        .outcome
}

/// The load error of a body that must not load.
pub fn refused(body: &str) -> LoadError {
    load(&module(body, "")).map(|_| ()).expect_err(body)
}

pub fn code(body: &str) -> LoadCode {
    match refused(body) {
        LoadError::Rejected { code, .. } => code,
        other => panic!("{body}: {other}"),
    }
}

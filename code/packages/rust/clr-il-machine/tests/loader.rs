//! Every load check has a source it rejects (LANG110 SM23), and the run
//! limits, traps and streams behave as declared.

mod common;

use clr_il_machine::{load, Fault, LimitKind, Limits, LoadCode, LoadError, Outcome};
use common::{code, module, refused, run_source, LIMITS};

fn rejected(source: &str) -> LoadCode {
    match load(source).map(|_| ()).expect_err(source) {
        LoadError::Rejected { code, .. } => code,
        other => panic!("{other}"),
    }
}

fn unmodelled(source: &str) -> String {
    match load(source).map(|_| ()).expect_err(source) {
        LoadError::Unmodelled { what, .. } => what,
        other => panic!("{other}"),
    }
}

#[test]
fn stack_checks() {
    assert_eq!(code("add;ret"), LoadCode::StackUnderflow);
    assert_eq!(code("ldc.i4 1;ret"), LoadCode::TypeMismatch);
    // Two paths reach `J` with different depths, then different types.
    assert_eq!(
        code("ldc.i4 1;brtrue J;ldc.i4 1;J:;ret"),
        LoadCode::StackDisagreement
    );
    assert_eq!(
        code("ldc.i4 1;ldc.i4 1;brtrue J;pop;ldc.i8 1;J:;pop;ret"),
        LoadCode::StackDisagreement
    );
    // Null and a string merge to string; a string and an array to object.
    assert!(load(&module(
        "ldnull;ldc.i4 1;brtrue J;pop;ldstr \"\";J:;stloc s;ret",
        ""
    ))
    .is_ok());
    assert_eq!(
        code("ldstr \"\";ldc.i4 1;brtrue J;pop;ldloc a;J:;stloc s;ret"),
        LoadCode::TypeMismatch
    );
    assert_eq!(code("ldc.i4 1"), LoadCode::FallsOffEnd);
    assert_eq!(code(""), LoadCode::FallsOffEnd);
    assert_eq!(code("ret;L:"), LoadCode::FallsOffEnd);
}

/// SM07: code nothing reaches is checked too.
#[test]
fn unreachable_code_is_verified() {
    assert_eq!(code("ret;add;ret"), LoadCode::StackUnderflow);
    assert_eq!(code("ret;ldc.i4 1"), LoadCode::FallsOffEnd);
}

#[test]
fn ilasm_defaults() {
    // No `.maxstack` means 8.
    let method = |n: usize| {
        let body = format!("{}{}ret", "ldc.i4 1\n".repeat(n), "pop\n".repeat(n));
        module(
            "ret",
            &format!(".method private static void m() cil managed {{\n{body}\n}}"),
        )
    };
    assert!(load(&method(8)).is_ok());
    assert_eq!(rejected(&method(9)), LoadCode::StackOverflow);
    // `.locals` without `init` is not verifiable.
    let m = ".method private static void m() cil managed { .locals (int32 a)\n ret }";
    assert_eq!(rejected(&module("ret", m)), LoadCode::UninitialisedLocals);
    // A keyword cannot be a bare name; quoted it can.
    let named = |n: &str| {
        module(
            "ret",
            &format!(".method public static void {n}() cil managed {{ ret }}"),
        )
    };
    assert_eq!(rejected(&named("neg")), LoadCode::Syntax);
    assert!(load(&named("'neg'")).is_ok());
}

#[test]
fn names_and_members() {
    assert_eq!(code("L:;L:;ret"), LoadCode::Duplicate);
    assert_eq!(
        rejected(&module("ret", ".field public static int32 G")),
        LoadCode::Duplicate
    );
    let twice = ".method public static int32 'twice'(int32 a) cil managed { ldarg 0\n ret }";
    assert_eq!(rejected(&module("ret", twice)), LoadCode::Duplicate);
    let second = ".method public static void Other() cil managed { .entrypoint\n ret }";
    assert_eq!(rejected(&module("ret", second)), LoadCode::BadEntryPoint);
    let source = module("ret", "").replace(".entrypoint", "");
    assert_eq!(rejected(&source), LoadCode::BadEntryPoint);
    assert_eq!(code("call void P::nothing();ret"), LoadCode::UnknownMember);
    assert_eq!(
        code("call int64 P::'twice'(int32);pop;ret"),
        LoadCode::UnknownMember
    );
    assert_eq!(
        code("newarr [Other]System.Byte;pop;ret"),
        LoadCode::UnknownMember
    );
    assert_eq!(
        code("callvirt void [System.Console]System.Console::Write(int64);ret"),
        LoadCode::Syntax
    );
}

#[test]
fn text_errors() {
    for bad in [
        "ldstr \"open",
        "ldstr #;pop",
        "ldstr 5;pop",
        "ldc.i4 five;pop",
    ] {
        assert_eq!(code(&format!("{bad};ret")), LoadCode::Syntax, "{bad}");
    }
    assert_eq!(rejected(""), LoadCode::Syntax);
    assert_eq!(rejected(".assembly t { }"), LoadCode::Syntax);
}

/// SM13: outside the subset is `Unmodelled`, never skipped.
#[test]
fn outside_the_subset_is_unmodelled() {
    for body in [
        "dup;ret",
        "br.s L;L:;ret",
        ".try;ret",
        "call void [System.Console]System.Console::Beep();ret",
        "call void [System.Console]System.Console::WriteLine(string);ret",
        "box [System.Runtime]System.Int64;ret",
        "castclass [System.Runtime]System.String;ret",
        "newarr [System.Runtime]System.Decimal;ret",
        "ldstr \"\\101\";ret",
        "ldstr \"\\a\";ret",
        "ldstr \"\\b\";ret",
        "ldstr \"\\f\";ret",
        "ldstr \"\\v\";ret",
        "ldstr \"a\" + \"b\";ret",
        "ldc.r8 1.5;pop;ret",
        "ldc.r8 1e+10;pop;ret",
        "ldc.r4 float32(0x3F800000);pop;ret",
        "/* note */;ret",
    ] {
        assert!(
            matches!(refused(body), LoadError::Unmodelled { .. }),
            "{body}: {}",
            refused(body)
        );
    }
    assert!(unmodelled(".class interface x { }").contains("class without"));
    assert!(unmodelled(".custom x").contains(".custom"));
    assert!(unmodelled(&module("ret", ".property int32 X")).contains(".property"));
    assert!(unmodelled(&" ".repeat(5 << 20)).contains("4 MiB"));
}

/// Valid IL we do not support must not read as invalid IL.
#[test]
fn valid_but_unsupported_declarations_are_unmodelled() {
    for members in [
        ".method public hidebysig static void m() cil managed { ret }",
        ".method public static hidebysig void m() cil managed { ret }",
        ".method public virtual void m() cil managed { ret }",
        ".method public static void m() runtime managed { ret }",
        ".field public static literal int32 K",
    ] {
        assert!(unmodelled(&module("ret", members)).contains("attribute"), "{members}");
    }
    let main = |from: &str, to: &str| module("ret", "").replace(from, to);
    for source in [
        main("static void Run()", "static int32 Run()"),
        main("static void Run()", "static void Run(string[] a)"),
    ] {
        assert!(unmodelled(&source).contains("entry point"), "{source}");
    }
    let wrong = main("static void Run()", "static void Run(int32 a)");
    assert_eq!(rejected(&wrong), LoadCode::BadEntryPoint);
}

/// As `ilasm` 9: a bare `[A]T` is an instruction operand, not a signature type.
#[test]
fn a_library_type_in_a_signature_needs_class() {
    let sys = "[System.Runtime]System";
    let locals = |t: &str| {
        module("ret", &format!(".method public static void m() cil managed {{ .locals init ({t} s)\n ret }}"))
    };
    assert!(load(&locals(&format!("class {sys}.String[]"))).is_ok());
    assert_eq!(rejected(&locals(&format!("{sys}.String"))), LoadCode::Syntax);
    assert!(load(&module(&format!("ldc.i4 1;newarr {sys}.Object;pop;ret"), "")).is_ok());
    assert_eq!(code(&format!("ldc.i4 1;newarr {sys}.Object[];pop;ret")), LoadCode::Syntax);
}

#[test]
fn errors_name_the_method_and_line() {
    let text = refused("add;ret").to_string();
    assert!(
        text.contains("method `Run`") && text.starts_with("line "),
        "{text}"
    );
    assert!(refused("dup;ret")
        .to_string()
        .contains("unmodelled: instruction `dup`"));
}

#[test]
fn limits_are_typed() {
    let spin = module("L:;br L", "");
    let ran = run_source(
        &spin,
        b"",
        Limits {
            steps: 10,
            ..LIMITS
        },
    );
    assert_eq!(ran.report.outcome, Outcome::Limit(LimitKind::Steps));
    assert_eq!(ran.report.steps, 10);

    let hog = module(
        "ldc.i4 2147483647;newarr [System.Runtime]System.Int64;pop;ret",
        "",
    );
    assert_eq!(
        run_source(&hog, b"", LIMITS).report.outcome,
        Outcome::Limit(LimitKind::Memory)
    );

    let deep = ".method public static void 'down'() cil managed { call void P::'down'()\n ret }";
    let ran = run_source(&module("call void P::'down'();ret", deep), b"", LIMITS);
    assert_eq!(ran.report.outcome, Outcome::Limit(LimitKind::Frames));
    assert_eq!(ran.report.method, "down");
}

/// Each frame pays for the evaluation stack it may fill.
#[test]
fn a_frame_charges_its_evaluation_stack() {
    let limits = Limits {
        memory: 8 << 10,
        ..LIMITS
    };
    let run = |n: usize| {
        let m = format!(".method private static void m() cil managed {{\n.maxstack {n}\n ret\n }}");
        run_source(&module("call void P::m();ret", &m), b"", limits)
            .report
            .outcome
    };
    assert_eq!(run(8), Outcome::Completed);
    assert_eq!(run(4096), Outcome::Limit(LimitKind::Memory));
}

/// How the back end emits a trap: flush, `newobj Exception(kind)`, `throw`.
/// Output written first is kept.
#[test]
fn a_trap_is_the_thrown_message() {
    let body = "ldc.i4 1;{W4};{OUT};callvirt instance void [System.Runtime]System.IO.TextWriter::Flush();\
                ldstr \"Trap.DivZero\";newobj instance void [System.Runtime]System.Exception::.ctor(string);throw";
    let ran = run_source(&module(body, ""), b"", LIMITS);
    assert_eq!(ran.report.outcome, Outcome::Threw("Trap.DivZero".into()));
    assert_eq!(ran.stdout, b"1\n");
}

/// A platform fault is never a trap.
#[test]
fn a_platform_fault_is_not_a_trap() {
    let ran = run_source(&module("ldc.i4 1;ldc.i4.0;div;pop;ret", ""), b"", LIMITS);
    assert_eq!(ran.report.outcome, Outcome::Fault(Fault::DivideByZero));
}

/// LANG110 SM20: the machine shares no code with the back end, because it has
/// no dependency of any kind.
#[test]
fn the_machine_depends_on_nothing() {
    let manifest = include_str!("../Cargo.toml");
    let after = manifest.split_once("[dependencies]").expect("section").1;
    assert!(
        after
            .lines()
            .all(|l| l.trim().is_empty() || l.starts_with('#')),
        "{after}"
    );
    assert_eq!(manifest.matches("dependencies]").count(), 1);
}

/// Literals are interned, as the runtime does.
#[test]
fn a_literal_is_one_object() {
    assert_eq!(common::out("ldstr \"x\";ldstr \"x\";ceq;{W4}"), "1\n");
}

/// A deep stack held over a long method is refused, not allocated.
#[test]
fn verifier_memory_is_bounded() {
    let body = format!(
        "{}{}{}ret",
        "ldc.i4 1\n".repeat(2000),
        "ldc.i4 1\npop\n".repeat(1000),
        "pop\n".repeat(2000)
    );
    let m = format!(".method private static void m() cil managed {{\n.maxstack 4096\n{body}\n}}");
    assert!(unmodelled(&module("ret", &m)).contains("verifier stack slots"));
}

/// A managed pointer must not leave the frame it points into. A byref static
/// field or a byref return would let a later `stind.i4` or `TryParse` write
/// into a newer frame at the same depth.
#[test]
fn a_byref_cannot_escape_its_frame() {
    let with = |body: &str, members: &str| rejected(&module(body, members));
    let field = ".field public static int32& P";
    assert_eq!(with("ret", field), LoadCode::BadType);
    // The whole attack: park a local's address, then write through it.
    assert_eq!(
        with("ldloca i;stsfld int32& P::P;ret", field),
        LoadCode::BadType
    );
    let returns = ".method public static int32& r() cil managed { .locals init (int32 x)\n ldloca x\n ret }";
    assert_eq!(with("ret", returns), LoadCode::BadType);
    // `void` is a return type and nothing else.
    for members in [
        ".field public static void V",
        ".field public static void[] V",
        ".method public static void[] r() cil managed { ldnull\n ret }",
        ".method public static void r(void& a) cil managed { ret }",
    ] {
        assert_eq!(with("ret", members), LoadCode::BadType, "{members}");
    }
    // Every other way out is a type error in the verifier.
    for body in [
        "ldloca i;stsfld int64 P::G;ret",
        "ldloca i;stloc o;ret",
        "ldloca i;box [System.Runtime]System.Int32;pop;ret",
        "ldc.i4 1;newarr [System.Runtime]System.Object;ldc.i4.0;ldloca i;stelem.ref;ret",
        "ldc.i4 1;newarr [System.Runtime]System.Int32;ldc.i4.0;ldloca i;stelem.i4;ret",
    ] {
        assert_eq!(code(body), LoadCode::TypeMismatch, "{body}");
    }
    let returns = ".method public static int32 r() cil managed { .locals init (int32 x)\n ldloca x\n ret }";
    assert_eq!(with("ret", returns), LoadCode::TypeMismatch);
    // A byref parameter stays legal: the back end passes one down.
    let down = ".method public static void w(int32& p) cil managed { ldarg 0\n ldc.i4 7\n stind.i4\n ret }";
    let ran = run_source(
        &module("ldloca i;call void P::w(int32&);ldloc i;{W4};ret", down),
        b"",
        LIMITS,
    );
    assert_eq!(ran.stdout, b"7\n");
}

//! One row per modelled instruction form (LANG110 SM21): what it computes,
//! and one thing a wrong implementation or a wrong program gets wrong.  The
//! last test fails if a form has no row (SM22).

mod common;

use clr_il_machine::{Fault, LoadCode, Outcome, FORMS};
use common::{code, ends, out, r4, r8};
use std::collections::BTreeSet;

/// The negative half of a row.
enum Bad {
    /// The loader refuses this body with this code.
    Load(String, LoadCode),
    /// It loads, then ends with this platform fault.
    Faults(String, Fault),
    /// It loads and prints this: the boundary value.
    Prints(String, &'static str),
}

struct Row {
    form: &'static str,
    body: String,
    prints: &'static str,
    bad: Bad,
}

fn row(form: &'static str, body: impl Into<String>, prints: &'static str, bad: Bad) -> Row {
    Row {
        form,
        body: body.into(),
        prints,
        bad,
    }
}

fn load(body: impl Into<String>, c: LoadCode) -> Bad {
    Bad::Load(body.into(), c)
}

fn faults(body: impl Into<String>, f: Fault) -> Bad {
    Bad::Faults(body.into(), f)
}

fn prints(body: impl Into<String>, p: &'static str) -> Bad {
    Bad::Prints(body.into(), p)
}

use LoadCode::{BadIndex, StackUnderflow, TypeMismatch, UnknownLabel, UnknownMember};

fn binary(op: &str, a: i32, b: i32) -> String {
    format!("ldc.i4 {a};ldc.i4 {b};{op};{{W4}}")
}

fn binary8(op: &str, a: i64, b: i64) -> String {
    format!("ldc.i8 {a};ldc.i8 {b};{op};{{W8}}")
}

/// `OUT:1` when the branch is taken, `OUT:0` when not.
fn branch(op: &str, a: &str, b: &str) -> String {
    format!("{a};{b};{op} T;ldc.i4.0;{{W4}};br E;T:;ldc.i4.1;{{W4}};E:")
}

fn i4(n: i64) -> String {
    format!("ldc.i4 {n}")
}

/// Two incompatible operands: int32 and int64.
fn mixed(op: &str) -> Bad {
    load(format!("ldc.i4 1;ldc.i8 1;{op};pop;ret"), TypeMismatch)
}

fn arithmetic() -> Vec<Row> {
    vec![
        row(
            "add",
            binary8("add", i64::MAX, 1),
            "-9223372036854775808\n",
            mixed("add"),
        ),
        row(
            "sub",
            binary("sub", i32::MIN, 1),
            "2147483647\n",
            mixed("sub"),
        ),
        row("mul", binary8("mul", 1 << 62, 4), "0\n", mixed("mul")),
        row(
            "div",
            binary("div", -7, 2),
            "-3\n",
            faults(binary("div", 1, 0), Fault::DivideByZero),
        ),
        row(
            "rem",
            binary("rem", -7, 2),
            "-1\n",
            faults(binary8("rem", i64::MIN, -1), Fault::Overflow),
        ),
        row(
            "and",
            binary("and", 12, 10),
            "8\n",
            load(format!("{};{};and;pop;ret", r8(1.0), r8(1.0)), TypeMismatch),
        ),
        row("or", binary("or", 12, 10), "14\n", mixed("or")),
        row("xor", binary8("xor", -1, 5), "-6\n", mixed("xor")),
        row(
            "add.ovf",
            binary("add.ovf", 2, 3),
            "5\n",
            faults(binary("add.ovf", i32::MAX, 1), Fault::Overflow),
        ),
        row(
            "sub.ovf",
            binary("sub.ovf", 2, 3),
            "-1\n",
            faults(binary8("sub.ovf", i64::MIN, 1), Fault::Overflow),
        ),
        row(
            "mul.ovf",
            binary("mul.ovf", 6, 7),
            "42\n",
            faults(binary8("mul.ovf", 1 << 62, 4), Fault::Overflow),
        ),
        row(
            "shl",
            "ldc.i8 1;ldc.i4 62;shl;{W8}",
            "4611686018427387904\n",
            faults("ldc.i4 1;ldc.i4 32;shl;pop", Fault::Unspecified),
        ),
        row(
            "shr",
            "ldc.i4 -8;ldc.i4 1;shr;{W4}",
            "-4\n",
            load("ldc.i4 1;ldc.i8 1;shr;pop;ret", TypeMismatch),
        ),
        row(
            "shr.un",
            "ldc.i8 -1;ldc.i4.s 63;shr.un;{W8}",
            "1\n",
            prints("ldc.i4 -1;ldc.i4 28;shr.un;{W4}", "15\n"),
        ),
        row(
            "neg",
            "ldc.i4 5;neg;{W4}",
            "-5\n",
            prints(
                format!("ldc.i8 {};neg;{{W8}}", i64::MIN),
                "-9223372036854775808\n",
            ),
        ),
        row(
            "not",
            "ldc.i4 0;not;{W4}",
            "-1\n",
            load(format!("{};not;pop;ret", r8(0.0)), TypeMismatch),
        ),
    ]
}

fn comparisons_and_branches() -> Vec<Row> {
    let nan = r8(f64::NAN);
    let one = r8(1.0);
    vec![
        row(
            "ceq",
            binary("ceq", 3, 3),
            "1\n",
            prints(format!("{nan};{nan};ceq;{{W4}}"), "0\n"),
        ),
        row(
            "cgt",
            binary("cgt", -1, 1),
            "0\n",
            prints(format!("{nan};{one};cgt;{{W4}}"), "0\n"),
        ),
        // Unsigned: -1 is the largest value.  On floats, unordered is true.
        row(
            "cgt.un",
            binary8("cgt.un", -1, 1).replace("{W8}", "{W4}"),
            "1\n",
            prints("ldstr \"x\";ldnull;cgt.un;{W4}", "1\n"),
        ),
        row(
            "clt",
            binary("clt", -1, 1),
            "1\n",
            load("ldstr \"a\";ldstr \"b\";clt;pop;ret", TypeMismatch),
        ),
        row(
            "br",
            "br E;ldc.i4 9;{W4};E:;ldc.i4 1;{W4}",
            "1\n",
            load("br nowhere;ret", UnknownLabel),
        ),
        row(
            "brtrue",
            "ldstr \"x\";brtrue T;ret;T:;ldc.i4 1;{W4}",
            "1\n",
            load("brtrue T;T:;ret", StackUnderflow),
        ),
        row(
            "brfalse",
            "ldnull;brfalse T;ret;T:;ldc.i4 1;{W4}",
            "1\n",
            load(format!("{one};brfalse T;T:;ret"), TypeMismatch),
        ),
        row(
            "beq",
            branch("beq", &i4(2), &i4(2)),
            "1\n",
            prints(branch("beq", &nan, &nan), "0\n"),
        ),
        row(
            "bge",
            branch("bge", &i4(2), &i4(2)),
            "1\n",
            prints(branch("bge", &nan, &one), "0\n"),
        ),
        row(
            "bgt.un",
            branch("bgt.un", &i4(-1), &i4(1)),
            "1\n",
            prints(branch("bgt.un", &nan, &one), "1\n"),
        ),
        row(
            "ble.un",
            branch("ble.un", &i4(1), &i4(-1)),
            "1\n",
            prints(branch("ble.un", &nan, &one), "1\n"),
        ),
        row(
            "blt",
            branch("blt", &i4(-1), &i4(1)),
            "1\n",
            prints(branch("blt", &nan, &one), "0\n"),
        ),
        row(
            "blt.un",
            branch("blt.un", &i4(-1), &i4(1)),
            "0\n",
            prints(branch("blt.un", &nan, &one), "1\n"),
        ),
        row(
            "bne.un",
            branch("bne.un", &i4(1), &i4(1)),
            "0\n",
            prints(branch("bne.un", &nan, &nan), "1\n"),
        ),
    ]
}

fn loads_stores_and_constants() -> Vec<Row> {
    vec![
        row("ldc.i4", "ldc.i4 0xFF;{W4}", "255\n", load("ldc.i4 4294967296;pop;ret", LoadCode::Syntax)),
        row("ldc.i4.0", "ldc.i4.0;{W4}", "0\n", load("ldc.i4.0;{W8};ret", TypeMismatch)),
        row("ldc.i4.1", "ldc.i4.1;{W4}", "1\n", load("ldc.i4.1;{W8};ret", TypeMismatch)),
        row("ldc.i4.2", "ldc.i4.2;{W4}", "2\n", load("ldc.i4.2;{W8};ret", TypeMismatch)),
        row("ldc.i4.m1", "ldc.i4.m1;{W4}", "-1\n", load("ldc.i4.m1;{W8};ret", TypeMismatch)),
        row("ldc.i4.s", "ldc.i4.s -128;{W4}", "-128\n", load("ldc.i4.s 128;pop;ret", LoadCode::Syntax)),
        row("ldc.i8", "ldc.i8 -9223372036854775808;{W8}", "-9223372036854775808\n",
            load("ldc.i8 1;{W4};ret", TypeMismatch)),
        row("ldc.r4", format!("{};conv.i4;{{W4}}", r4(2.5)), "2\n", load("ldc.r4 (00 00);pop;ret", LoadCode::Syntax)),
        row("ldc.r8", format!("{};{{BITS}};{{W8}}", r8(-0.0)), "-9223372036854775808\n",
            load("ldc.r8 (00);pop;ret", LoadCode::Syntax)),
        row("ldstr", "{OUT};ldstr \"a\\tb\";{WS}", "a\tb", load("ldstr bytearray (41);pop;ret", LoadCode::Syntax)),
        row("ldnull", "ldnull;ldnull;ceq;{W4}", "1\n", load("ldnull;ldc.i4 1;add;pop;ret", TypeMismatch)),
        row("ldloc", "ldloc l;{W8}", "0\n", load("ldloc nothing;pop;ret", LoadCode::Syntax).or_index()),
        row("stloc", "ldc.i4 7;stloc i;ldloc i;{W4}", "7\n", load("ldc.i8 7;stloc i;ret", TypeMismatch)),
        row("ldloca",
            "ldloca d;ldstr \"R\";{CULTURE};call instance string [System.Runtime]System.Double::ToString(string, class [System.Runtime]System.IFormatProvider);stloc s;{OUT};ldloc s;{WS}",
            "0", load("ldloca d;{W8};ret", TypeMismatch)),
        row("ldarg", "ldc.i4 4;call int32 P::'twice'(int32);{W4}", "8\n", load("ldarg 0;pop;ret", BadIndex)),
        row("starg", "ldc.i4 4;call int32 P::'twice'(int32);{W4}", "8\n", load("ldc.i4 1;starg 0;ret", BadIndex)),
        row("ldsfld", "ldsfld int64 P::G;{W8}", "0\n", load("ldsfld int64 P::H;pop;ret", UnknownMember)),
        row("stsfld", "ldc.i8 5;stsfld int64 P::G;ldsfld int64 P::G;{W8}", "5\n",
            load("ldc.i4 5;stsfld int64 P::G;ret", TypeMismatch)),
        row("pop", "ldc.i4 1;pop;ldc.i4 2;{W4}", "2\n", load("pop;ret", StackUnderflow)),
    ]
}

trait OrIndex {
    fn or_index(self) -> Bad;
}

/// An undeclared local name is a bad index, not bad syntax.
impl OrIndex for Bad {
    fn or_index(self) -> Bad {
        match self {
            Bad::Load(body, _) => Bad::Load(body, BadIndex),
            other => other,
        }
    }
}

fn conversions() -> Vec<Row> {
    vec![
        row(
            "conv.i4",
            "ldc.i8 4294967298;conv.i4;{W4}",
            "2\n",
            faults(format!("{};conv.i4;pop", r8(1e30)), Fault::Unspecified),
        ),
        row(
            "conv.i8",
            "ldc.i4 -1;conv.i8;{W8}",
            "-1\n",
            load("ldstr \"1\";conv.i8;pop;ret", TypeMismatch),
        ),
        row(
            "conv.u1",
            "ldc.i4 257;conv.u1;{W4}",
            "1\n",
            prints("ldc.i4 -1;conv.u1;{W4}", "255\n"),
        ),
        row(
            "conv.u2",
            "ldc.i4 65537;conv.u2;{W4}",
            "1\n",
            prints("ldc.i4 -1;conv.u2;{W4}", "65535\n"),
        ),
        row(
            "conv.r8",
            "ldc.i4 -3;conv.r8;{BITS};{W8}",
            "-4609434218613702656\n",
            load("ldnull;conv.r8;pop;ret", TypeMismatch),
        ),
        row(
            "conv.ovf.i4",
            format!("{};conv.ovf.i4;{{W4}}", r8(-2147483648.5)),
            "-2147483648\n",
            faults(
                format!("{};conv.ovf.i4;pop", r8(2147483648.0)),
                Fault::Overflow,
            ),
        ),
        row(
            "conv.ovf.i8",
            format!("{};conv.ovf.i8;{{W8}}", r8(-9223372036854775808.0)),
            "-9223372036854775808\n",
            faults(format!("{};conv.ovf.i8;pop", r8(f64::NAN)), Fault::Overflow),
        ),
    ]
}

fn array(kind: &str, newarr: &str, value: &str, show: &str) -> String {
    format!("ldc.i4 2;newarr {newarr};stloc {kind};ldloc {kind};ldc.i4 1;{value};{show}")
}

fn element(local: &str, ty: &str, value: &str, st: &str, ld: &str, show: &str) -> String {
    array(
        local,
        ty,
        value,
        &format!("{st};ldloc {local};ldc.i4 1;{ld};{show}"),
    )
}

fn objects_and_arrays() -> Vec<Row> {
    const BYTE: &str = "[System.Runtime]System.Byte";
    const I4: &str = "[System.Runtime]System.Int32";
    const I8: &str = "[System.Runtime]System.Int64";
    const R4: &str = "[System.Runtime]System.Single";
    const R8: &str = "[System.Runtime]System.Double";
    const OBJ: &str = "[System.Runtime]System.Object";
    let objects = element(
        "a",
        OBJ,
        "ldstr \"z\"",
        "stelem.ref",
        "ldelem.ref",
        "brtrue T;ret;T:;ldc.i4 1;{W4}",
    );
    let out_of_range = |local: &str, ty: &str, ld: &str| {
        faults(
            format!("ldc.i4 1;newarr {ty};stloc {local};ldloc {local};ldc.i4 -1;{ld};pop"),
            Fault::IndexOutOfRange,
        )
    };
    let wrong_width = |local: &str, ty: &str, ld: &str| {
        load(
            format!("ldc.i4 1;newarr {ty};stloc {local};ldloc {local};ldc.i4.0;{ld};pop;ret"),
            TypeMismatch,
        )
    };
    vec![
        row("newarr", format!("ldc.i4 3;newarr {OBJ};ldlen;conv.i4;{{W4}}"), "3\n",
            faults(format!("ldc.i4 -1;newarr {OBJ};pop"), Fault::Overflow)),
        row("ldlen", format!("ldc.i4 0;newarr {BYTE};ldlen;conv.i8;{{W8}}"), "0\n",
            faults("ldnull;ldlen;pop", Fault::NullReference)),
        row("ldelem.ref", objects.clone(), "1\n", out_of_range("a", OBJ, "ldelem.ref")),
        row("stelem.ref", objects, "1\n",
            faults("ldc.i4 1;newarr [System.Runtime]System.String;stloc a;ldloc a;ldc.i4.0;ldc.i4 1;box [System.Runtime]System.Int32;stelem.ref", Fault::ArrayTypeMismatch)),
        // The byte keeps the low 8 bits and reads back zero-extended.
        row("stelem.i1", element("ab", BYTE, "ldc.i4 -1", "stelem.i1", "ldelem.u1", "{W4}"), "255\n",
            wrong_width("ai", I4, "ldelem.u1")),
        row("ldelem.u1", element("ab", BYTE, "ldc.i4 456", "stelem.i1", "ldelem.u1", "{W4}"), "200\n",
            out_of_range("ab", BYTE, "ldelem.u1")),
        row("stelem.i4", element("ai", I4, "ldc.i4 -9", "stelem.i4", "ldelem.i4", "{W4}"), "-9\n",
            load(array("al", I8, "ldc.i4 1", "stelem.i4;ret"), TypeMismatch)),
        row("ldelem.i4", element("ai", I4, "ldc.i4 6", "stelem.i4", "ldelem.i4", "{W4}"), "6\n",
            wrong_width("al", I8, "ldelem.i4")),
        row("stelem.i8", element("al", I8, "ldc.i8 -9", "stelem.i8", "ldelem.i8", "{W8}"), "-9\n",
            load(array("al", I8, "ldc.i4 1", "stelem.i8;ret"), TypeMismatch)),
        row("ldelem.i8", element("al", I8, "ldc.i8 6", "stelem.i8", "ldelem.i8", "{W8}"), "6\n",
            wrong_width("ai", I4, "ldelem.i8")),
        // A float32 element rounds: 0.1 reads back as the nearest float.
        row("stelem.r4", element("af", R4, &r8(0.1), "stelem.r4", "ldelem.r4", "{BITS};{W8}"), "4591870180174331904\n",
            wrong_width("ad", R8, "ldelem.r4")),
        row("ldelem.r4", element("af", R4, &r4(1.0), "stelem.r4", "ldelem.r4", "conv.i4;{W4}"), "1\n",
            out_of_range("af", R4, "ldelem.r4")),
        row("stelem.r8", element("ad", R8, &r8(2.0), "stelem.r8", "ldelem.r8", "conv.i4;{W4}"), "2\n",
            load(array("ad", R8, "ldc.i4 1", "stelem.r8;ret"), TypeMismatch)),
        row("ldelem.r8", element("ad", R8, &r8(3.0), "stelem.r8", "ldelem.r8", "conv.i4;{W4}"), "3\n",
            out_of_range("ad", R8, "ldelem.r8")),
        row("box", "ldc.i4 5;box [System.Runtime]System.Int32;unbox.any [System.Runtime]System.Int32;{W4}", "5\n",
            load("ldc.i8 5;box [System.Runtime]System.Int32;pop;ret", TypeMismatch)),
        row("unbox.any", "ldc.i4 8;box [System.Runtime]System.Int32;unbox.any [System.Runtime]System.Int32;{W4}", "8\n",
            faults("ldstr \"5\";unbox.any [System.Runtime]System.Int32;pop", Fault::InvalidCast)),
        row("castclass", "ldc.i4 2;newarr [System.Runtime]System.Object;stloc o;ldloc o;castclass object[];ldlen;conv.i4;{W4}", "2\n",
            faults("ldstr \"x\";castclass object[];pop", Fault::InvalidCast)),
        row("isinst", "ldstr \"x\";isinst object[];ldnull;ceq;{W4}", "1\n",
            prints("ldnull;isinst object[];ldnull;ceq;{W4}", "1\n")),
        row("stind.i4",
            "ldloca i;ldc.i4 3;stind.i4;ldloc i;{W4}", "3\n",
            load("ldloca l;ldc.i4 3;stind.i4;ret", TypeMismatch)),
    ]
}

fn calls_and_throws() -> Vec<Row> {
    vec![
        row("call", "ldc.i4 21;call int32 P::'twice'(int32);{W4}", "42\n",
            load("ldc.i8 21;call int32 P::'twice'(int32);pop;ret", TypeMismatch)),
        row("callvirt", "ldstr \"abc\";callvirt instance int32 {STR}::get_Length();{W4}", "3\n",
            faults("ldnull;callvirt instance int32 {STR}::get_Length();pop", Fault::NullReference)),
        row("newobj", "ldstr \"m\";newobj instance void [System.Runtime]System.Exception::.ctor(string);pop;ldc.i4 1;{W4}", "1\n",
            load("ldc.i4 1;newobj instance void [System.Runtime]System.Exception::.ctor(string);pop;ret", TypeMismatch)),
        row("throw", "br E;ldstr \"m\";newobj instance void [System.Runtime]System.Exception::.ctor(string);throw;E:;ldc.i4 1;{W4}", "1\n",
            faults("ldnull;throw", Fault::NullReference)),
        row("ret", "ldc.i4 1;{W4}", "1\n", load("ldc.i4 1;ret", TypeMismatch)),
    ]
}

fn rows() -> Vec<Row> {
    let mut rows = arithmetic();
    rows.extend(comparisons_and_branches());
    rows.extend(loads_stores_and_constants());
    rows.extend(conversions());
    rows.extend(objects_and_arrays());
    rows.extend(calls_and_throws());
    rows
}

#[test]
fn every_form_computes_its_result() {
    for r in rows() {
        assert_eq!(out(&r.body), r.prints, "{}: {}", r.form, r.body);
    }
}

#[test]
fn every_form_has_a_negative_that_holds() {
    for r in rows() {
        match r.bad {
            Bad::Load(body, want) => assert_eq!(code(&body), want, "{}: {body}", r.form),
            Bad::Faults(body, fault) => {
                assert_eq!(ends(&body), Outcome::Fault(fault), "{}: {body}", r.form)
            }
            Bad::Prints(body, want) => assert_eq!(out(&body), want, "{}: {body}", r.form),
        }
    }
}

/// SM22: the committed form table and the tested forms are the same set.
#[test]
fn every_modelled_form_has_a_row() {
    let tested: BTreeSet<&str> = rows().iter().map(|r| r.form).collect();
    let modelled: BTreeSet<&str> = FORMS.iter().copied().collect();
    assert_eq!(tested, modelled);
    assert_eq!(FORMS.len(), modelled.len(), "duplicate form");
}

/// `float32 op float32` is rounded to single; a `float64` operand keeps
/// binary64.
#[test]
fn float32_arithmetic_is_single_precision() {
    let tenth = r4(0.1);
    let fifth = r4(0.2);
    let single = f64::from(0.1f32 + 0.2f32).to_bits() as i64;
    let double = (f64::from(0.1f32) + f64::from(0.2f32)).to_bits() as i64;
    assert_ne!(single, double);
    assert_eq!(out(&format!("{tenth};{fifth};add;{{BITS}};{{W8}}")), format!("{single}\n"));
    // Through a float32 local and a float32 array, then negated twice.
    assert_eq!(
        out(&format!("{tenth};stloc f;ldloc f;{fifth};add;neg;neg;{{BITS}};{{W8}}")),
        format!("{single}\n")
    );
    // Stored into a float64 local, the operand is a float64 from then on.
    assert_eq!(
        out(&format!("{tenth};stloc d;ldloc d;{fifth};add;{{BITS}};{{W8}}")),
        format!("{double}\n")
    );
    // 2^24 + 1 is not a single.
    let big = format!("{};{};add;{};ceq;{{W4}}", r4(16_777_216.0), r4(1.0), r4(16_777_216.0));
    assert_eq!(out(&big), "1\n");
}

/// A `string[]` is stored into an `object[][]` element (array covariance); a
/// string is not stored into a `string[][]` element.
#[test]
fn stelem_ref_follows_array_covariance() {
    let body = "ldc.i4 1;newarr object[];ldc.i4.0;ldc.i4 1;newarr string;stelem.ref";
    assert_eq!(ends(body), Outcome::Completed);
    let body = "ldc.i4 1;newarr string[];ldc.i4.0;ldstr \"s\";stelem.ref";
    assert_eq!(ends(body), Outcome::Fault(Fault::ArrayTypeMismatch));
    let body = "ldc.i4 1;newarr string[];ldc.i4.0;ldc.i4 1;newarr object;stelem.ref";
    assert_eq!(ends(body), Outcome::Fault(Fault::ArrayTypeMismatch));
}

/// `int32` against `native int`: unsigned forms are refused when sign and
/// zero extension would disagree.
#[test]
fn unsigned_compare_with_native_int() {
    let len = "ldc.i4 2;newarr [System.Runtime]System.Int32;ldlen";
    assert_eq!(out(&format!("ldc.i4 3;{len};cgt.un;{{W4}}")), "1\n");
    assert_eq!(out(&format!("ldc.i4 -1;{len};clt;{{W4}}")), "1\n");
    assert!(matches!(
        ends(&format!("ldc.i4 -1;{len};cgt.un;pop")),
        Outcome::Unmodelled(_)
    ));
}

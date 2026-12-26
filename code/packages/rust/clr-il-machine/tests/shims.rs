//! One test per library family (LANG110 SM26): bytes in, bytes out, and the
//! .NET exceptions.  The last test fails if a shim row is never called here.

mod common;

use clr_il_machine::{dotnet_round_trip, shim_names, Fault, Outcome};
use common::{ends, expand, module, out, r8, run_source, LIMITS};

const INPUT_ENCODING: &str = "call class [System.Runtime]System.Text.Encoding [System.Runtime]System.Text.Encoding::get_Latin1();\
    call void [System.Console]System.Console::set_InputEncoding(class [System.Runtime]System.Text.Encoding)";
const READ: &str = "call int32 [System.Console]System.Console::Read()";
const PEEK: &str =
    "call class [System.Runtime]System.IO.TextReader [System.Console]System.Console::get_In();\
    callvirt instance int32 [System.Runtime]System.IO.TextReader::Peek()";
const READ_LINE: &str = "call string [System.Console]System.Console::ReadLine()";
const STDOUT: &str = "call class [System.Runtime]System.IO.Stream [System.Console]System.Console::OpenStandardOutput()";
const SWRITE: &str =
    "callvirt instance void [System.Runtime]System.IO.Stream::Write(uint8[], int32, int32);\
    STDOUT;callvirt instance void [System.Runtime]System.IO.Stream::Flush()";

fn text(body: &str, input: &[u8]) -> (Vec<u8>, Outcome) {
    let ran = run_source(&module(&format!("{body};ret"), ""), input, LIMITS);
    (ran.stdout, ran.report.outcome)
}

fn show(s: &str) -> String {
    format!("stloc s;{{OUT}};ldloc s;{{WS}};{{OUT}};ldstr \"|\";{{WS}}{s}")
}

fn string_body() -> String {
    let call = |sig: &str| format!("callvirt instance {sig}");
    let substring1 = call("string {STR}::Substring(int32)");
    let substring2 = call("string {STR}::Substring(int32, int32)");
    let remove = call("string {STR}::Remove(int32, int32)");
    let trim_start = call("string {STR}::TrimStart(char)");
    let trim_end = call("string {STR}::TrimEnd(char)");
    [
        format!("ldstr \"hello\";ldc.i4 3;{substring1};{}", show("")),
        format!("ldstr \"hello\";ldc.i4 1;ldc.i4 3;{substring2};{}", show("")),
        format!("ldstr \"a.b\";ldc.i4 1;ldc.i4 1;{remove};{}", show("")),
        format!("ldstr \"00700\";ldc.i4 48;{trim_start};{}", show("")),
        format!("ldstr \"00700\";ldc.i4 48;{trim_end};{}", show("")),
        format!("ldstr \"ab\";ldnull;call string {{STR}}::Concat(string, string);{}", show("")),
        format!("ldc.i4 65;call string [System.Runtime]System.Char::ToString(char);{}", show("")),
        "ldstr \"a.b\";ldc.i4 46;callvirt instance int32 {STR}::IndexOf(char);{W4}".into(),
        "ldstr \"abcd\";callvirt instance int32 {STR}::get_Length();{W4}".into(),
        "ldstr \"a.b\";ldc.i4 1;callvirt instance char {STR}::get_Chars(int32);{W4}".into(),
        "ldstr \"ab\";ldstr \"ab\";call bool {STR}::Equals(string, string);{W4}".into(),
        "ldstr \"ab\";ldnull;call bool {STR}::Equals(string, string);{W4}".into(),
        "ldstr \"a\";ldstr \"b\";call int32 {STR}::CompareOrdinal(string, string);call int32 [System.Runtime]System.Math::Sign(int32);{W4}".into(),
    ]
    .join(";")
}

#[test]
fn string_members() {
    assert_eq!(
        out(&string_body()),
        "lo|ell|ab|700|007|ab|A|1\n4\n46\n1\n0\n-1\n"
    );
    for (body, fault) in [
        ("ldstr \"ab\";ldc.i4 2;callvirt instance char {STR}::get_Chars(int32);pop", Fault::IndexOutOfRange),
        ("ldstr \"ab\";ldc.i4 3;callvirt instance string {STR}::Substring(int32);pop", Fault::ArgumentOutOfRange),
        ("ldstr \"ab\";ldc.i4 1;ldc.i4 2;callvirt instance string {STR}::Substring(int32, int32);pop", Fault::ArgumentOutOfRange),
    ] {
        assert_eq!(ends(body), Outcome::Fault(fault), "{body}");
    }
}

/// SM17: a `bytearray` literal is UTF-16; the byte writer puts each char out
/// as one byte, for every value 0x00 to 0xFF.
#[test]
fn all_bytes_reach_stdout() {
    let units: Vec<String> = (0..=255u32).map(|b| format!("{b:02X} 00")).collect();
    let body = format!(
        "ldstr bytearray ({});stloc s;ldc.i4 256;newarr [System.Runtime]System.Byte;stloc ab;\
         L:;ldloc ab;ldloc i;ldloc s;ldloc i;callvirt instance char {{STR}}::get_Chars(int32);conv.u1;stelem.i1;\
         ldloc i;ldc.i4.1;add;stloc i;ldloc i;ldc.i4 256;blt L;\
         {STDOUT};ldloc ab;ldc.i4.0;ldc.i4 256;{}",
        units.join(" "),
        SWRITE.replace("STDOUT", STDOUT),
    );
    let (bytes, outcome) = text(&body, b"");
    assert_eq!(outcome, Outcome::Completed);
    assert_eq!(bytes, (0..=255u8).collect::<Vec<_>>());
    // A range past the array is .NET's argument check.
    let bad = format!("{STDOUT};ldc.i4 1;newarr [System.Runtime]System.Byte;ldc.i4.1;ldc.i4.1;callvirt instance void [System.Runtime]System.IO.Stream::Write(uint8[], int32, int32)");
    assert_eq!(ends(&bad), Outcome::Fault(Fault::ArgumentOutOfRange));
}

#[test]
fn input_bytes_and_end_of_input() {
    // Latin-1: each byte is its own char, then -1 for ever.
    let body = format!("{INPUT_ENCODING};{PEEK};{{W4}};{READ};{{W4}};{READ};{{W4}};{PEEK};{{W4}}");
    assert_eq!(text(&body, &[0xFF]).0, b"255\n255\n-1\n-1\n");
    // Without it only ASCII is modelled.
    assert_eq!(text(&format!("{READ};{{W4}}"), b"a").0, b"97\n");
    assert!(matches!(
        text(&format!("{READ};pop"), &[0xC3]).1,
        Outcome::Unmodelled(_)
    ));
}

#[test]
fn lines_end_at_lf_cr_or_crlf() {
    let line = format!("{READ_LINE};stloc s;{{OUT}};ldloc s;{{WS}};{{OUT}};ldstr \"|\";{{WS}}");
    let body = [line.as_str(); 4].join(";") + &format!(";{READ_LINE};ldnull;ceq;{{W4}}");
    assert_eq!(text(&body, b"a\r\nb\rc\n\n").0, b"a|b|c||1\n");
    assert_eq!(
        text(
            &format!("{READ_LINE};stloc s;{{OUT}};ldloc s;{{WS}}"),
            b"last"
        )
        .0,
        b"last"
    );
}

#[test]
fn try_parse_follows_number_styles_integer() {
    let parse = |ty: &str, local: &str, t: &str, w: &str| {
        format!("ldstr \"{t}\";ldloca {local};call bool [System.Runtime]System.{ty}::TryParse(string, {}&);{{W4}};ldloc {local};{w}", ty.to_lowercase())
    };
    let ok = parse("Int64", "l", " \\t-42 \\n", "{W8}");
    assert_eq!(out(&ok), "1\n-42\n");
    for bad in ["", "4 2", "0x10", "99999999999999999999", "+"] {
        assert_eq!(out(&parse("Int64", "l", bad, "{W8}")), "0\n0\n", "{bad:?}");
    }
    assert_eq!(out(&parse("Int32", "i", "2147483648", "{W4}")), "0\n0\n");
    assert_eq!(
        out(
            "ldnull;ldloca i;call bool [System.Runtime]System.Int32::TryParse(string, int32&);{W4}"
        ),
        "0\n"
    );
    let strict = |ty: &str, ret: &str, t: &str| {
        format!("ldstr \"{t}\";{{CULTURE}};call {ret} [System.Runtime]System.{ty}::Parse(string, class [System.Runtime]System.IFormatProvider)")
    };
    assert_eq!(
        out(&format!("{};{{W4}}", strict("Int32", "int32", "-05"))),
        "-5\n"
    );
    assert_eq!(
        out(&format!("{};{{W8}}", strict("Int64", "int64", "+7"))),
        "7\n"
    );
    assert_eq!(
        ends(&format!("{};pop", strict("Int32", "int32", "x"))),
        Outcome::Fault(Fault::Format)
    );
    for t in ["3000000000", "999999999999999999999999999999999999999999"] {
        assert_eq!(
            ends(&format!("{};pop", strict("Int32", "int32", t))),
            Outcome::Fault(Fault::Overflow),
            "{t}"
        );
    }
    // Trailing rubbish is a format error even after too many digits.
    assert_eq!(
        ends(&format!("{};pop", strict("Int64", "int64", "99999999999999999999x"))),
        Outcome::Fault(Fault::Format)
    );
    for ty in ["Int32", "Int64"] {
        let body = format!(
            "ldnull;{{CULTURE}};call {} [System.Runtime]System.{ty}::Parse(string, class [System.Runtime]System.IFormatProvider);pop",
            ty.to_lowercase()
        );
        assert_eq!(ends(&body), Outcome::Fault(Fault::ArgumentNull), "{ty}");
    }
}

/// The values .NET 9 returns, not only their signs.
#[test]
fn compare_ordinal_returns_the_difference() {
    let cmp = |a: &str, b: &str| {
        format!("{a};{b};call int32 {{STR}}::CompareOrdinal(string, string);{{W4}}")
    };
    let s = |t: &str| format!("ldstr \"{t}\"");
    let body = [
        cmp(&s("a"), &s("d")),
        cmp(&s("d"), &s("a")),
        cmp(&s("abcd"), &s("a")),
        cmp(&s("a"), &s("abc")),
        cmp(&s("abc"), &s("ab")),
        cmp(&s("abcd"), &s("abc")),
        cmp(&s("x"), &s("x")),
        cmp("ldnull", &s("abc")),
        cmp(&s("abc"), "ldnull"),
    ]
    .join(";");
    assert_eq!(out(&body), "-3\n3\n98\n-98\n1\n100\n0\n-1\n1\n");
}

#[test]
fn math_and_streams() {
    let math = |name: &str, x: f64| {
        format!(
            "{};call float64 [System.Runtime]System.Math::{name}(float64);conv.i4;{{W4}}",
            r8(x)
        )
    };
    let body = [
        math("Floor", -1.5),
        math("Abs", -2.0),
        math("Sqrt", 16.0),
        math("Sin", 0.0),
        math("Cos", 0.0),
        math("Tan", 0.0),
        math("Atan", 0.0),
        math("Log", 1.0),
        math("Exp", 0.0),
        format!(
            "{};{};call float64 [System.Runtime]System.Math::Pow(float64, float64);conv.i4;{{W4}}",
            r8(2.0),
            r8(10.0)
        ),
    ]
    .join(";");
    assert_eq!(out(&body), "-2\n2\n4\n0\n1\n0\n0\n0\n1\n1024\n");
    // The NaN arithmetic makes on x86-64 has its sign bit set.
    assert_eq!(
        out(&format!("{0};{0};div;{{BITS}};{{W8}}", r8(0.0))),
        "-2251799813685248\n"
    );

    let err = "call class [System.Runtime]System.IO.TextWriter [System.Console]System.Console::get_Error()";
    let body = format!(
        "{err};ldc.i4 -3;callvirt instance void [System.Runtime]System.IO.TextWriter::Write(int32);\
         {err};ldstr bytearray (E9 00);{{WS}};ldc.i8 7;call void [System.Console]System.Console::Write(int64);ret"
    );
    let ran = run_source(&module(&body, ""), b"", LIMITS);
    assert_eq!(
        (ran.stdout.as_slice(), ran.stderr.as_slice()),
        (&b"7"[..], "-3é".as_bytes())
    );
}

/// Hand-written from .NET Core 3.0+'s `ToString("R")`.
#[test]
fn double_round_trip_layout() {
    for (x, want) in [
        (0.0, "0"),
        (-0.0, "-0"),
        (1.0, "1"),
        (100.0, "100"),
        (123.456, "123.456"),
        (0.1, "0.1"),
        (0.0001, "0.0001"),
        (0.00001, "1E-05"),
        (1.5e-7, "1.5E-07"),
        (1e15, "1000000000000000"),
        (1e16, "10000000000000000"),
        (1e17, "1E+17"),
        (1.2345678901234567e16, "12345678901234568"),
        (1.5e17, "1.5E+17"),
        (-2.5, "-2.5"),
        (0.1 + 0.2, "0.30000000000000004"),
        (f64::MAX, "1.7976931348623157E+308"),
        (5e-324, "5E-324"),
        (f64::INFINITY, "Infinity"),
        (f64::NEG_INFINITY, "-Infinity"),
        (f64::NAN, "NaN"),
        // A power of two whose shortest form is not the rounded one.
        (
            f64::from_bits(0x0060_0000_0000_0000),
            "7.120236347223045E-307",
        ),
    ] {
        assert_eq!(dotnet_round_trip(x), want, "{x:e}");
    }
}

/// Every shim row is called by some body in this file.
#[test]
fn every_shim_is_exercised() {
    let source = expand(include_str!("shims.rs"));
    for signature in shim_names() {
        let (owner_name, _) = signature.split_once('(').expect("signature");
        let member = owner_name.rsplit("::").next().expect("member");
        assert!(
            source.contains(&format!("::{member}("))
                || source.contains(&format!("math(\"{member}\"")),
            "{signature}"
        );
    }
}

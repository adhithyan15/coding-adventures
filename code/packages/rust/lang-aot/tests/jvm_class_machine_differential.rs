//! `jvm-class-machine` against real HotSpot (LANG110 SM26, SM10).
//!
//! Two comparisons, each on class bytes both sides read unchanged:
//!
//! 1. A hand-written class that drives instructions and library shims at their
//!    edges. It checks the machine's *reading* of the specification.
//! 2. Class files `lang-aot` emits from Brainfuck source, run on both.
//!
//! Without `java` and `javac` the real side does not run, and says so on
//! standard error as `not-run (tool missing: …)`. The machine side always runs.

#[path = "../../jvm-class-machine/tests/common/mod.rs"]
mod writer;

use jvm_class_machine::{load, Host, Limits, Outcome, Value};
use lang_aot::Language;
use std::io::Write as _;
use std::process::Command;
use writer::{class_bytes, Method, Pool};

/// Say that a comparison did not run because a tool is absent (SM41a).
///
/// libtest has no run-time skip, so the test returns successfully. The line
/// goes straight to standard error: `eprintln!` is captured, and so hidden, on
/// a passing test.
// The CLR differential has the same helper; share them when both are merged.
fn report_not_run(tool: &str, test: &str) {
    let line = format!("not-run (tool missing: {tool}): {test}\n");
    // A closed standard error must not turn a skip into a failure.
    let _ = std::io::stderr().write_all(line.as_bytes());
}

fn java_ok(test: &str) -> bool {
    for tool in ["java", "javac"] {
        if !Command::new(tool).arg("-version").output().map(|o| o.status.success()).unwrap_or(false) {
            report_not_run(tool, test);
            return false;
        }
    }
    true
}

/// What one side observed: output bytes, and the uncaught exception if any.
#[derive(Debug, PartialEq, Eq)]
struct Observed {
    stdout: Vec<u8>,
    threw: Option<String>,
}

fn on_machine(bytes: &[u8]) -> Observed {
    let class = load(bytes).unwrap_or_else(|e| panic!("machine: {e}"));
    let descriptor = class.descriptor_of("main").expect("main").to_string();
    let args: &[Value] = if descriptor.starts_with("([") { &[Value::Null] } else { &[] };
    let (mut input, mut stdout, mut stderr): (&[u8], Vec<u8>, Vec<u8>) = (b"", Vec::new(), Vec::new());
    let report = class.run(
        "main",
        &descriptor,
        args,
        Host { stdin: &mut input, stdout: &mut stdout, stderr: &mut stderr },
        Limits { steps: 50_000_000, memory: 64 << 20, frames: 1_024 },
    );
    let threw = match report.outcome {
        Outcome::Returned(_) => None,
        // The first line Java prints for an uncaught exception.
        Outcome::Threw { class, message } => {
            let name = class.replace('/', ".");
            Some(message.map_or_else(|| name.clone(), |m| format!("{name}: {m}")))
        }
        other => panic!("machine: {other:?} in {} at {}", report.method, report.offset),
    };
    Observed { stdout, threw }
}

/// Run `main_class` on real `java`, with `class_name.class` holding exactly
/// `bytes`, plus the `env` helpers and any extra sources.
fn on_java(class_name: &str, bytes: &[u8], launcher: Option<&str>) -> Observed {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join(format!("{class_name}.class")), bytes).expect("write class");
    let mut sources = vec![
        ("BasicRuntime.java", include_str!("../../jvm-class-machine/helpers/env/BasicRuntime.java")),
        ("BFRuntime.java", include_str!("../../jvm-class-machine/helpers/env/BFRuntime.java")),
    ];
    if let Some(source) = launcher {
        sources.push(("Launcher.java", source));
    }
    let mut javac = Command::new("javac");
    javac.arg("-d").arg(dir.path()).arg("-cp").arg(dir.path());
    for (file, source) in sources {
        let path = dir.path().join(file);
        std::fs::write(&path, source).expect("write source");
        javac.arg(path);
    }
    let out = javac.output().expect("javac");
    assert!(out.status.success(), "javac: {}", String::from_utf8_lossy(&out.stderr));
    let main = if launcher.is_some() { "Launcher" } else { class_name };
    let out = Command::new("java")
        .args(["-XX:-UsePerfData", "-Xverify:all", "-cp"])
        .arg(dir.path())
        .arg(main)
        .output()
        .expect("java");
    let threw = (!out.status.success()).then(|| {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let line = stderr.lines().find_map(|l| l.strip_prefix("Exception in thread \"main\" "));
        line.unwrap_or_else(|| panic!("java failed: {stderr}")).to_string()
    });
    Observed { stdout: out.stdout, threw }
}

// ---------------------------------------------------------------------------
// The hand-written edge class
// ---------------------------------------------------------------------------

/// Code for `main`, written one observation at a time.
struct Edges {
    pool: Pool,
    code: Vec<u8>,
}

impl Edges {
    fn op(&mut self, bytes: &[u8]) {
        self.code.extend_from_slice(bytes);
    }
    fn with_index(&mut self, opcode: u8, index: u16) {
        self.op(&[opcode]);
        self.op(&index.to_be_bytes());
    }
    fn long(&mut self, v: i64) {
        let i = self.pool.long(v);
        self.with_index(0x14, i);
    }
    fn double(&mut self, v: f64) {
        let i = self.pool.double(v);
        self.with_index(0x14, i);
    }
    fn text(&mut self, s: &str) {
        let i = self.pool.string(s);
        self.with_index(0x13, i);
    }
    fn invoke(&mut self, opcode: u8, class: &str, name: &str, descriptor: &str) {
        let i = self.pool.method(class, name, descriptor);
        self.with_index(opcode, i);
    }
    /// Print the `long` that `push` leaves on the stack, on its own line.
    fn line(&mut self, push: impl FnOnce(&mut Self)) {
        push(self);
        self.invoke(0xb8, "env/BasicRuntime", "println", "(J)V");
    }
}

fn edge_class() -> Vec<u8> {
    let mut e = Edges { pool: Pool::new(), code: Vec::new() };
    // long arithmetic at the edges: add, sub, mul, div, rem, shifts.
    let pairs = [(i64::MAX, 1), (i64::MIN, -1), (-7, 2), (7, -2), (1 << 62, 4), (-1, 63)];
    for (a, b) in pairs {
        for op in [0x61, 0x65, 0x69, 0x6d, 0x71, 0x7f, 0x81, 0x83] {
            e.line(|e| {
                e.long(a);
                e.long(b);
                e.op(&[op]);
            });
        }
        for shift in [0x79, 0x7b, 0x7d] {
            e.line(|e| {
                e.long(a);
                e.long(b);
                e.op(&[0x88, shift]);
            });
        }
        e.line(|e| {
            e.long(a);
            e.long(b);
            e.op(&[0x94, 0x85]);
        });
        for name in ["floorDiv", "floorMod"] {
            e.line(|e| {
                e.long(a);
                e.long(b);
                e.invoke(0xb8, "java/lang/Math", name, "(JJ)J");
            });
        }
    }
    // Doubles: conversions, comparisons with NaN, and raw bits.
    let doubles = [0.0, -0.0, 2.5, -2.5, 1e300, -1e300, f64::INFINITY, f64::NAN, 4_294_967_296.0];
    for x in doubles {
        e.line(|e| {
            e.double(x);
            e.op(&[0x8f]); // d2l
        });
        e.line(|e| {
            e.double(x);
            e.op(&[0x8e, 0x85]); // d2i i2l
        });
        for compare in [0x97, 0x98] {
            e.line(|e| {
                e.double(x);
                e.double(1.0);
                e.op(&[compare, 0x85]);
            });
        }
        for name in ["abs", "floor", "sqrt"] {
            e.line(|e| {
                e.double(x);
                e.invoke(0xb8, "java/lang/Math", name, "(D)D");
                e.invoke(0xb8, "java/lang/Double", "doubleToRawLongBits", "(D)J");
            });
        }
        // x % nothing and x / x: the NaN the hardware makes.
        e.line(|e| {
            e.double(x);
            e.double(x);
            e.op(&[0x6f]);
            e.invoke(0xb8, "java/lang/Double", "doubleToRawLongBits", "(D)J");
        });
    }
    // Strings: compareTo, charAt, substring, concat, equals, signum.
    for (a, b) in [("", ""), ("a", "b"), ("abc", "ab"), ("\u{e9}", "e"), ("same", "same")] {
        e.line(|e| {
            e.text(a);
            e.text(b);
            e.invoke(0xb6, "java/lang/String", "compareTo", "(Ljava/lang/String;)I");
            e.op(&[0x85]);
        });
        e.line(|e| {
            e.text(a);
            e.text(b);
            e.invoke(0xb6, "java/lang/String", "equals", "(Ljava/lang/Object;)Z");
            e.op(&[0x85]);
        });
        e.line(|e| {
            e.text(a);
            e.text(b);
            e.invoke(0xb6, "java/lang/String", "concat", "(Ljava/lang/String;)Ljava/lang/String;");
            e.invoke(0xb6, "java/lang/String", "length", "()I");
            e.op(&[0x85]);
        });
    }
    e.line(|e| {
        e.text("abcdef");
        e.op(&[0x04, 0x07]);
        e.invoke(0xb6, "java/lang/String", "substring", "(II)Ljava/lang/String;");
        e.op(&[0x05]);
        e.invoke(0xb6, "java/lang/String", "charAt", "(I)C");
        e.op(&[0x85]);
    });
    // Raw bytes: every Latin-1 char, then unmappable ones, through getBytes and
    // write; then putchar of a value above 255.
    let every: String = (0u8..=255).map(char::from).collect();
    for text in [every.as_str(), "\u{20ac}\u{1d11e}z"] {
        let out = e.pool.field("java/lang/System", "out", "Ljava/io/PrintStream;");
        e.with_index(0xb2, out);
        e.text(text);
        e.op(&[0x59]);
        e.invoke(0xb6, "java/lang/String", "length", "()I");
        e.op(&[0x3c]); // istore_1
        e.text("ISO-8859-1");
        e.invoke(0xb6, "java/lang/String", "getBytes", "(Ljava/lang/String;)[B");
        e.op(&[0x59, 0xbe, 0x3c, 0x03, 0x1b]); // dup; length -> local 1; 0, len
        e.invoke(0xb6, "java/io/PrintStream", "write", "([BII)V");
    }
    e.op(&[0x11, 0x01, 0x41]); // 321: the low byte is 'A'
    e.invoke(0xb8, "env/BFRuntime", "putchar", "(I)V");
    let out = e.pool.field("java/lang/System", "out", "Ljava/io/PrintStream;");
    e.with_index(0xb2, out);
    e.long(i64::MIN);
    e.invoke(0xb6, "java/io/PrintStream", "print", "(J)V");
    // A trap after output that must still be seen.
    let rte = e.pool.class("java/lang/RuntimeException");
    e.with_index(0xbb, rte);
    e.op(&[0x59]);
    e.text("Trap.Bounds");
    e.invoke(0xb7, "java/lang/RuntimeException", "<init>", "(Ljava/lang/String;)V");
    e.op(&[0xbf]);
    let mut main = Method::new("main", "([Ljava/lang/String;)V", &e.code);
    main.max_stack = 8;
    class_bytes(e.pool, &[], &[main])
}

#[test]
fn machine_and_java_agree_on_the_edge_class() {
    // The writer names its class `T`.
    let bytes = edge_class();
    let ours = on_machine(&bytes);
    assert_eq!(ours.threw.as_deref(), Some("java.lang.RuntimeException: Trap.Bounds"));
    assert!(ours.stdout.ends_with(b"A-9223372036854775808"), "the machine's output is cut short");
    if !java_ok("machine_and_java_agree_on_the_edge_class") {
        return;
    }
    let theirs = on_java("T", &bytes, None);
    let lines = |o: &Observed| o.stdout.split(|b| *b == b'\n').map(<[u8]>::to_vec).collect::<Vec<_>>();
    for (i, (a, b)) in lines(&ours).iter().zip(&lines(&theirs)).enumerate() {
        assert_eq!(a, b, "line {i} differs (machine left, java right)");
    }
    assert_eq!(ours, theirs);
}

// ---------------------------------------------------------------------------
// Class files the back end emits
// ---------------------------------------------------------------------------

/// `++++++++[>++++[>++>+++>+++>+<<<<-]>+>+>->>+[<]<-]>>.…`: "Hello World!".
const HELLO: &str = "++++++++[>++++[>++>+++>+++>+<<<<-]>+>+>->>+[<]<-]>>.>---.+++++++..+++.>>.<-.<.+++.------.--------.>>+.>++.";
/// Count down from 255, writing every byte.
const EVERY_BYTE: &str = "-[.-]";

#[test]
fn machine_and_java_agree_on_emitted_brainfuck() {
    let expected: [(&str, Vec<u8>); 2] =
        [(HELLO, b"Hello World!\n".to_vec()), (EVERY_BYTE, (1..=255u8).rev().collect())];
    let java = java_ok("machine_and_java_agree_on_emitted_brainfuck");
    for (source, want) in expected {
        let bytes = lang_aot::compile_source_to_jvm(Language::Brainfuck, source, "Main").expect("compile");
        let ours = on_machine(&bytes);
        assert_eq!(ours, Observed { stdout: want, threw: None }, "{source}");
        if java {
            // A separate launcher, so the emitted bytes are not edited (SM03).
            let launcher = "public class Launcher { public static void main(String[] a) { Main.main(); } }";
            assert_eq!(on_java("Main", &bytes, Some(launcher)), ours, "{source}");
        }
    }
}

/// Run only by the tests below, as a child process.
#[test]
#[ignore = "a child process of a_skip_is_visible_under_test_capture"]
fn reports_a_tool_that_does_not_exist() {
    report_not_run("no-such-tool", "reports_a_tool_that_does_not_exist");
}

/// The sabotaged reporter: the same line through `eprintln!`, which libtest
/// captures. Run only by the negative control below.
#[test]
#[ignore = "a child process of a_skip_reported_with_eprintln_would_be_hidden"]
fn reports_through_eprintln() {
    eprintln!("not-run (tool missing: no-such-tool): reports_through_eprintln");
}

/// Run the ignored test `child` with capture on, and say whether its `not-run`
/// line reached the child's standard error.
fn not_run_line_escapes_capture(child: &str) -> bool {
    let out = Command::new(std::env::current_exe().expect("test binary"))
        .args(["--exact", child, "--ignored"])
        .output()
        .expect("child");
    assert!(out.status.success(), "{out:?}");
    // The child must have run its test, or an absent line would prove nothing.
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"), "{out:?}");
    let line = format!("not-run (tool missing: no-such-tool): {child}\n");
    String::from_utf8_lossy(&out.stderr).contains(&line)
}

/// LANG110 SM41a: with libtest capturing output, a passing test's `not-run`
/// line still reaches standard error.
#[test]
fn a_skip_is_visible_under_test_capture() {
    assert!(not_run_line_escapes_capture("reports_a_tool_that_does_not_exist"));
}

/// The negative control: the check above does fail for a reporter that uses
/// `eprintln!`. (It would pass vacuously if the harness stopped capturing.)
#[test]
fn a_skip_reported_with_eprintln_would_be_hidden() {
    assert!(!not_run_line_escapes_capture("reports_through_eprintln"));
}

// ---------------------------------------------------------------------------
// The machine's form table against the back end's opcode list (SM20)
// ---------------------------------------------------------------------------

/// Opcodes the back end can emit that the machine does not model. Exact: it is
/// empty, and a new back-end opcode must go here or into `FORMS`.
const EMITTABLE_UNMODELLED: &[&str] = &[];

/// Every opcode the back end can emit, read from its source.
///
/// Every method it builds is passed to `compute_max_stack`, which refuses an
/// opcode `decode_stack_effect` has no arm for, so the constants named in that
/// function are the whole list. The machine itself must not depend on the back
/// end; only this test reads both.
fn back_end_opcodes() -> Vec<(u8, String)> {
    const SOURCE: &str = include_str!("../../iir-to-jvm-class-file/src/lower.rs");
    let constants: std::collections::HashMap<&str, u8> = SOURCE
        .lines()
        .filter_map(|line| {
            let (name, rest) = line.strip_prefix("const ")?.split_once(": u8 = 0x")?;
            let hex = rest.split_once(';')?.0;
            Some((name, u8::from_str_radix(hex, 16).ok()?))
        })
        .collect();
    let start = SOURCE.find("fn decode_stack_effect(").expect("decode_stack_effect");
    let end = start + SOURCE[start..].find("fn compute_max_stack(").expect("compute_max_stack");
    let code = SOURCE[start..end]
        .lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let mut found = std::collections::BTreeMap::new();
    for word in code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        let shouted = word.len() > 2 && word.starts_with(|c: char| c.is_ascii_uppercase()) && !word.contains(|c: char| c.is_ascii_lowercase());
        if shouted {
            let op = *constants.get(word).unwrap_or_else(|| panic!("no `const {word}: u8` in the back end"));
            found.insert(op, word.to_string());
        }
    }
    found.into_iter().collect()
}

#[test]
fn every_opcode_the_back_end_can_emit_is_modelled_or_listed() {
    let emittable = back_end_opcodes();
    // A parse that silently found little must not pass.
    assert!(emittable.len() >= 100, "only {} opcodes found", emittable.len());
    let missing: Vec<&str> = emittable
        .iter()
        .filter(|(op, _)| !jvm_class_machine::FORMS.iter().any(|(form, _)| form == op))
        .map(|(_, name)| name.as_str())
        .collect();
    assert_eq!(missing, EMITTABLE_UNMODELLED);
    // The names agree too, so a mistyped constant cannot hide a form.
    for (op, name) in &emittable {
        if let Some((_, form)) = jvm_class_machine::FORMS.iter().find(|(f, _)| f == op) {
            assert_eq!(name.to_lowercase(), *form, "opcode {op:#04x}");
        }
    }
}

//! `beam-strict-machine` against real `erl` (LANG110 SM26, SM10), and against
//! the back end's own tables.
//!
//! Each comparison gives both sides the same module bytes and the same input,
//! and compares standard output and how the run ended:
//!
//! 1. A hand-written module that drives instructions and library shims at
//!    their edges. It checks the machine's *reading* of Erlang.
//! 2. Modules `lang-aot` emits from source and from IIR.
//!
//! Without `erl` the real side does not run, and says so on standard error as
//! `not-run (tool missing: erl)`. The machine side always runs.

#[path = "../../beam-strict-machine/tests/common/mod.rs"]
mod writer;

use beam_strict_machine::{load, Fault, Host, Limits, Outcome, Value, FORMS, SHIMS};
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use lang_aot::Language;
use std::io::Write as _;
use std::process::{Command, Stdio};
use writer::*;

/// Say that a comparison did not run because a tool is absent (SM41a).
///
/// libtest has no run-time skip, so the test returns successfully. The line
/// goes straight to standard error: `eprintln!` is captured, and so hidden, on
/// a passing test.
// The CLR and JVM differentials have the same helper; share them when merged.
fn report_not_run(tool: &str, test: &str) {
    let line = format!("not-run (tool missing: {tool}): {test}\n");
    // A closed standard error must not turn a skip into a failure.
    let _ = std::io::stderr().write_all(line.as_bytes());
}

fn erl_ok(test: &str) -> bool {
    let ok = Command::new("erl")
        .args(["-noshell", "-eval", "halt()."])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        report_not_run("erl", test);
    }
    ok
}

/// What one side observed: the program's output, then one line saying how it
/// ended (`=Value` or `!Reason`).
#[derive(Debug, PartialEq, Eq)]
struct Observed {
    stdout: Vec<u8>,
    end: String,
}

fn on_machine(bytes: &[u8], stdin: &[u8]) -> Observed {
    let module = load(bytes).unwrap_or_else(|e| panic!("machine: {e}"));
    let (mut input, mut stdout) = (stdin, Vec::new());
    let report = module.run(
        "main",
        &[],
        Host { stdin: &mut input, stdout: &mut stdout },
        Limits { steps: 100_000_000, memory: 512 << 20, frames: 200_000 },
    );
    let end = match report.outcome {
        Outcome::Returned(Value::Int(v)) => format!("={v}"),
        Outcome::Returned(Value::Atom(a)) => format!("={a}"),
        Outcome::Returned(Value::Nil) => "=[]".into(),
        // `~w` quotes an atom that is not a plain name.
        Outcome::Raised(k) if k.starts_with("Trap.") => format!("!'{k}'"),
        Outcome::Raised(k) => format!("!{k}"),
        Outcome::Fault(Fault::Badarg) => "!badarg".into(),
        Outcome::Fault(Fault::Badarith) => "!badarith".into(),
        Outcome::Fault(Fault::FunctionClause) => "!function_clause".into(),
        other => panic!("machine: {other:?} in {} at {}", report.function, report.offset),
    };
    Observed { stdout, end }
}

/// Separates the program's output from the launcher's verdict.
const MARK: &[u8] = b"\n<<end>>";

fn on_erl(module: &str, bytes: &[u8], stdin: &[u8]) -> Observed {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join(format!("{module}.beam")), bytes).expect("write beam");
    // The launcher is `-eval` text, so the module bytes are not edited (SM03).
    let eval = format!(
        "try {module}:main() of R -> io:format(\"~n<<end>>=~w\", [R]) \
         catch error:K -> io:format(\"~n<<end>>!~w\", [K]) end, halt(0)."
    );
    let mut child = Command::new("erl")
        .current_dir(dir.path())
        // latin1 devices: what the machine models (SM17).
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .args(["-noshell", "-pa", ".", "-eval", &eval])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn erl");
    child.stdin.take().expect("stdin").write_all(stdin).expect("feed erl");
    let out = child.wait_with_output().expect("erl");
    assert!(out.status.success(), "erl {module}: {}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    let at = out.stdout.windows(MARK.len()).rposition(|w| w == MARK).expect("launcher mark");
    Observed {
        stdout: out.stdout[..at].to_vec(),
        end: String::from_utf8_lossy(&out.stdout[at + MARK.len()..]).into_owned(),
    }
}

fn agree(module: &str, bytes: &[u8], stdin: &[u8], real: bool) -> Observed {
    let ours = on_machine(bytes, stdin);
    if real {
        assert_eq!(on_erl(module, bytes, stdin), ours, "{module}: erl (left) and the machine (right)");
    }
    ours
}

/// SM26a: the shim rows state the behaviour of one release.
#[test]
fn the_installed_erl_is_the_release_the_shims_name() {
    if !erl_ok("the_installed_erl_is_the_release_the_shims_name") {
        return;
    }
    let out = Command::new("erl")
        .args(["-noshell", "-eval", "io:format(\"~s\", [erlang:system_info(otp_release)]), halt()."])
        .output()
        .expect("erl");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        beam_strict_machine::PLATFORM_RELEASE,
        "re-review beam-strict-machine's shim table, then move the pin"
    );
}

// ---------------------------------------------------------------------------
// The hand-written edge module
// ---------------------------------------------------------------------------

/// `main/0` of module `t`, written one observation at a time.
struct Edges {
    m: Beam,
}

impl Edges {
    fn new() -> Self {
        let mut m = Beam::new();
        m.function("main", 0);
        Edges { m }
    }

    fn list(&mut self, items: &[i128], into: u32, live: u32) {
        self.m.op(TEST_HEAP, &[u(2 * items.len() as u32), u(live)]);
        self.m.op(MOVE, &[nil(), x(into)]);
        for &item in items.iter().rev() {
            self.m.op(PUT_LIST, &[i(item), x(into), x(into)]);
        }
    }

    fn text(&mut self, s: &str, into: u32, live: u32) {
        let items: Vec<i128> = s.bytes().map(i128::from).collect();
        self.list(&items, into, live);
    }

    /// Print the integer in `x0` on its own line.
    fn line(&mut self) {
        self.m.op(TEST_HEAP, &[u(10), u(1)]);
        self.m.op(PUT_LIST, &[x(0), nil(), x(1)]);
        self.m.op(MOVE, &[nil(), x(0)]);
        for &byte in b"~w~n".iter().rev() {
            self.m.op(PUT_LIST, &[i(byte.into()), x(0), x(0)]);
        }
        self.m.ext("io", "format", 2);
    }

    fn bif(&mut self, name: &str, args: &[i128]) {
        let args: Vec<Op> = args.iter().map(|&v| i(v)).collect();
        self.m.bif(name, 0, &args, x(0));
        self.line();
    }

    /// Print 1 if the test falls through, 0 if it branches.
    fn test(&mut self, label: u32, opcode: u8, a: Op, b: Op) {
        self.m.op(opcode, &[f(label), a, b]);
        self.m.op(MOVE, &[i(1), x(0)]);
        self.m.op(JUMP, &[f(label + 1)]);
        self.m.op(LABEL, &[u(label)]);
        self.m.op(MOVE, &[i(0), x(0)]);
        self.m.op(LABEL, &[u(label + 1)]);
        self.line();
    }

    /// Print the list in `x0` between bars.
    fn show(&mut self) {
        self.m.ext("io", "put_chars", 1);
        self.text("|\n", 0, 0);
        self.m.ext("io", "put_chars", 1);
    }

    fn trim(&mut self, s: &str, direction: &str, ch: &str) {
        self.text(s, 0, 0);
        let direction = self.m.a(direction);
        self.m.op(MOVE, &[direction, x(1)]);
        self.text(ch, 2, 2);
        self.m.ext("string", "trim", 3);
        self.show();
    }

    fn finish(mut self) -> Vec<u8> {
        self.m.op(MOVE, &[i(0), x(0)]);
        self.m.op(RETURN, &[]);
        self.m.bytes()
    }
}

fn edge_module() -> Vec<u8> {
    let mut e = Edges::new();
    let (max, min) = (i128::from(i64::MAX), i128::from(i64::MIN));
    for (a, b) in [(max, 1), (min, -1), (-7, 2), (7, -2), (1 << 62, 4), (-1, 63), (0, 5), (12345, 2047)] {
        for op in ["+", "-", "*", "div", "rem", "band", "bor", "bxor"] {
            e.bif(op, &[a, b]);
        }
        e.bif("-", &[a]);
        e.bif("bnot", &[a]);
    }
    for (a, b) in [(1, 64), (-1, 100), (max, -70), (-5, -1), (3, 0)] {
        e.bif("bsl", &[a, b]);
        e.bif("bsr", &[a, -b]);
    }
    // Comparisons across int and float, and term order.
    let float = |e: &mut Edges, v: f64| {
        let mut term = vec![70];
        term.extend_from_slice(&v.to_be_bytes());
        e.m.literal(&term)
    };
    let mut label = 10;
    for (a, v) in [(1i128, 1.0), ((1 << 53) + 1, 9_007_199_254_740_992.0), (-3, -2.5), (0, -0.0), (max, 9.3e18)] {
        for opcode in [IS_LT, IS_GE, IS_EQ_EXACT] {
            let lit = float(&mut e, v);
            e.test(label, opcode, i(a), lit.clone());
            e.test(label + 2, opcode, lit, i(a));
            label += 4;
        }
    }
    let (pos, neg) = (float(&mut e, 0.0), float(&mut e, -0.0));
    e.test(label, IS_EQ_EXACT, pos, neg);
    label += 2;
    for (a, b) in [("ab", "b"), ("a", "ab"), ("ab", "ab"), ("", "a")] {
        let term = |s: &str| {
            let mut t = vec![107, 0, s.len() as u8];
            t.extend_from_slice(s.as_bytes());
            if s.is_empty() {
                t = vec![106];
            }
            t
        };
        let (a, b) = (e.m.literal(&term(a)), e.m.literal(&term(b)));
        e.test(label, IS_LT, a, b);
        label += 2;
    }
    let atom = e.m.a("b");
    let other = e.m.a("a");
    for (a, b) in [(atom.clone(), other.clone()), (i(max), atom.clone()), (atom, nil())] {
        e.test(label, IS_LT, a, b);
        label += 2;
    }
    // Strings.
    for (s, direction, ch) in [
        ("000120", "leading", "0"),
        ("a\r\n\n", "trailing", "\n"),
        ("\r\n", "trailing", "\n"),
        ("aaaa", "trailing", "a"),
        // CR LF is one grapheme cluster; trimming a line feed must still agree.
        ("\n\r\n", "leading", "\n"),
        ("\r\na\r\n", "trailing", "\n"),
        ("\r\n", "leading", "\n"),
    ] {
        e.trim(s, direction, ch);
    }
    for (s, separator) in [("a\r\nb", "\n"), ("\r\n", "\n"), ("a.b.c", "."), ("abc", "e"), ("", "e")] {
        // Print each part of the split between bars.
        e.text(s, 0, 0);
        e.text(separator, 1, 1);
        e.m.ext("string", "split", 2);
        e.m.op(GET_LIST, &[x(0), x(1), x(2)]);
        e.m.op(ALLOCATE, &[u(1), u(3)]);
        e.m.op(MOVE, &[x(2), y(0)]);
        e.m.op(MOVE, &[x(1), x(0)]);
        e.show();
        e.m.op(IS_NONEMPTY_LIST, &[f(label), y(0)]);
        e.m.op(GET_LIST, &[y(0), x(0), x(1)]);
        e.show();
        e.m.op(LABEL, &[u(label)]);
        e.m.op(DEALLOCATE, &[u(1)]);
        label += 1;
    }
    for (s, start, len) in [("abc", 1, 9), ("abc", 4, 1), ("abc", 9, 1), ("abc", 2, 0), ("", 1, 1), ("", 2, -1), ("a", 3, -1), ("abc", 5, -1)] {
        e.text(s, 0, 0);
        e.m.op(MOVE, &[i(start), x(1)]);
        e.m.op(MOVE, &[i(len), x(2)]);
        e.m.ext("lists", "sublist", 3);
        e.show();
    }
    for len in [0i128, 1, 2] {
        e.m.op(TEST_HEAP, &[u(4), u(0)]);
        e.m.op(PUT_LIST, &[i(b'b'.into()), i(3), x(0)]);
        e.m.op(PUT_LIST, &[i(b'a'.into()), x(0), x(0)]);
        e.m.op(MOVE, &[i(1), x(1)]);
        e.m.op(MOVE, &[i(len), x(2)]);
        e.m.ext("lists", "sublist", 3);
        e.show();
    }
    for text in ["42", "-7x", "+9", "-", " 1", "x", "007"] {
        e.text(text, 0, 0);
        e.m.ext("string", "to_integer", 1);
        e.m.op(GET_TUPLE_ELEMENT, &[x(0), u(0), x(1)]);
        e.m.op(IS_INTEGER, &[f(label), x(1)]);
        e.m.op(MOVE, &[x(1), x(0)]);
        e.m.op(JUMP, &[f(label + 1)]);
        e.m.op(LABEL, &[u(label)]);
        e.m.op(MOVE, &[i(-999), x(0)]);
        e.m.op(LABEL, &[u(label + 1)]);
        label += 2;
        e.line();
    }
    // Input: two lines, a single byte, the rest, then end of input twice.
    let empty = e.m.a("");
    for _ in 0..2 {
        e.m.op(MOVE, &[empty.clone(), x(0)]);
        e.m.ext("io", "get_line", 1);
        e.show();
    }
    e.m.op(MOVE, &[empty.clone(), x(0)]);
    e.m.op(MOVE, &[i(1), x(1)]);
    e.m.ext("io", "get_chars", 2);
    e.show();
    e.m.op(MOVE, &[empty.clone(), x(0)]);
    e.m.ext("io", "get_line", 1);
    e.show();
    let eof = e.m.a("eof");
    e.m.op(MOVE, &[empty, x(0)]);
    e.m.ext("io", "get_line", 1);
    e.test(label, IS_EQ_EXACT, x(0), eof);
    // Every byte value goes out unchanged.
    let all: Vec<i128> = (0..256).collect();
    e.list(&all, 0, 0);
    e.m.ext("io", "put_chars", 1);
    e.finish()
}

const EDGE_STDIN: &[u8] = b"first \xc8\xff\n\nZrest of it";

#[test]
fn machine_and_erl_agree_on_the_edge_module() {
    let real = erl_ok("machine_and_erl_agree_on_the_edge_module");
    let ours = agree("t", &edge_module(), EDGE_STDIN, real);
    assert_eq!(ours.end, "=0");
    assert!(ours.stdout.starts_with(b"9223372036854775808\n"), "MAX + 1 widens");
}

/// Each way of failing is named the same by both.
#[test]
#[allow(clippy::type_complexity)] // a table of (ending, body)
fn machine_and_erl_agree_on_failures() {
    let real = erl_ok("machine_and_erl_agree_on_failures");
    let cases: [(&str, fn(&mut Beam)); 9] = [
        ("!badarith", |m| m.bif("div", 0, &[i(1), i(0)], x(0))),
        ("!badarg", |m| m.bif("length", 0, &[i(1)], x(0))),
        ("!function_clause", |m| {
            m.op(MOVE, &[i(1), x(0)]);
            m.op(MOVE, &[nil(), x(1)]);
            m.ext("lists", "nth", 2);
        }),
        ("!function_clause", |m| {
            m.op(MOVE, &[nil(), x(0)]);
            m.op(MOVE, &[i(0), x(1)]);
            m.op(MOVE, &[i(1), x(2)]);
            m.ext("lists", "sublist", 3);
        }),
        // An improper tail that `sublist` has to look at.
        ("!function_clause", |m| {
            m.op(TEST_HEAP, &[u(2), u(0)]);
            m.op(PUT_LIST, &[i(1), i(2), x(0)]);
            m.op(MOVE, &[i(1), x(1)]);
            m.op(MOVE, &[i(2), x(2)]);
            m.ext("lists", "sublist", 3);
        }),
        // From position 1, or from a list still with cells, a negative length.
        ("!function_clause", |m| {
            m.op(MOVE, &[nil(), x(0)]);
            m.op(MOVE, &[i(1), x(1)]);
            m.op(MOVE, &[i(-1), x(2)]);
            m.ext("lists", "sublist", 3);
        }),
        ("!function_clause", |m| {
            m.op(MOVE, &[nil(), x(0)]);
            m.op(MOVE, &[i(2), x(1)]);
            m.op(MOVE, &[i(1), x(2)]);
            m.ext("lists", "sublist", 3);
            m.op(MOVE, &[i(5), x(0)]);
            m.op(MOVE, &[i(1), x(1)]);
            m.op(MOVE, &[i(1), x(2)]);
            m.ext("lists", "sublist", 3);
        }),
        ("!'Trap.User'", |m| {
            let kind = m.a("Trap.User");
            m.op(MOVE, &[kind, x(0)]);
            m.ext("erlang", "error", 1);
        }),
        ("!badarg", |m| {
            m.op(MOVE, &[i(0), x(0)]);
            m.op(MOVE, &[nil(), x(1)]);
            m.ext("atomics", "new", 2);
        }),
    ];
    for (want, body) in cases {
        let bytes = main0(|m| {
            body(m);
            m.op(RETURN, &[]);
        });
        assert_eq!(agree("t", &bytes, b"", real).end, want);
    }
}

// ---------------------------------------------------------------------------
// Modules the pipeline emits
// ---------------------------------------------------------------------------

/// `+++...[.-]`: count down from 255, writing every byte.
const EVERY_BYTE: &str = "-[.-]";
/// Copy standard input to standard output until a zero or its end.
const CAT: &str = ",[.,]";
const HELLO: &str = "++++++++[>++++[>++>+++>+++>+<<<<-]>+>+>->>+[<]<-]>>.>---.+++++++..+++.>>.<-.<.+++.------.--------.>>+.>++.";

#[test]
#[allow(clippy::type_complexity)] // a table of programs
fn machine_and_erl_agree_on_compiled_programs() {
    let real = erl_ok("machine_and_erl_agree_on_compiled_programs");
    let programs: [(Language, &str, &[u8], &[u8], &str); 8] = [
        (Language::Brainfuck, HELLO, b"", b"Hello World!\n", "=0"),
        (Language::Brainfuck, CAT, b"pipe \xff\n", b"pipe \xff\n", "=0"),
        (Language::McCarthyLisp, "(CAR (CDR (CONS 1 (CONS 2 3))))", b"", b"", "=2"),
        (Language::McCarthyLisp, "((LAMBDA (X) (CAR X)) (CONS 7 9))", b"", b"", "=7"),
        (
            Language::McCarthyLisp,
            "((LABEL F (LAMBDA (X) (COND ((ATOM X) X) ((QUOTE T) (F (CAR X)))))) (CONS (CONS 4 2) 3))",
            b"",
            b"",
            "=4",
        ),
        (Language::Twig, "(define (add x) (lambda (y) (+ x y))) ((add 40) 2)", b"", b"", "=42"),
        (Language::Twig, "(define (ap g) (g 1)) (let ((z 5)) (ap (lambda (y) (+ y z))))", b"", b"", "=6"),
        (Language::Twig, "(define (f n) (if (= n 0) 0 (+ n (f (- n 1))))) (f 10000)", b"", b"", "=50005000"),
    ];
    for (language, source, stdin, stdout, end) in programs {
        let bytes = lang_aot::compile_source_to_beam(language, source, "p")
            .unwrap_or_else(|e| panic!("{source}: {e}"));
        let ours = agree("p", &bytes, stdin, real);
        if !stdout.is_empty() {
            assert_eq!(ours.stdout, stdout, "{source}");
        }
        assert_eq!(ours.end, end, "{source}");
    }
    let bytes = lang_aot::compile_source_to_beam(Language::Brainfuck, EVERY_BYTE, "p").expect("compile");
    assert_eq!(agree("p", &bytes, b"", real).stdout, (1..=255u8).rev().collect::<Vec<_>>());
}

/// Build `n` cons pairs in a loop, then add up their heads. This is the program
/// that segfaulted `erl` before the back end reserved heap for its cells.
fn cons_loop(n: i64) -> IIRModule {
    let ins = |op: &str, d: Option<&str>, s: Vec<Operand>, t: &str| IIRInstr::new(op, d.map(Into::into), s, t);
    let v = |name: &str| Operand::Var(name.into());
    let k = Operand::Int;
    let body = vec![
        ins("const", Some("i"), vec![k(0)], "i64"),
        ins("const", Some("n"), vec![k(n)], "i64"),
        ins("const", Some("one"), vec![k(1)], "i64"),
        ins("const", Some("list"), vec![k(0)], "ref<LispyPair>"),
        ins("label", None, vec![v("top")], "void"),
        ins("cmp_lt", Some("c"), vec![v("i"), v("n")], "bool"),
        ins("jmp_if_false", None, vec![v("c"), v("built")], "void"),
        ins("alloc", Some("cell"), vec![], "ref<LispyPair>"),
        ins("field_store", None, vec![v("cell"), k(0), v("i")], "void"),
        ins("field_store", None, vec![v("cell"), k(1), v("list")], "void"),
        ins("mov", Some("list"), vec![v("cell")], "ref<LispyPair>"),
        ins("add", Some("i"), vec![v("i"), v("one")], "i64"),
        ins("jmp", None, vec![v("top")], "void"),
        ins("label", None, vec![v("built")], "void"),
        ins("const", Some("sum"), vec![k(0)], "i64"),
        ins("const", Some("i"), vec![k(0)], "i64"),
        ins("label", None, vec![v("walk")], "void"),
        ins("cmp_lt", Some("c"), vec![v("i"), v("n")], "bool"),
        ins("jmp_if_false", None, vec![v("c"), v("end")], "void"),
        ins("field_load", Some("h"), vec![v("list"), k(0)], "i64"),
        ins("field_load", Some("list"), vec![v("list"), k(1)], "ref<LispyPair>"),
        ins("add", Some("sum"), vec![v("sum"), v("h")], "i64"),
        ins("add", Some("i"), vec![v("i"), v("one")], "i64"),
        ins("jmp", None, vec![v("walk")], "void"),
        ins("label", None, vec![v("end")], "void"),
        ins("ret", None, vec![v("sum")], "i64"),
    ];
    IIRModule {
        name: "p".into(),
        functions: vec![IIRFunction::new("main", vec![], "i64", body)],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    }
}

#[test]
fn a_long_cons_loop_runs_on_both() {
    let real = erl_ok("a_long_cons_loop_runs_on_both");
    let bytes = lang_aot::compile_iir_to_beam(cons_loop(300_000), "p").expect("compile");
    assert_eq!(agree("p", &bytes, b"", real).end, "=44999850000");
}

/// Where the module loader is picky: a function ending in `k` labels. Both
/// sides must refuse exactly the odd counts (LANG110 SM08).
#[test]
fn machine_and_erl_load_the_same_trailing_labels() {
    let real = erl_ok("machine_and_erl_load_the_same_trailing_labels");
    for (count, at_end) in (0..6u32).flat_map(|n| [(n, false), (n, true)]) {
        let mut m = Beam::new();
        m.function("main", 0);
        m.op(MOVE, &[i(1), x(0)]);
        m.op(RETURN, &[]);
        let trailing = |m: &mut Beam| (0..count).for_each(|label| m.op(LABEL, &[u(5 + label)]));
        // Either before the next function, or last, before `int_code_end`.
        if !at_end {
            trailing(&mut m);
        }
        m.function("g", 0);
        m.op(MOVE, &[i(2), x(0)]);
        m.op(RETURN, &[]);
        if at_end {
            trailing(&mut m);
        }
        let bytes = m.bytes();
        let want = count % 2 == 0;
        let place = if at_end { "before int_code_end" } else { "before a function" };
        assert_eq!(load(&bytes).is_ok(), want, "machine, {count} labels {place}");
        if real {
            let dir = tempfile::tempdir().expect("temp dir");
            std::fs::write(dir.path().join("t.beam"), &bytes).expect("write beam");
            let out = Command::new("erl")
                .current_dir(dir.path())
                .args(["-noshell", "-pa", ".", "-eval", "io:format(\"~w\", [code:load_file(t)]), halt()."])
                .output()
                .expect("erl");
            let loaded = String::from_utf8_lossy(&out.stdout).starts_with("{module,t}");
            assert_eq!(loaded, want, "erl, {count} labels {place}: {}", String::from_utf8_lossy(&out.stdout));
        }
    }
}

// ---------------------------------------------------------------------------
// The skip line (SM41a)
// ---------------------------------------------------------------------------

/// Run only by the tests below, as a child process.
#[test]
#[ignore = "a child process of a_skip_is_visible_under_test_capture"]
fn reports_a_tool_that_does_not_exist() {
    report_not_run("no-such-tool", "reports_a_tool_that_does_not_exist");
}

/// The sabotaged reporter: the same line through `eprintln!`.
#[test]
#[ignore = "a child process of a_skip_reported_with_eprintln_would_be_hidden"]
fn reports_through_eprintln() {
    eprintln!("not-run (tool missing: no-such-tool): reports_through_eprintln");
}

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

#[test]
fn a_skip_is_visible_under_test_capture() {
    assert!(not_run_line_escapes_capture("reports_a_tool_that_does_not_exist"));
}

/// The negative control: the check above does fail for `eprintln!`.
#[test]
fn a_skip_reported_with_eprintln_would_be_hidden() {
    assert!(!not_run_line_escapes_capture("reports_through_eprintln"));
}

// ---------------------------------------------------------------------------
// The machine's tables against what the back end can emit
// ---------------------------------------------------------------------------

const BACK_END: &str = include_str!("../../iir-to-beam/src/lower.rs");

/// Opcodes the back end can emit that the machine does not model. Exact.
const EMITTABLE_UNMODELLED: &[u8] = &[];

/// Library calls the back end can import that the machine does not run. Exact.
const IMPORTABLE_UNMODELLED: &[&str] = &[
    "erlang:float_to_list/2",
    "math:atan/1",
    "math:cos/1",
    "math:exp/1",
    "math:log/1",
    "math:pow/2",
    "math:sin/1",
    "math:tan/1",
];

#[test]
fn every_opcode_the_back_end_can_emit_is_modelled_or_listed() {
    // Every opcode the back end writes is a `const OP_NAME: u8 = N;`.
    let emittable: Vec<(String, u8)> = BACK_END
        .lines()
        .filter_map(|l| {
            let (name, rest) = l.trim().strip_prefix("const OP_")?.split_once(": u8 = ")?;
            Some((name.to_lowercase(), rest.split_once(';')?.0.parse().ok()?))
        })
        .collect();
    assert!(emittable.len() >= 20, "only {} opcodes found", emittable.len());
    // No opcode is written as a bare number.
    assert!(!BACK_END.contains("BEAMInstruction::new(1") && !BACK_END.contains("BEAMInstruction::new(6"));
    let missing: Vec<u8> =
        emittable.iter().filter(|(_, op)| !FORMS.iter().any(|f| f.opcode == *op)).map(|e| e.1).collect();
    assert_eq!(missing, EMITTABLE_UNMODELLED);
    for (name, op) in &emittable {
        if let Some(form) = FORMS.iter().find(|f| f.opcode == *op) {
            assert_eq!(name, form.name, "opcode {op}");
        }
    }
}

#[test]
fn every_library_call_the_back_end_can_import_is_modelled_or_listed() {
    // `let atom_x = atoms.intern("text");` names the atoms.
    let atoms: std::collections::HashMap<&str, &str> = BACK_END
        .lines()
        .filter_map(|l| {
            let (name, rest) = l.trim().strip_prefix("let ")?.split_once('=')?;
            let text = rest.trim().strip_prefix("atoms.intern(\"")?.split_once("\")")?.0;
            Some((name.trim(), text))
        })
        .collect();
    let mut found = std::collections::BTreeSet::new();
    for line in BACK_END.lines().map(str::trim) {
        // `imports.intern(module_atom, atom_name, 2)`, or `import(module_atom, "name", 2)`.
        let call = line.split_once("imports.intern(").or_else(|| line.split_once("= import("));
        let Some((_, args)) = call else { continue };
        let parts: Vec<&str> = args.split(')').next().unwrap_or("").split(',').map(str::trim).collect();
        let [module, name, arity] = parts[..] else { continue };
        let Some(module) = atoms.get(module) else { continue };
        let name = match name.strip_prefix('"') {
            Some(literal) => literal.trim_end_matches('"'),
            None => atoms.get(name).unwrap_or_else(|| panic!("unknown atom {name}")),
        };
        found.insert(format!("{module}:{name}/{arity}"));
    }
    assert!(found.len() >= 45, "only {} imports found", found.len());
    let modelled: std::collections::BTreeSet<String> =
        SHIMS.iter().filter(|s| s.modelled).map(|s| format!("{}:{}/{}", s.module, s.name, s.arity)).collect();
    let missing: Vec<&String> = found.difference(&modelled).collect();
    assert_eq!(missing, IMPORTABLE_UNMODELLED);
    // And nothing in the table is something we do not emit.
    let table: std::collections::BTreeSet<String> =
        SHIMS.iter().map(|s| format!("{}:{}/{}", s.module, s.name, s.arity)).collect();
    assert_eq!(table, found);
}

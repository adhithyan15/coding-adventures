//! The library shims (LANG110 SM17, SM26, SM26a).
//!
//! Expectations are written from the Java API documentation.  Byte-producing
//! rows are fed all 256 byte values and compared with a hand-written vector.
//! `lang-aot`'s `jvm_class_machine_differential` runs the same edges on real
//! `java`.

mod common;

use common::*;
use coding_adventures_sha256::sha256;
use jvm_class_machine::{shim_rows, Outcome, ShimSource, Value};
use std::collections::BTreeSet;

/// SM26a: a helper's shim is pinned to the source it models.
#[test]
fn helper_sources_match_their_pins() {
    let mut pinned = BTreeSet::new();
    for row in shim_rows() {
        if let ShimSource::Helper { path, sha256: want } = row.source {
            let source = std::fs::read(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).expect(path);
            let got: String = sha256(&source).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(got, want, "{path} changed: re-review the shim, then update the pin");
            pinned.insert(path);
        }
    }
    assert_eq!(pinned.len(), 2);
}

/// A method body under test, built against its own pool.
struct Body {
    ret: &'static str,
    code: CodeFn,
}

/// Builds the method's code, adding the pool entries it needs.
type CodeFn = Box<dyn Fn(&mut Pool) -> Vec<u8>>;

fn run(body: &Body, input: &[u8]) -> Ran {
    let mut pool = Pool::new();
    let code = (body.code)(&mut pool);
    let mut method = Method::new("t", &format!("(){}", body.ret), &code);
    method.max_stack = 8;
    run_class(&must_load(&class_bytes(pool, &[], &[method])), "t", &[], input, LIMITS)
}

fn body(ret: &'static str, code: impl Fn(&mut Pool) -> Vec<u8> + 'static) -> Body {
    Body { ret, code: Box::new(code) }
}

fn returned(v: Value) -> Outcome {
    Outcome::Returned(Some(v))
}

/// `"text".method(args)`, with the string's and method's pool entries.
fn on_string(ret: &'static str, text: &'static str, name: &'static str, descriptor: &'static str, args: Vec<u8>, ret_op: u8) -> Body {
    body(ret, move |p| {
        let s = p.string(text) as u8;
        let m = p.method("java/lang/String", name, descriptor) as u8;
        [&[0x12, s][..], &args, &[0xb6, 0, m, ret_op]].concat()
    })
}

fn call(ret: &'static str, owner: &'static str, name: &'static str, descriptor: &'static str, args: Vec<u8>, ret_op: u8) -> Body {
    body(ret, move |p| {
        let m = p.method(owner, name, descriptor) as u8;
        [&args[..], &[0xb8, 0, m, ret_op]].concat()
    })
}

#[test]
fn string_shims() {
    let outcome = |b: Body| run(&b, b"").report.outcome;
    let threw = |class: &str| Outcome::Threw { class: class.to_string(), message: None };
    let bounds = threw("java/lang/StringIndexOutOfBoundsException");
    assert_eq!(outcome(on_string("I", "abc", "length", "()I", vec![], 0xac)), returned(Value::Int(3)));
    assert_eq!(outcome(on_string("I", "abc", "charAt", "(I)C", vec![0x05], 0xac)), returned(Value::Int(99)));
    assert_eq!(outcome(on_string("I", "abc", "charAt", "(I)C", vec![0x06], 0xac)), bounds);
    assert_eq!(outcome(on_string("I", "abc", "charAt", "(I)C", vec![0x02], 0xac)), bounds);

    // substring then length; an end past the string, and begin > end.
    let substring = |begin: u8, end: u8| {
        body("I", move |p| {
            let s = p.string("abcd") as u8;
            let sub = p.method("java/lang/String", "substring", "(II)Ljava/lang/String;") as u8;
            let length = p.method("java/lang/String", "length", "()I") as u8;
            vec![0x12, s, begin, end, 0xb6, 0, sub, 0xb6, 0, length, 0xac]
        })
    };
    assert_eq!(outcome(substring(0x04, 0x07)), returned(Value::Int(3)));
    assert_eq!(outcome(substring(0x07, 0x07)), returned(Value::Int(0)));
    assert_eq!(outcome(substring(0x03, 0x08)), bounds);
    assert_eq!(outcome(substring(0x05, 0x04)), bounds);

    let pair = |a: &'static str, b: &'static str, name: &'static str, descriptor: &'static str| {
        body("I", move |p| {
            let (a, b) = (p.string(a) as u8, p.string(b) as u8);
            let m = p.method("java/lang/String", name, descriptor) as u8;
            vec![0x12, a, 0x12, b, 0xb6, 0, m, 0xac]
        })
    };
    let compare = |a, b| outcome(pair(a, b, "compareTo", "(Ljava/lang/String;)I"));
    assert_eq!(compare("ab", "ad"), returned(Value::Int(-2)));
    assert_eq!(compare("abc", "a"), returned(Value::Int(2)));
    assert_eq!(compare("a", "a"), returned(Value::Int(0)));
    let equals = |a, b| outcome(pair(a, b, "equals", "(Ljava/lang/Object;)Z"));
    assert_eq!(equals("ab", "ab"), returned(Value::Int(1)));
    assert_eq!(equals("ab", "aB"), returned(Value::Int(0)));

    let concat = body("I", |p| {
        let (a, b) = (p.string("ab") as u8, p.string("cde") as u8);
        let concat = p.method("java/lang/String", "concat", "(Ljava/lang/String;)Ljava/lang/String;") as u8;
        let length = p.method("java/lang/String", "length", "()I") as u8;
        vec![0x12, a, 0x12, b, 0xb6, 0, concat, 0xb6, 0, length, 0xac]
    });
    assert_eq!(outcome(concat), returned(Value::Int(5)));
}

#[test]
fn number_shims() {
    let outcome = |b: Body| run(&b, b"").report.outcome;
    let signum = |arg| outcome(call("I", "java/lang/Integer", "signum", "(I)I", vec![arg], 0xac));
    assert_eq!(signum(0x08), returned(Value::Int(1)));
    assert_eq!(signum(0x03), returned(Value::Int(0)));
    assert_eq!(signum(0x02), returned(Value::Int(-1)));

    let boxed = body("I", |p| {
        let value_of = p.method("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;") as u8;
        let int_value = p.method("java/lang/Integer", "intValue", "()I") as u8;
        vec![0x10, 0xd6, 0xb8, 0, value_of, 0xb6, 0, int_value, 0xac]
    });
    assert_eq!(outcome(boxed), returned(Value::Int(-42)));

    // A double argument, given by its value.
    let math = |name: &'static str, x: f64| {
        outcome(body("D", move |p| {
            let c = p.double(x) as u8;
            let m = p.method("java/lang/Math", name, "(D)D") as u8;
            vec![0x14, 0, c, 0xb8, 0, m, 0xaf]
        }))
    };
    let bits = |o: Outcome| match o {
        Outcome::Returned(Some(Value::Double(d))) => d.to_bits(),
        other => panic!("{other:?}"),
    };
    assert_eq!(bits(math("abs", -0.0)), 0.0f64.to_bits());
    assert_eq!(bits(math("abs", -2.5)), 2.5f64.to_bits());
    assert_eq!(bits(math("floor", -0.0)), (-0.0f64).to_bits());
    assert_eq!(bits(math("floor", -0.5)), (-1.0f64).to_bits());
    assert_eq!(bits(math("sqrt", 2.0)), 0x3FF6_A09E_667F_3BCD);
    assert_eq!(bits(math("sqrt", -0.0)), (-0.0f64).to_bits());

    let raw = body("J", |p| {
        let c = p.double(-0.0) as u8;
        let m = p.method("java/lang/Double", "doubleToRawLongBits", "(D)J") as u8;
        vec![0x14, 0, c, 0xb8, 0, m, 0xad]
    });
    assert_eq!(outcome(raw), returned(Value::Long(i64::MIN)));

    let floor = |name: &'static str, a: i64, b: i64| {
        outcome(body("J", move |p| {
            let (a, b) = (p.long(a) as u8, p.long(b) as u8);
            let m = p.method("java/lang/Math", name, "(JJ)J") as u8;
            vec![0x14, 0, a, 0x14, 0, b, 0xb8, 0, m, 0xad]
        }))
    };
    for (a, b, q, r) in [(7, 2, 3, 1), (-7, 2, -4, 1), (7, -2, -4, -1), (-7, -2, 3, -1), (-6, 2, -3, 0), (i64::MIN, -1, i64::MIN, 0)] {
        assert_eq!(floor("floorDiv", a, b), returned(Value::Long(q)), "{a} {b}");
        assert_eq!(floor("floorMod", a, b), returned(Value::Long(r)), "{a} {b}");
    }
    for name in ["floorDiv", "floorMod"] {
        let want = Outcome::Threw { class: "java/lang/ArithmeticException".into(), message: None };
        assert_eq!(floor(name, 1, 0), want);
    }
}

/// Every byte value through `putchar`, `print`/`println` and `getBytes` +
/// `write`: the machine compares bytes, never decoded text (SM17).
#[test]
fn output_shims_write_exact_bytes() {
    let every: Vec<u8> = (0..=255).collect();
    let putchar = body("V", |p| {
        let m = p.method("env/BFRuntime", "putchar", "(I)V") as u8;
        let mut code = Vec::new();
        for byte in 0..=255u16 {
            // 256 + byte: only the low byte is written.
            let [hi, lo] = (256 + byte).to_be_bytes();
            code.extend_from_slice(&[0x11, hi, lo, 0xb8, 0, m]);
        }
        code.push(0xb1);
        code
    });
    assert_eq!(run(&putchar, b"").stdout, every);

    let print = body("V", |p| {
        let out = p.field("java/lang/System", "out", "Ljava/io/PrintStream;") as u8;
        let err = p.field("java/lang/System", "err", "Ljava/io/PrintStream;") as u8;
        let print = p.method("java/io/PrintStream", "print", "(J)V") as u8;
        let flush = p.method("java/io/PrintStream", "flush", "()V") as u8;
        let println = p.method("env/BasicRuntime", "println", "(J)V") as u8;
        let min = p.long(i64::MIN) as u8;
        vec![
            0xb2, 0, out, 0x14, 0, min, 0xb6, 0, print, 0xb2, 0, err, 0x0a, 0xb6, 0, print, 0x14, 0, min, 0xb8, 0,
            println, 0xb2, 0, out, 0xb6, 0, flush, 0xb1,
        ]
    });
    let ran = run(&print, b"");
    assert_eq!(ran.stdout, b"-9223372036854775808-9223372036854775808\n");
    assert_eq!(ran.stderr, b"1");

    // "é€𝄞\u{0}" as Latin-1: é is one byte, the others are '?', and the
    // surrogate pair is one '?'.
    let write = |offset: u8, length: u8| {
        body("V", move |p| {
            let out = p.field("java/lang/System", "out", "Ljava/io/PrintStream;") as u8;
            let s = p.string("\u{e9}\u{20ac}ab") as u8;
            let charset = p.string("ISO-8859-1") as u8;
            let get = p.method("java/lang/String", "getBytes", "(Ljava/lang/String;)[B") as u8;
            let write = p.method("java/io/PrintStream", "write", "([BII)V") as u8;
            vec![0xb2, 0, out, 0x12, s, 0x12, charset, 0xb6, 0, get, offset, length, 0xb6, 0, write, 0xb1]
        })
    };
    assert_eq!(run(&write(0x03, 0x07), b"").stdout, b"\xe9?ab");
    assert_eq!(run(&write(0x04, 0x05), b"").stdout, b"?a");
    let past = Outcome::Threw { class: "java/lang/IndexOutOfBoundsException".into(), message: None };
    assert_eq!(run(&write(0x04, 0x07), b"").report.outcome, past);
}

#[test]
fn getchar_reads_every_byte_then_zero() {
    let read = body("I", |p| {
        let get = p.method("env/BFRuntime", "getchar", "()I") as u8;
        let put = p.method("env/BFRuntime", "putchar", "(I)V") as u8;
        // Copy 256 bytes, then return what end of input reads as.
        //  0: sipush 256; istore_0
        //  4: getchar; putchar; iinc by hand; ifne 4
        vec![
            0x11, 1, 0, 0x3b, 0xb8, 0, get, 0xb8, 0, put, 0x1a, 0x04, 0x64, 0x59, 0x3b, 0x9a, 0xff, 0xf5, 0xb8, 0, get,
            0xac,
        ]
    });
    let every: Vec<u8> = (0..=255).collect();
    let ran = run(&read, &every);
    assert_eq!(ran.stdout, every);
    assert_eq!(ran.report.outcome, returned(Value::Int(0)));
}

#[test]
fn the_tape_is_one_array_of_30000_zero_bytes() {
    let tape = body("I", |p| {
        let t = p.field("env/BFRuntime", "__tape", "[B") as u8;
        // tape[0] = -1; return tape.length + tape[0] + tape[1]
        vec![
            0xb2, 0, t, 0x03, 0x02, 0x54, 0xb2, 0, t, 0xbe, 0xb2, 0, t, 0x03, 0x33, 0x60, 0xb2, 0, t, 0x04, 0x33, 0x60,
            0xac,
        ]
    });
    assert_eq!(run(&tape, b"").report.outcome, returned(Value::Int(29_999)));
}

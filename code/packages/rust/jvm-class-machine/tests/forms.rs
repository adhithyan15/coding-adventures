//! One result and one negative test per modelled instruction form (LANG110
//! SM21), and a check that the table of forms and the tests agree (SM22).
//!
//! Every expectation is written from JVMS §6.5, not taken from a back end.

mod common;

use common::*;
use jvm_class_machine::{LoadCode, LoadError, Outcome, Value, FORMS};
use std::collections::BTreeSet;

// The shared constant pool: `pool()` asserts these indices.
const INT: u8 = 1; // Integer 100000
const STR: u8 = 3; // String "hi"
const LONG: u8 = 4; // Long 2^40
const DOUBLE: u8 = 6; // Double 2.5
const RTE: u8 = 9; // class RuntimeException
const INIT: u8 = 15; // RuntimeException.<init>(String)
const G: u8 = 21; // static field T.g : J
const TWICE: u8 = 27; // static method T.twice(J)J
const LENGTH: u8 = 33; // String.length()I
const INTEGER: u8 = 35; // class Integer
const STRING: u8 = 37; // class String
const MISSING: u8 = 43; // static method T.missing()V

fn pool() -> Pool {
    let mut p = Pool::new();
    assert_eq!(p.int(100_000), u16::from(INT));
    assert_eq!(p.string("hi"), u16::from(STR));
    assert_eq!(p.long(1 << 40), u16::from(LONG));
    assert_eq!(p.double(2.5), u16::from(DOUBLE));
    assert_eq!(p.class("java/lang/RuntimeException"), u16::from(RTE));
    assert_eq!(p.method("java/lang/RuntimeException", "<init>", "(Ljava/lang/String;)V"), u16::from(INIT));
    assert_eq!(p.field("T", "g", "J"), u16::from(G));
    assert_eq!(p.method("T", "twice", "(J)J"), u16::from(TWICE));
    assert_eq!(p.method("java/lang/String", "length", "()I"), u16::from(LENGTH));
    assert_eq!(p.class("java/lang/Integer"), u16::from(INTEGER));
    assert_eq!(p.class("java/lang/String"), u16::from(STRING));
    assert_eq!(p.method("T", "missing", "()V"), u16::from(MISSING));
    p
}

/// Class `T` with the method under test `t()R`.
fn test_class(ret: &str, code: &[u8]) -> Vec<u8> {
    // long twice(long x) { return x + x; }
    let twice = Method::new("twice", "(J)J", &[0x16, 0, 0x16, 0, 0x61, 0xad]);
    class_bytes(pool(), &[("g", "J")], &[Method::new("t", &format!("(){ret}"), code), twice])
}

#[derive(Debug, Clone, Copy)]
enum Bad {
    Load(LoadCode),
    Unmodelled,
    Throws(&'static str),
}

struct Row {
    op: u8,
    ret: &'static str,
    good: Vec<u8>,
    want: Value,
    bad: (&'static str, Vec<u8>, Bad),
}

use Value::{Double as D, Float as F, Int as I, Long as J};

fn rows() -> Vec<Row> {
    let mut rows = Vec::new();
    let mut row = |op: u8, ret: &'static str, good: &[u8], want: Value, bad_ret: &'static str, bad: &[u8], why: Bad| {
        rows.push(Row { op, ret, good: good.to_vec(), want, bad: (bad_ret, bad.to_vec(), why) });
    };
    use Bad::{Load, Throws, Unmodelled};
    use LoadCode as L;
    let ty = Load(L::Type);
    let under = Load(L::StackDepth);
    let local = Load(L::Local);
    let target = Load(L::BranchTarget);
    let cp = Load(L::ConstantPool);

    // Constants.  Returning the wrong type is rejected.
    row(0x01, "I", &[0x01, 0xc6, 0, 5, 0x03, 0xac, 0x04, 0xac], I(1), "I", &[0x01, 0xac], ty);
    for (op, v) in [(0x02u8, -1), (0x03, 0), (0x04, 1), (0x05, 2), (0x06, 3), (0x07, 4), (0x08, 5)] {
        row(op, "I", &[op, 0xac], I(v), "J", &[op, 0xad], ty);
    }
    for (op, v) in [(0x09u8, 0), (0x0a, 1)] {
        row(op, "J", &[op, 0xad], J(v), "I", &[op, 0xac], ty);
    }
    for (op, v) in [(0x0bu8, 0.0), (0x0c, 1.0), (0x0d, 2.0)] {
        row(op, "F", &[op, 0xae], F(v), "I", &[op, 0xac], ty);
    }
    for (op, v) in [(0x0eu8, 0.0), (0x0f, 1.0)] {
        row(op, "D", &[op, 0xaf], D(v), "J", &[op, 0xad], ty);
    }
    row(0x10, "I", &[0x10, 0x80, 0xac], I(-128), "I", &[0x10], Load(L::Instruction));
    row(0x11, "I", &[0x11, 0x80, 0x00, 0xac], I(-32768), "I", &[0x11, 0], Load(L::Instruction));
    row(0x12, "I", &[0x12, INT, 0xac], I(100_000), "J", &[0x12, LONG, 0xad], cp);
    row(0x13, "I", &[0x13, 0, INT, 0xac], I(100_000), "I", &[0x13, 0x7f, 0xff, 0xac], cp);
    row(0x14, "J", &[0x14, 0, LONG, 0xad], J(1 << 40), "I", &[0x14, 0, INT, 0xac], cp);

    // Locals.  Reading a local nothing wrote is rejected.
    row(0x15, "I", &[0x08, 0x36, 4, 0x15, 4, 0xac], I(5), "I", &[0x15, 4, 0xac], local);
    row(0x16, "J", &[0x0a, 0x37, 4, 0x16, 4, 0xad], J(1), "J", &[0x16, 4, 0xad], local);
    row(0x17, "F", &[0x0d, 0x38, 4, 0x17, 4, 0xae], F(2.0), "F", &[0x17, 4, 0xae], local);
    row(0x18, "D", &[0x0f, 0x39, 4, 0x18, 4, 0xaf], D(1.0), "D", &[0x18, 4, 0xaf], local);
    row(0x19, "I", &[0x12, STR, 0x3a, 4, 0x19, 4, 0xb6, 0, LENGTH, 0xac], I(2), "I", &[0x19, 4, 0xbe, 0xac], local);
    for n in 0..4u8 {
        row(0x1a + n, "I", &[0x08, 0x36, n, 0x1a + n, 0xac], I(5), "I", &[0x1a + n, 0xac], local);
        // An int stored over the second half of a long breaks the long.
        row(0x3b + n, "I", &[0x07, 0x3b + n, 0x15, n, 0xac], I(4), "J", &[0x0a, 0x37, n, 0x03, 0x3b + n, 0x16, n, 0xad], local);
    }
    // Each store: a value of the wrong type is rejected.
    row(0x36, "I", &[0x08, 0x36, 6, 0x15, 6, 0xac], I(5), "I", &[0x0a, 0x36, 0, 0x03, 0xac], ty);
    row(0x37, "J", &[0x0a, 0x37, 0, 0x16, 0, 0xad], J(1), "J", &[0x04, 0x37, 0, 0x0a, 0xad], ty);
    row(0x38, "F", &[0x0c, 0x38, 0, 0x17, 0, 0xae], F(1.0), "F", &[0x04, 0x38, 0, 0x0c, 0xae], ty);
    row(0x39, "D", &[0x0f, 0x39, 0, 0x18, 0, 0xaf], D(1.0), "D", &[0x0a, 0x39, 0, 0x0f, 0xaf], ty);
    row(0x3a, "I", &[0x12, STR, 0x3a, 0, 0x19, 0, 0xb6, 0, LENGTH, 0xac], I(2), "I", &[0x04, 0x3a, 0, 0x03, 0xac], ty);

    // Arrays.  Each: make one, store at 1, load it back.  Bad: index 2 of 2.
    let array = |atype: u8, value: u8, store: u8, load: u8, ret_op: u8| {
        vec![0x05, 0xbc, atype, 0x59, 0x04, value, store, 0x04, load, ret_op]
    };
    let past = |atype: u8, load: u8, ret_op: u8| vec![0x05, 0xbc, atype, 0x05, load, ret_op];
    let oob = Throws("java/lang/ArrayIndexOutOfBoundsException");
    for (load, store, atype, value, ret, ret_op, want) in [
        (0x2eu8, 0x4fu8, 10u8, 0x08u8, "I", 0xacu8, I(5)),
        (0x2f, 0x50, 11, 0x0a, "J", 0xad, J(1)),
        (0x30, 0x51, 6, 0x0d, "F", 0xae, F(2.0)),
        (0x31, 0x52, 7, 0x0f, "D", 0xaf, D(1.0)),
        (0x33, 0x54, 8, 0x08, "I", 0xac, I(5)),
    ] {
        row(load, ret, &array(atype, value, store, load, ret_op), want, ret, &past(atype, load, ret_op), oob);
        // Storing into an int[] with the wrong array instruction is rejected.
        let wrong = if atype == 10 { 11 } else { 10 };
        row(store, ret, &array(atype, value, store, load, ret_op), want, ret, &array(wrong, value, store, load, ret_op), ty);
    }
    // aaload / aastore on a String[].
    let strings = |store_value: &[u8], index: u8| {
        let mut code = vec![0x05, 0xbd, 0, STRING, 0x59, 0x04];
        code.extend_from_slice(store_value);
        code.extend_from_slice(&[0x53, index, 0x32, 0xb6, 0, LENGTH, 0xac]);
        code
    };
    row(0x32, "I", &strings(&[0x12, STR], 0x04), I(2), "I", &strings(&[0x12, STR], 0x03), Throws("java/lang/NullPointerException"));
    row(0x53, "I", &strings(&[0x12, STR], 0x04), I(2), "I", &[0x05, 0xbd, 0, STRING, 0x04, 0x04, 0x53, 0x03, 0xac], ty);

    // Stack shuffles.  Splitting a long is rejected.
    row(0x59, "I", &[0x08, 0x59, 0x60, 0xac], I(10), "J", &[0x0a, 0x59, 0xad], ty);
    row(0x5c, "J", &[0x0a, 0x5c, 0x61, 0xad], J(2), "J", &[0x0a, 0x03, 0x5c, 0xad], ty);
    row(0x5f, "I", &[0x08, 0x04, 0x5f, 0x64, 0xac], I(-4), "J", &[0x0a, 0x5f, 0xad], ty);

    // int and long arithmetic.  5 op 3, so that a swapped operand order or the
    // wrong operation shows.  Bad: a missing operand.
    for (op, want) in [(0x60u8, 8), (0x64, 2), (0x68, 15), (0x6c, 1), (0x70, 2), (0x7e, 1), (0x80, 7), (0x82, 6), (0x78, 40), (0x7a, 0)] {
        row(op, "I", &[0x08, 0x06, op, 0xac], I(want), "I", &[0x08, op, 0xac], under);
    }
    // long: the operands are 2^40 and 3.
    let big = 1i64 << 40;
    for (op, want) in [(0x61u8, big + 3), (0x65, big - 3), (0x69, big * 3), (0x6d, big / 3), (0x71, big % 3), (0x7f, 0), (0x81, big | 3), (0x83, big ^ 3)] {
        row(op, "J", &[0x14, 0, LONG, 0x06, 0x85, op, 0xad], J(want), "J", &[0x0a, op, 0xad], under);
    }
    // long shifts take an int count: -8 by 1.
    let minus8 = [0x10u8, 0xf8, 0x85];
    for (op, want) in [(0x79u8, -16i64), (0x7b, -4), (0x7d, ((u64::MAX - 7) >> 1) as i64)] {
        let good = [&minus8[..], &[0x04, op, 0xad]].concat();
        row(op, "J", &good, J(want), "J", &[0x0a, 0x0a, op, 0xad], ty);
    }
    // float and double: 1 op 2.
    for (op, want) in [(0x62u8, 3.0f32), (0x66, -1.0), (0x6a, 2.0), (0x6e, 0.5)] {
        row(op, "F", &[0x0c, 0x0d, op, 0xae], F(want), "F", &[0x0c, 0x04, op, 0xae], ty);
    }
    for (op, want) in [(0x63u8, 3.5f64), (0x67, -1.5), (0x6b, 2.5), (0x6f, 0.4)] {
        row(op, "D", &[0x0f, 0x14, 0, DOUBLE, op, 0xaf], D(want), "D", &[0x0f, 0x0a, op, 0xaf], ty);
    }
    row(0x74, "I", &[0x08, 0x74, 0xac], I(-5), "I", &[0x0a, 0x74, 0xac], ty);
    row(0x75, "J", &[0x0a, 0x75, 0xad], J(-1), "J", &[0x04, 0x75, 0xad], ty);
    row(0x76, "F", &[0x0c, 0x76, 0xae], F(-1.0), "F", &[0x04, 0x76, 0xae], ty);
    row(0x77, "D", &[0x0f, 0x77, 0xaf], D(-1.0), "D", &[0x0a, 0x77, 0xaf], ty);

    // Conversions.
    row(0x85, "J", &[0x02, 0x85, 0xad], J(-1), "J", &[0x0a, 0x85, 0xad], ty);
    row(0x87, "D", &[0x02, 0x87, 0xaf], D(-1.0), "D", &[0x0a, 0x87, 0xaf], ty);
    // l2i keeps the low 32 bits: 2^40 becomes 0.
    row(0x88, "I", &[0x14, 0, LONG, 0x88, 0xac], I(0), "I", &[0x04, 0x88, 0xac], ty);
    row(0x8a, "D", &[0x14, 0, LONG, 0x8a, 0xaf], D(1_099_511_627_776.0), "D", &[0x0f, 0x8a, 0xaf], ty);
    // d2i truncates toward zero; d2l saturates.
    row(0x8e, "I", &[0x14, 0, DOUBLE, 0x77, 0x8e, 0xac], I(-2), "I", &[0x0a, 0x8e, 0xac], ty);
    row(0x8f, "J", &[0x0f, 0x0e, 0x6f, 0x8f, 0xad], J(i64::MAX), "J", &[0x0a, 0x8f, 0xad], ty);

    // Comparisons.
    row(0x94, "I", &[0x09, 0x0a, 0x94, 0xac], I(-1), "I", &[0x04, 0x04, 0x94, 0xac], ty);
    // 0.0/0.0 is NaN: dcmpl gives -1, dcmpg gives 1.
    let nan = [0x0e, 0x0e, 0x6f, 0x0f];
    row(0x97, "I", &[&nan[..], &[0x97, 0xac]].concat(), I(-1), "I", &[0x0a, 0x0a, 0x97, 0xac], ty);
    row(0x98, "I", &[&nan[..], &[0x98, 0xac]].concat(), I(1), "I", &[0x0a, 0x0a, 0x98, 0xac], ty);

    // Branches: `value; if -> 1 else 0`.  Bad: a target inside an instruction.
    let branch = |setup: &[u8], op: u8| [setup, &[op, 0, 5, 0x03, 0xac, 0x04, 0xac]].concat();
    for (op, taken) in [(0x99u8, [false, true, false]), (0x9a, [true, false, true]), (0x9b, [true, false, false]), (0x9c, [false, true, true]), (0x9d, [false, false, true]), (0x9e, [true, true, false])] {
        for (value, taken) in [0x02u8, 0x03, 0x04].into_iter().zip(taken) {
            row(op, "I", &branch(&[value], op), I(i32::from(taken)), "I", &[0x03, op, 0, 2, 0x03, 0xac], target);
        }
    }
    for (op, taken) in [(0x9fu8, [false, true, false]), (0xa0, [true, false, true]), (0xa1, [true, false, false]), (0xa2, [false, true, true]), (0xa3, [false, false, true]), (0xa4, [true, true, false])] {
        // Compare 0, 1, 2 with 1.
        for (value, taken) in [0x03u8, 0x04, 0x05].into_iter().zip(taken) {
            row(op, "I", &branch(&[value, 0x04], op), I(i32::from(taken)), "I", &[0x03, op, 0, 5, 0x03, 0xac, 0x04, 0xac], under);
        }
    }
    row(0xc6, "I", &branch(&[0x12, STR], 0xc6), I(0), "I", &branch(&[0x04], 0xc6), ty);
    row(0xa7, "I", &[0xa7, 0, 5, 0x03, 0xac, 0x04, 0xac], I(1), "I", &[0xa7, 0x7f, 0, 0x03, 0xac], target);

    // Returns: the instruction must match the descriptor.
    row(0xac, "I", &[0x04, 0xac], I(1), "J", &[0x04, 0xac], ty);
    row(0xad, "J", &[0x0a, 0xad], J(1), "I", &[0x0a, 0xad], ty);
    row(0xae, "F", &[0x0c, 0xae], F(1.0), "D", &[0x0c, 0xae], ty);
    row(0xaf, "D", &[0x0f, 0xaf], D(1.0), "J", &[0x0f, 0xaf], ty);
    // The string is the first object of the run, so its handle is 0.
    row(0xb0, "Ljava/lang/String;", &[0x12, STR, 0xb0], Value::Ref(0), "Ljava/lang/Integer;", &[0x12, STR, 0xb0], ty);
    row(0xb1, "V", &[0xb1], I(0), "I", &[0xb1], ty);

    // Fields and calls.
    row(0xb2, "J", &[0xb2, 0, G, 0xad], J(0), "J", &[0xb2, 0, INT, 0xad], cp);
    row(0xb3, "J", &[0x0a, 0xb3, 0, G, 0xb2, 0, G, 0xad], J(1), "J", &[0x04, 0xb3, 0, G, 0x0a, 0xad], ty);
    row(0xb6, "I", &[0x12, STR, 0xb6, 0, LENGTH, 0xac], I(2), "I", &[0x04, 0xb6, 0, LENGTH, 0xac], ty);
    row(0xb8, "J", &[0x14, 0, LONG, 0xb8, 0, TWICE, 0xad], J(2 << 40), "V", &[0xb8, 0, MISSING, 0xb1], Load(L::Unresolved));
    // new, dup, invokespecial, athrow: the trap shape.  Using the object before
    // its constructor runs is rejected.
    row(0xbb, "I", &[0xbb, 0, RTE, 0x59, 0x12, STR, 0xb7, 0, INIT, 0x3a, 0, 0x04, 0xac], I(1), "I", &[0xbb, 0, INTEGER, 0x03, 0xac], Unmodelled);
    row(0xb7, "I", &[0xbb, 0, RTE, 0x59, 0x12, STR, 0xb7, 0, INIT, 0x3a, 0, 0x04, 0xac], I(1), "V", &[0x12, STR, 0x12, STR, 0xb7, 0, INIT, 0xb1], Load(L::Uninitialised));
    // athrow's result is checked on its own below.
    row(0xbf, "I", &[0xbf], I(0), "V", &[0x04, 0xbf], ty);

    row(0xbc, "I", &[0x08, 0xbc, 11, 0xbe, 0xac], I(5), "I", &[0x02, 0xbc, 11, 0xbe, 0xac], Throws("java/lang/NegativeArraySizeException"));
    row(0xbd, "I", &[0x08, 0xbd, 0, STRING, 0xbe, 0xac], I(5), "I", &[0x0a, 0xbd, 0, STRING, 0xbe, 0xac], ty);
    row(0xbe, "I", &[0x06, 0xbc, 10, 0xbe, 0xac], I(3), "I", &[0x12, STR, 0xbe, 0xac], ty);
    row(0xc0, "I", &[0x12, STR, 0xc0, 0, STRING, 0xb6, 0, LENGTH, 0xac], I(2), "I", &[0x12, STR, 0xc0, 0, INTEGER, 0xbe, 0xac], ty);
    row(0xc1, "I", &[0x12, STR, 0xc1, 0, STRING, 0xac], I(1), "I", &[0x04, 0xc1, 0, STRING, 0xac], ty);
    // wide iload/istore of local 5.
    row(0xc4, "I", &[0x08, 0xc4, 0x36, 0, 5, 0xc4, 0x15, 0, 5, 0xac], I(5), "I", &[0xc4, 0x15, 1, 0, 0xac], local);
    rows
}

#[test]
fn every_form_computes_its_result() {
    for row in rows() {
        let op = row.op;
        // athrow has no value of its own; it is covered below.
        if op == 0xbf {
            continue;
        }
        assert!(row.good.contains(&op), "the positive code for {op:#04x} does not use it");
        let class = load(&test_class(row.ret, &row.good), op);
        let ran = run_class(&class, "t", &[], b"", LIMITS);
        let want = if row.ret == "V" { None } else { Some(row.want) };
        assert_eq!(ran.report.outcome, Outcome::Returned(want), "opcode {op:#04x}: {:?}", row.good);
    }
}

fn load(bytes: &[u8], op: u8) -> jvm_class_machine::Class {
    jvm_class_machine::load(bytes).unwrap_or_else(|e| panic!("opcode {op:#04x}: {e}"))
}

#[test]
fn every_form_has_a_negative_case() {
    for row in rows() {
        let op = row.op;
        let (ret, code, why) = &row.bad;
        assert!(code.contains(&op), "the negative code for {op:#04x} does not use it");
        let loaded = jvm_class_machine::load(&test_class(ret, code));
        match (why, loaded) {
            (Bad::Load(want), Err(LoadError::Rejected { code, detail, .. })) => {
                assert_eq!(code, *want, "opcode {op:#04x}: {detail}");
            }
            (Bad::Unmodelled, Err(LoadError::Unmodelled { .. })) => {}
            (Bad::Throws(class), Ok(loaded)) => {
                let ran = run_class(&loaded, "t", &[], b"", LIMITS);
                let want = Outcome::Threw { class: class.to_string(), message: None };
                assert_eq!(ran.report.outcome, want, "opcode {op:#04x}");
            }
            (why, other) => panic!("opcode {op:#04x}: wanted {why:?}, got {other:?}"),
        }
    }
}

#[test]
fn athrow_throws_the_object_with_its_message() {
    let code = [0xbb, 0, RTE, 0x59, 0x12, STR, 0xb7, 0, INIT, 0xbf];
    let class = load(&test_class("V", &code), 0xbf);
    let ran = run_class(&class, "t", &[], b"", LIMITS);
    let want = Outcome::Threw { class: "java/lang/RuntimeException".into(), message: Some("hi".into()) };
    assert_eq!(ran.report.outcome, want);
    assert_eq!(ran.report.offset, 9);
}

/// SM22: the committed form table and the forms with tests are the same set.
#[test]
fn the_form_table_and_the_tests_agree() {
    let tested: BTreeSet<u8> = rows().iter().map(|r| r.op).collect();
    let table: BTreeSet<u8> = FORMS.iter().map(|(op, _)| *op).collect();
    assert_eq!(table.len(), FORMS.len(), "a duplicate form");
    assert_eq!(tested, table);
}

/// Every opcode outside the table is refused, never skipped.
#[test]
fn every_other_opcode_is_refused() {
    let table: BTreeSet<u8> = FORMS.iter().map(|(op, _)| *op).collect();
    for op in (0..=255u8).filter(|op| !table.contains(op)) {
        let bytes = test_class("V", &[op, 0, 0, 0, 0, 0xb1]);
        match jvm_class_machine::load(&bytes) {
            Err(LoadError::Unmodelled { .. }) => assert!(op <= 0xc9, "{op:#04x}"),
            Err(LoadError::Rejected { code: LoadCode::Instruction, .. }) => assert!(op > 0xc9, "{op:#04x}"),
            other => panic!("opcode {op:#04x}: {other:?}"),
        }
    }
}

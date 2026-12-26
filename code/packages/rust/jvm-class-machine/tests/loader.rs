//! Every load check has a class it rejects (LANG110 SM23), the verifier's joins
//! behave as JVMS §4.10.2 says, and no input makes the machine panic (SM06).

mod common;

use common::*;
use jvm_class_machine::{load, LimitKind, Limits, LoadCode, LoadError, Outcome, Value};

fn one(ret: &str, code: &[u8]) -> Vec<u8> {
    class_bytes(Pool::new(), &[], &[Method::new("t", &format!("(){ret}"), code)])
}

#[track_caller]
fn rejected(bytes: &[u8], want: LoadCode) {
    match load_error(bytes) {
        LoadError::Rejected { code, detail, .. } => assert_eq!(code, want, "{detail}"),
        other => panic!("{other}"),
    }
}

#[track_caller]
fn unmodelled(bytes: &[u8], needle: &str) {
    match load_error(bytes) {
        LoadError::Unmodelled { what, .. } => assert!(what.contains(needle), "{what}"),
        other => panic!("{other}"),
    }
}

fn result(bytes: &[u8], args: &[Value]) -> Outcome {
    run_class(&must_load(bytes), "t", args, b"", LIMITS).report.outcome
}

#[test]
fn format_checks() {
    let good = one("V", &[0xb1]);
    let mut bad = good.clone();
    bad[0] = 0;
    rejected(&bad, LoadCode::Format);
    let mut trailing = good.clone();
    trailing.push(0);
    rejected(&trailing, LoadCode::Format);
    rejected(&good[..good.len() - 1], LoadCode::Format);
    // Version 50 uses the StackMapTable checker, which we do not have (SM11).
    let mut newer = good.clone();
    newer[7] = 50;
    unmodelled(&newer, "class version 50");
    let mut older = good;
    older[7] = 44;
    rejected(&older, LoadCode::Format);
}

#[test]
fn constant_pool_descriptor_and_structure_checks() {
    // A Class entry whose name index points at nothing.
    let mut pool = Pool::new();
    let name = pool.utf8("X");
    let class = pool.class("Y");
    let mut bytes = class_bytes(pool, &[], &[Method::new("t", "()V", &[0xb1])]);
    let at = bytes.windows(3).position(|w| w == [7, 0, class as u8 - 1]).expect("class entry");
    bytes[at + 2] = 0;
    assert_ne!(name, 0);
    rejected(&bytes, LoadCode::ConstantPool);
    rejected(&one("Q", &[0xb1]), LoadCode::Descriptor);
    // A method reference nothing calls still needs a legal descriptor.
    let mut pool = Pool::new();
    pool.method("java/io/PrintStream", "println", "(V)V");
    rejected(&class_bytes(pool, &[], &[Method::new("t", "()V", &[0xb1])]), LoadCode::Descriptor);
    rejected(&class_bytes(Pool::new(), &[("f", "V")], &[]), LoadCode::Descriptor);
    let twice = [Method::new("t", "()V", &[0xb1]), Method::new("t", "()V", &[0xb1])];
    rejected(&class_bytes(Pool::new(), &[], &twice), LoadCode::Structure);
    rejected(&one("V", &[]), LoadCode::Structure);
    unmodelled(&class_bytes(Pool::new(), &[], &[Method::new("<clinit>", "()V", &[0xb1])]), "<clinit>");
}

#[test]
fn falling_off_underflow_and_overflow() {
    rejected(&one("V", &[0x04, 0x3b]), LoadCode::FallsOffEnd);
    rejected(&one("V", &[0x60, 0xb1]), LoadCode::StackDepth);
    let mut shallow = Method::new("t", "()I", &[0x04, 0x04, 0x60, 0xac]);
    shallow.max_stack = 1;
    rejected(&class_bytes(Pool::new(), &[], &[shallow]), LoadCode::StackDepth);
    let mut narrow = Method::new("t", "(J)V", &[0xb1]);
    narrow.max_locals = 1;
    rejected(&class_bytes(Pool::new(), &[], &[narrow]), LoadCode::Local);
    // A loop that pushes each time round meets itself at two depths.
    rejected(&one("V", &[0x04, 0xa7, 0xff, 0xff]), LoadCode::StackDepth);
}

/// `int t(int c)`: `if (c != 0) A else B; join`.
fn diamond(then: &[u8], other: &[u8], join: &[u8]) -> Vec<u8> {
    let mut code = vec![0x1a, 0x9a, 0, (3 + other.len() + 3) as u8];
    code.extend_from_slice(other);
    code.extend_from_slice(&[0xa7, 0, (3 + then.len()) as u8]);
    code.extend_from_slice(then);
    code.extend_from_slice(join);
    class_bytes(Pool::new(), &[], &[Method::new("t", "(I)I", &code)])
}

#[test]
fn joins_merge_types() {
    // Local 1 is an int on one path and a float on the other: unusable.
    let int = [0x04, 0x3c];
    rejected(&diamond(&int, &[0x0c, 0x38, 1], &[0x1b, 0xac]), LoadCode::Local);
    // The same type on both paths is kept.
    let both = diamond(&int, &[0x05, 0x3c], &[0x1b, 0xac]);
    assert_eq!(result(&both, &[Value::Int(1)]), Outcome::Returned(Some(Value::Int(1))));
    assert_eq!(result(&both, &[Value::Int(0)]), Outcome::Returned(Some(Value::Int(2))));
    // Unequal primitive types on the stack are an error.
    rejected(&diamond(&[0x04], &[0x0c], &[0xac]), LoadCode::Type);
    // Different depths are an error.
    rejected(&diamond(&[0x04], &[0x04, 0x04], &[0xac]), LoadCode::StackDepth);
    // null and int[] merge to int[], so arraylength is allowed.
    let arrays = diamond(&[0x01], &[0x06, 0xbc, 10], &[0xbe, 0xac]);
    assert_eq!(result(&arrays, &[Value::Int(0)]), Outcome::Returned(Some(Value::Int(3))));
    // int[] and long[] merge to Object, which is not an array.
    rejected(&diamond(&[0x06, 0xbc, 11], &[0x06, 0xbc, 10], &[0xbe, 0xac]), LoadCode::Type);
}

#[test]
fn references_merge_to_the_common_superclass() {
    // String or Integer: Object. `equals` is not found on Object, but
    // `String.length` shows the merged type is no longer a String.
    let mut pool = Pool::new();
    let s = pool.string("x") as u8;
    let value_of = pool.method("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;") as u8;
    let length = pool.method("java/lang/String", "length", "()I") as u8;
    //  0: iload_0; 1: ifne 9; 4: ldc "x"; 6: goto 13;
    //  9: iconst_1; 10: invokestatic valueOf; 13: invokevirtual length; ireturn
    let code = [0x1a, 0x9a, 0, 8, 0x12, s, 0xa7, 0, 7, 0x04, 0xb8, 0, value_of, 0xb6, 0, length, 0xac];
    let bytes = class_bytes(pool, &[], &[Method::new("t", "(I)I", &code)]);
    match load_error(&bytes) {
        LoadError::Rejected { code: LoadCode::Type, detail, .. } => {
            assert_eq!(detail, "java/lang/Object is not a java/lang/String");
        }
        other => panic!("{other}"),
    }
}

#[test]
fn uninitialised_objects_and_two_word_values() {
    let mut pool = Pool::new();
    let rte = pool.class("java/lang/RuntimeException") as u8;
    // new; athrow, without <init>.
    let bytes = class_bytes(pool, &[], &[Method::new("t", "()V", &[0xbb, 0, rte, 0xbf])]);
    rejected(&bytes, LoadCode::Uninitialised);
    // Reading the second half of a long, and overwriting it.
    rejected(&one("I", &[0x0a, 0x37, 0, 0x1b, 0xac]), LoadCode::Local);
    rejected(&one("J", &[0x0a, 0x37, 0, 0x03, 0x3c, 0x16, 0, 0xad]), LoadCode::Local);
}

#[test]
fn a_handler_sees_the_locals_and_only_the_thrown_object() {
    // local 0 = 7; try { 1/0 } catch (RuntimeException e) { return local 0 }
    let mut pool = Pool::new();
    let rte = pool.class("java/lang/RuntimeException");
    // The handler drops the exception into local 1 and returns local 0.
    let code = [0x10, 7, 0x3b, 0x04, 0x03, 0x6c, 0xac, 0x3a, 1, 0x1a, 0xac];
    let mut method = Method::new("t", "()I", &code);
    method.handlers = vec![[3, 6, 7, rte]];
    let bytes = class_bytes(pool, &[], &[method]);
    assert_eq!(result(&bytes, &[]), Outcome::Returned(Some(Value::Int(7))));

    // A handler's stack holds the throwable, not an int.
    let mut pool = Pool::new();
    let rte = pool.class("java/lang/RuntimeException");
    let mut method = Method::new("t", "()I", &[0x04, 0x03, 0x6c, 0xac, 0x60, 0xac]);
    method.handlers = vec![[0, 3, 4, rte]];
    rejected(&class_bytes(pool, &[], &[method]), LoadCode::Type);
    // A handler range must start on an instruction.
    let mut method = Method::new("t", "()I", &[0x10, 1, 0xac, 0xbf]);
    method.handlers = vec![[1, 2, 3, 0]];
    rejected(&class_bytes(Pool::new(), &[], &[method]), LoadCode::BranchTarget);
}

#[test]
fn an_uncaught_platform_exception_is_not_a_trap() {
    let bytes = one("I", &[0x04, 0x03, 0x6c, 0xac]);
    let want = Outcome::Threw { class: "java/lang/ArithmeticException".into(), message: None };
    assert_eq!(result(&bytes, &[]), want);
}

#[test]
fn unknown_members_are_unmodelled_at_load() {
    let mut pool = Pool::new();
    let sin = pool.method("java/lang/Math", "sin", "(D)D") as u8;
    let bytes = class_bytes(pool, &[], &[Method::new("t", "()D", &[0x0f, 0xb8, 0, sin, 0xaf])]);
    unmodelled(&bytes, "java/lang/Math.sin");
}

#[test]
fn every_budget_is_enforced() {
    let run = |bytes: &[u8], limits: Limits| run_class(&must_load(bytes), "t", &[], b"", limits).report.outcome;
    // goto self.
    let spin = one("V", &[0xa7, 0, 0]);
    assert_eq!(run(&spin, LIMITS), Outcome::Limit(LimitKind::Steps));
    // new long[2^31 - 1] is charged before it is allocated.
    let mut pool = Pool::new();
    let max = pool.int(i32::MAX) as u8;
    let huge = class_bytes(pool, &[], &[Method::new("t", "()V", &[0x12, max, 0xbc, 11, 0x3a, 0, 0xb1])]);
    assert_eq!(run(&huge, LIMITS), Outcome::Limit(LimitKind::Memory));
    // Unbounded recursion.
    let mut pool = Pool::new();
    let me = pool.method("T", "t", "()V") as u8;
    let deep = class_bytes(pool, &[], &[Method::new("t", "()V", &[0xb8, 0, me, 0xb1])]);
    assert_eq!(run(&deep, LIMITS), Outcome::Limit(LimitKind::Frames));
}

#[test]
fn a_huge_frame_is_refused_within_the_verifier_budget() {
    let mut code = Vec::new();
    for _ in 0..2000 {
        code.extend_from_slice(&[0x03, 0x99, 0, 3]);
    }
    code.push(0xb1);
    let mut method = Method::new("t", "()V", &code);
    method.max_locals = u16::MAX;
    unmodelled(&class_bytes(Pool::new(), &[], &[method]), "too large to verify");
}

/// Truncations and single-byte corruptions of a real class: never a panic.
#[test]
fn no_input_panics_the_loader_or_interpreter() {
    let mut pool = Pool::new();
    let rte = pool.class("java/lang/RuntimeException");
    let s = pool.string("Trap.X") as u8;
    let init = pool.method("java/lang/RuntimeException", "<init>", "(Ljava/lang/String;)V") as u8;
    let code = [0x0a, 0x37, 0, 0x16, 0, 0x09, 0x94, 0x99, 0, 4, 0xb1, 0xbb, 0, rte as u8, 0x59, 0x12, s, 0xb7, 0, init, 0xbf];
    let good = class_bytes(pool, &[("g", "J")], &[Method::new("t", "()V", &code)]);
    for length in 0..good.len() {
        assert!(load(&good[..length]).is_err(), "{length}");
    }
    let limits = Limits { steps: 1000, memory: 1 << 16, frames: 8 };
    for at in 0..good.len() {
        for value in [0u8, 1, 2, 4, 0x3f, 0x57, 0x7f, 0x80, 0xc4, 0xff] {
            let mut bytes = good.clone();
            bytes[at] = value;
            if let Ok(class) = load(&bytes) {
                if class.descriptor_of("t") == Some("()V") {
                    let ran = run_class(&class, "t", &[], b"", limits);
                    assert_ne!(ran.report.outcome, Outcome::Fault(jvm_class_machine::Fault::Internal), "byte {at} = {value}");
                }
            }
        }
    }
}

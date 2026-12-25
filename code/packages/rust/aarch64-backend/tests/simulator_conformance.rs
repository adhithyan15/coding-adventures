//! `aarch64-backend` output, **executed** on any host and compared with
//! `vm-core` (LANG109 §9, NJ17).
//!
//! The cases have the shape of `lang-aot/tests/op_conformance.rs`: an
//! `IIRModule` built directly, run by the interpreter (the oracle) and by the
//! simulator, which must agree on stdout, trap kind and returned value.

mod sim;

use std::sync::{Arc, Mutex};

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use sim::{Outcome, SimError};
use vm_core::errors::VMError;
use vm_core::value::Value;

// ── Builders ────────────────────────────────────────────────────────────────

fn var(n: &str) -> Operand {
    Operand::Var(n.into())
}
fn text(s: &str) -> Operand {
    Operand::Str(s.into())
}
fn int(d: &str, n: i64) -> IIRInstr {
    IIRInstr::new("const", Some(d.into()), vec![Operand::Int(n)], "i64")
}
fn op(name: &str, d: &str, srcs: &[&str], ty: &str) -> IIRInstr {
    IIRInstr::new(
        name,
        Some(d.into()),
        srcs.iter().map(|s| var(s)).collect(),
        ty,
    )
}
fn effect(name: &str, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
    IIRInstr::new(name, None, srcs, ty)
}
fn print(v: &str) -> IIRInstr {
    effect("call_builtin", vec![var("print_i64"), var(v)], "void")
}
fn ret(v: &str) -> IIRInstr {
    effect("ret", vec![var(v)], "i64")
}
fn function(name: &str, params: &[&str], body: Vec<IIRInstr>) -> IIRFunction {
    let params = params
        .iter()
        .map(|p| (p.to_string(), "i64".to_string()))
        .collect();
    IIRFunction::new(name, params, "i64", body)
}
fn module(functions: Vec<IIRFunction>) -> IIRModule {
    let mut m = IIRModule::new("simconf", "iir");
    m.entry_point = Some("main".into());
    for f in functions {
        m.add_or_replace(f);
    }
    m
}
/// `main` with `body`, then `return 0`.
fn program(mut body: Vec<IIRInstr>) -> IIRModule {
    body.push(int("__exit", 0));
    body.push(ret("__exit"));
    module(vec![function("main", &[], body)])
}

/// `name` applied to every pair, each result printed.
fn table(name: &str, ty: &str, pairs: &[(i64, i64)]) -> IIRModule {
    let mut body = Vec::new();
    for (i, (a, b)) in pairs.iter().enumerate() {
        let (x, y, r) = (format!("a{i}"), format!("b{i}"), format!("r{i}"));
        body.extend([
            int(&x, *a),
            int(&y, *b),
            op(name, &r, &[&x, &y], ty),
            print(&r),
        ]);
    }
    program(body)
}

fn unary(name: &str, values: &[i64]) -> IIRModule {
    let mut body = Vec::new();
    for (i, a) in values.iter().enumerate() {
        let (x, r) = (format!("a{i}"), format!("r{i}"));
        body.extend([int(&x, *a), op(name, &r, &[&x], "i64"), print(&r)]);
    }
    program(body)
}

// ── The two columns ─────────────────────────────────────────────────────────

fn on_vm(module: &IIRModule) -> (Outcome, String) {
    let mut module = module.clone();
    let mut vm = vm_core::VMCore::new();
    let out: Arc<Mutex<String>> = Arc::default();
    let sink = Arc::clone(&out);
    vm.builtins_mut()
        .register("print_i64", move |args: &[Value]| {
            let n = args.first().and_then(Value::as_i64).unwrap_or(0);
            sink.lock().unwrap().push_str(&format!("{n}\n"));
            Ok(Value::Null)
        });
    let outcome = match vm.execute(&mut module, "main", &[]) {
        Ok(v) => Outcome::Returned(v.and_then(|v| v.as_i64()).expect("integer result")),
        Err(VMError::Trap { kind }) => Outcome::Trapped(kind),
        Err(other) => panic!("vm-core: {other}"),
    };
    let stdout = out.lock().unwrap().clone();
    (outcome, stdout)
}

/// [`agrees`] for a trap case: the oracle itself must trap, so that two
/// columns which both return normally cannot pass it.
#[track_caller]
fn both_trap(name: &str, module: IIRModule) {
    let (outcome, _) = on_vm(&module);
    assert!(
        matches!(outcome, Outcome::Trapped(_)),
        "{name}: vm-core gave {outcome:?}"
    );
    agrees(name, module);
}

#[track_caller]
fn agrees(name: &str, module: IIRModule) {
    let (outcome, stdout) = on_vm(&module);
    let run = sim::run(&module).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    assert_eq!((run.outcome, run.stdout), (outcome, stdout), "{name}");
}

const PAIRS: &[(i64, i64)] = &[
    (40, 2),
    (-7, 2),
    (7, -2),
    (-7, -2),
    (0, 5),
    (5, 5),
    (i64::MAX, 1),
    (i64::MIN, 3),
    (1 << 40, 1 << 30),
    (-1, i64::MAX),
];

#[test]
fn integer_arithmetic_matches_vm_core() {
    // Pairs that overflow are left out of add/sub/mul: `vm-core` panics on
    // them in a debug build. So are MIN/-1 and zero divisors (trap cases).
    for name in ["add", "sub", "mul"] {
        agrees(name, table(name, "i64", &PAIRS[..6]));
    }
    for name in ["div", "mod", "i64_div_floor", "i64_mod_floor"] {
        agrees(
            name,
            table(
                name,
                "i64",
                &[
                    (40, 2),
                    (-7, 2),
                    (7, -2),
                    (-7, -2),
                    (0, 5),
                    (i64::MAX, -1),
                    (i64::MIN, 3),
                ],
            ),
        );
    }
    agrees("neg", unary("neg", &[0, 5, -5, i64::MAX]));
}

#[test]
fn checked_arithmetic_and_its_traps_match_vm_core() {
    agrees(
        "add_ovf",
        table(
            "i64_add_ovf",
            "i64",
            &[(1, 2), (i64::MAX, 0), (i64::MIN, 1)],
        ),
    );
    agrees(
        "sub_ovf",
        table(
            "i64_sub_ovf",
            "i64",
            &[(1, 2), (i64::MIN, 0), (-1, i64::MAX)],
        ),
    );
    // SMULH: the high half must be read correctly, or these trap or do not.
    agrees(
        "mul_ovf",
        table(
            "i64_mul_ovf",
            "i64",
            &[(6, -7), (-1, -1), (i64::MIN, 1), (1 << 31, 1 << 31)],
        ),
    );
    agrees("neg_ovf", unary("i64_neg_ovf", &[5, i64::MAX]));
    for (name, a, b) in [
        ("i64_add_ovf", i64::MAX, 1),
        ("i64_sub_ovf", i64::MIN, 1),
        ("i64_mul_ovf", i64::MAX, 2),
        ("i64_mul_ovf", i64::MIN, -1),
        ("i64_mul_ovf", 1 << 32, 1 << 31),
        ("i64_div_floor", i64::MIN, -1),
        ("i64_div_floor", 7, 0),
        ("i64_mod_floor", 7, 0),
    ] {
        // Output written before the trap must survive it.
        both_trap(
            name,
            program(vec![
                int("p", 7),
                print("p"),
                int("a", a),
                int("b", b),
                op(name, "r", &["a", "b"], "i64"),
                print("r"),
            ]),
        );
    }
    both_trap("neg_ovf of MIN", unary("i64_neg_ovf", &[i64::MIN]));
    both_trap(
        "trap",
        program(vec![effect("trap", vec![text("Trap.User")], "void")]),
    );
}

#[test]
fn bitwise_ops_shifts_and_comparisons_match_vm_core() {
    for name in ["and", "or", "xor"] {
        agrees(name, table(name, "i64", PAIRS));
    }
    agrees("not", unary("not", &[0, 5, -1, i64::MIN]));
    agrees("shl/shr", table("shl", "i64", &[(1, 0), (1, 63), (-3, 2)]));
    agrees(
        "shr",
        table("shr", "i64", &[(64, 3), (-64, 3), (i64::MIN, 63)]),
    );
    for name in ["cmp_eq", "cmp_ne", "cmp_lt", "cmp_le", "cmp_gt", "cmp_ge"] {
        agrees(name, table(name, "bool", PAIRS));
    }
}

#[test]
fn branches_and_loops_match_vm_core() {
    // sum = 0; i = 10; while i > 0 { sum += i; i -= 1 }; if sum == 55 print sum
    let body = vec![
        int("sum", 0),
        int("i", 10),
        int("zero", 0),
        int("one", 1),
        effect("label", vec![var("top")], "void"),
        op("cmp_gt", "c", &["i", "zero"], "bool"),
        effect("jmp_if_false", vec![var("c"), var("done")], "void"),
        op("add", "sum", &["sum", "i"], "i64"),
        op("sub", "i", &["i", "one"], "i64"),
        effect("jmp", vec![var("top")], "void"),
        effect("label", vec![var("done")], "void"),
        int("want", 55),
        op("cmp_eq", "ok", &["sum", "want"], "bool"),
        effect("jmp_if_true", vec![var("ok"), var("yes")], "void"),
        ret("zero"),
        effect("label", vec![var("yes")], "void"),
        print("sum"),
    ];
    agrees("loop", program(body));
}

#[test]
fn calls_and_recursion_match_vm_core() {
    // fib(n) = n < 2 ? n : fib(n-1) + fib(n-2), called through a second function.
    let fib = function(
        "fib",
        &["n"],
        vec![
            int("two", 2),
            int("one", 1),
            op("cmp_lt", "c", &["n", "two"], "bool"),
            effect("jmp_if_false", vec![var("c"), var("recurse")], "void"),
            ret("n"),
            effect("label", vec![var("recurse")], "void"),
            op("sub", "a", &["n", "one"], "i64"),
            op("sub", "b", &["n", "two"], "i64"),
            op("call", "x", &["fib", "a"], "i64"),
            op("call", "y", &["fib", "b"], "i64"),
            op("add", "r", &["x", "y"], "i64"),
            ret("r"),
        ],
    );
    // Eight arguments, weighted so that a swapped register changes the answer.
    let names = ["p0", "p1", "p2", "p3", "p4", "p5", "p6", "p7"];
    let mut weigh = vec![int("ten", 10), int("acc", 0)];
    for p in names {
        weigh.push(op("mul", "acc", &["acc", "ten"], "i64"));
        weigh.push(op("add", "acc", &["acc", p], "i64"));
    }
    weigh.push(ret("acc"));
    let mut main: Vec<IIRInstr> = (0..8).map(|k| int(names[k], k as i64 + 1)).collect();
    let mut srcs = vec!["weigh"];
    srcs.extend(names);
    main.extend([
        op("call", "w", &srcs, "i64"),
        print("w"),
        int("n", 10),
        op("call", "f", &["fib", "n"], "i64"),
        print("f"),
        ret("f"),
    ]);
    agrees(
        "calls",
        module(vec![
            function("main", &[], main),
            function("weigh", &names, weigh),
            fib,
        ]),
    );
}

/// More than 61 live values: the frame exceeds STP's reach, so the prologue is
/// `SUB SP` plus two `STR`s and the epilogue `ADD SP`.
#[test]
fn a_large_frame_matches_vm_core() {
    let mut body = vec![int("sum", 0)];
    for k in 0..100 {
        let n = format!("v{k}");
        body.extend([int(&n, k), op("add", "sum", &["sum", &n], "i64")]);
    }
    body.extend([print("sum"), ret("sum")]);
    agrees("large frame", module(vec![function("main", &[], body)]));
}

#[test]
fn memory_operations_match_vm_core() {
    agrees(
        "globals",
        program(vec![
            int("a", 11),
            int("b", 31),
            effect("global_store", vec![text("g"), var("a")], "void"),
            effect("global_store", vec![text("h"), var("b")], "void"),
            IIRInstr::new("global_load", Some("x".into()), vec![text("g")], "i64"),
            IIRInstr::new("global_load", Some("y".into()), vec![text("h")], "i64"),
            print("x"),
            print("y"),
        ]),
    );
    agrees(
        "bytes",
        program(vec![
            int("n", 16),
            op("alloc_bytes", "p", &["n"], "i64"),
            int("i", 3),
            int("v", 0x1FF),
            effect("store_byte", vec![var("p"), var("i"), var("v")], "void"),
            op("load_byte", "r", &["p", "i"], "i64"),
            print("r"),
        ]),
    );
    agrees(
        "arrays",
        program(vec![
            int("n", 3),
            op("alloc_array", "a", &["n"], "array<i64>"),
            int("i", 2),
            int("v", -9),
            effect("array_set", vec![var("a"), var("i"), var("v")], "i64"),
            op("array_get", "r", &["a", "i"], "i64"),
            print("r"),
            op("array_len", "l", &["a"], "i64"),
            print("l"),
        ]),
    );
    let field = |name: &str, d: Option<&str>, srcs: Vec<Operand>| {
        IIRInstr::new(name, d.map(Into::into), srcs, "i64")
    };
    agrees(
        "fields",
        program(vec![
            field("alloc", Some("c"), vec![Operand::Int(16)]),
            int("h", 7),
            int("t", 9),
            field(
                "field_store",
                None,
                vec![var("c"), Operand::Int(0), var("h")],
            ),
            field(
                "field_store",
                None,
                vec![var("c"), Operand::Int(1), var("t")],
            ),
            field("field_load", Some("x"), vec![var("c"), Operand::Int(0)]),
            field("field_load", Some("y"), vec![var("c"), Operand::Int(1)]),
            print("x"),
            print("y"),
        ]),
    );
}

/// An array index out of range is an inline `UDF` in this back end, not a
/// `__twig_trap`; the simulator reports it as such rather than as a success.
#[test]
fn an_out_of_range_array_index_stops_at_udf() {
    let run = sim::run(&program(vec![
        int("n", 3),
        op("alloc_array", "a", &["n"], "array<i64>"),
        op("array_get", "r", &["a", "n"], "i64"),
        print("r"),
    ]))
    .unwrap();
    assert_eq!(
        (run.outcome, run.stdout.as_str()),
        (Outcome::Udf(0xDEAD), "")
    );
}

/// NJ20: what cannot be modelled is an error, never a pass. The simulator has
/// no FP registers, and the host has no string runtime.
#[test]
fn unmodelled_code_is_an_error_not_a_result() {
    let real = IIRInstr::new("const", Some("x".into()), vec![Operand::Float(2.0)], "f64");
    let float = sim::run(&program(vec![real, op("f64_sqrt", "r", &["x"], "f64")]));
    assert!(
        matches!(
            float,
            Err(SimError::Execute(
                aarch64_simulator::AArch64Error::UnknownInstruction { .. }
            ))
        ),
        "{float:?}"
    );
    let builtin = sim::run(&program(vec![effect(
        "call_builtin",
        vec![var("getchar_line")],
        "void",
    )]));
    assert!(matches!(builtin, Err(SimError::Compile(_))), "{builtin:?}");
}

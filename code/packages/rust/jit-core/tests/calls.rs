//! `call` between compiled functions (#23695): `GenericCirJit` against vm-core.
//!
//! Every test runs one module twice, interpreted and with the named functions
//! compiled, and requires the same ending (value or error), the same output
//! and the same instruction count. It also asserts which functions really ran
//! compiled, so nothing here can pass on the interpreter tier.

use std::sync::{Arc, Mutex};

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use jit_core::core::JITCore;
use jit_core::GenericCirJit;
use vm_core::core::VMCore;
use vm_core::{ByteOutput, HostError, VMError, Value};

// ── A tiny assembler ──────────────────────────────────────────────────────

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn int(n: i64) -> Operand {
    Operand::Int(n)
}

fn def(dest: &str, op: &str, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
    IIRInstr::new(op, Some(dest.into()), srcs, ty)
}

fn act(op: &str, srcs: Vec<Operand>) -> IIRInstr {
    IIRInstr::new(op, None, srcs, "void")
}

fn ret(v: Operand) -> IIRInstr {
    IIRInstr::new("ret", None, vec![v], "i64")
}

/// `dest = call callee args…` (no `dest` for an empty name).
fn call(dest: &str, callee: &str, args: &[Operand]) -> IIRInstr {
    let mut srcs = vec![var(callee)];
    srcs.extend_from_slice(args);
    let dest = (!dest.is_empty()).then(|| dest.to_string());
    IIRInstr::new("call", dest, srcs, "i64")
}

fn function(name: &str, params: &[&str], ret_ty: &str, body: Vec<IIRInstr>) -> IIRFunction {
    let params = params.iter().map(|p| (p.to_string(), "i64".to_string())).collect();
    IIRFunction::new(name, params, ret_ty, body)
}

fn module(functions: Vec<IIRFunction>) -> IIRModule {
    let mut m = IIRModule::new("calls", "test");
    for f in functions {
        m.add_or_replace(f);
    }
    m
}

/// `fib(n)`, two recursive calls a level.
fn fib() -> IIRFunction {
    function(
        "fib",
        &["n"],
        "i64",
        vec![
            def("two", "const", vec![int(2)], "i64"),
            def("small", "cmp_lt", vec![var("n"), var("two")], "bool"),
            act("jmp_if_false", vec![var("small"), var("rec")]),
            ret(var("n")),
            act("label", vec![var("rec")]),
            def("a", "sub", vec![var("n"), int(1)], "i64"),
            def("b", "sub", vec![var("n"), int(2)], "i64"),
            call("x", "fib", &[var("a")]),
            call("y", "fib", &[var("b")]),
            def("r", "add", vec![var("x"), var("y")], "i64"),
            ret(var("r")),
        ],
    )
}

/// `main` returning `callee(args…)`.
fn main_calling(callee: &str, args: &[Operand]) -> IIRFunction {
    function("main", &[], "i64", vec![call("r", callee, args), ret(var("r"))])
}

// ── Running both tiers ────────────────────────────────────────────────────

struct Sink(Arc<Mutex<Vec<u8>>>);

impl ByteOutput for Sink {
    fn write_byte(&mut self, byte: u8) -> Result<(), HostError> {
        self.0.lock().unwrap().push(byte);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), HostError> {
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
struct Observed {
    /// The value or the error, as text.
    ending: String,
    output: Vec<u8>,
    instructions: u64,
}

fn ending(result: Result<Option<Value>, VMError>) -> String {
    match result {
        Ok(v) => format!("ok {v:?}"),
        Err(e) => format!("error {e}"),
    }
}

/// Run `main`, compiling `compiled` first. Returns what was observed and the
/// functions whose compiled code ran.
fn run_on(
    module: &IIRModule,
    compiled: &[&str],
    configure: &dyn Fn(&mut VMCore),
) -> (Observed, Vec<String>) {
    let mut module = module.clone();
    let output: Arc<Mutex<Vec<u8>>> = Arc::default();
    let mut vm = VMCore::new();
    vm.set_byte_output(Sink(Arc::clone(&output)));
    configure(&mut vm);
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    for name in compiled {
        assert!(jit.compile(&mut vm, &module, name).unwrap(), "`{name}` must compile");
    }
    let result = jit.execute(&mut vm, &mut module, "main", &[]);
    let stats = jit.cache_stats();
    let mut ran: Vec<String> = stats
        .iter()
        .filter(|(_, s)| s["exec_count"] != "0")
        .map(|(name, _)| name.clone())
        .collect();
    ran.sort();
    let output = output.lock().unwrap().clone();
    let observed = Observed { ending: ending(result), output, instructions: vm.metrics_instrs() };
    (observed, ran)
}

/// Both tiers agree; every function in `compiled` ran compiled.
#[track_caller]
fn assert_parity(module: &IIRModule, compiled: &[&str]) -> Observed {
    let (interpreted, none) = run_on(module, &[], &|_| {});
    assert!(none.is_empty());
    let (jitted, ran) = run_on(module, compiled, &|_| {});
    let mut want: Vec<String> = compiled.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(ran, want, "tier");
    assert_eq!(jitted, interpreted);
    jitted
}

// ── Recursion ─────────────────────────────────────────────────────────────

#[test]
fn recursion_runs_compiled() {
    let m = module(vec![main_calling("fib", &[int(15)]), fib()]);
    let seen = assert_parity(&m, &["main", "fib"]);
    assert_eq!(seen.ending, "ok Some(Int(610))");
}

#[test]
fn mutual_recursion_returns_booleans() {
    let side = |name: &str, other: &str, base: bool| {
        function(
            name,
            &["n"],
            "bool",
            vec![
                def("z", "cmp_eq", vec![var("n"), int(0)], "bool"),
                act("jmp_if_false", vec![var("z"), var("more")]),
                def("k", "const", vec![Operand::Bool(base)], "bool"),
                ret(var("k")),
                act("label", vec![var("more")]),
                def("m", "sub", vec![var("n"), int(1)], "i64"),
                call("r", other, &[var("m")]),
                ret(var("r")),
            ],
        )
    };
    let m = module(vec![
        main_calling("even", &[int(101)]),
        side("even", "odd", true),
        side("odd", "even", false),
    ]);
    let seen = assert_parity(&m, &["main", "even", "odd"]);
    assert_eq!(seen.ending, "ok Some(Bool(false))");
    // One side interpreted: the two tiers alternate down the whole stack.
    assert_parity(&m, &["main", "even"]);
    assert_parity(&m, &["odd"]);
}

// ── Arguments and interpreted callees ─────────────────────────────────────

/// Argument order, observable both ways round.
#[test]
fn arguments_arrive_in_order() {
    let sub = function(
        "sub",
        &["a", "b"],
        "i64",
        vec![def("d", "sub", vec![var("a"), var("b")], "i64"), ret(var("d"))],
    );
    let m = module(vec![main_calling("sub", &[int(50), int(8)]), sub]);
    assert_eq!(assert_parity(&m, &["main", "sub"]).ending, "ok Some(Int(42))");
    assert_eq!(assert_parity(&m, &["main"]).ending, "ok Some(Int(42))");
}

#[test]
fn a_compiled_function_calls_an_interpreted_one() {
    let m = module(vec![main_calling("fib", &[int(10)]), fib()]);
    assert_eq!(assert_parity(&m, &["main"]).ending, "ok Some(Int(55))");
    assert_eq!(assert_parity(&m, &["fib"]).ending, "ok Some(Int(55))");
}

/// A `Bool` for a parameter typed `i64` (as Oct passes one): the compiled
/// callee declines, the call is interpreted, and the `Bool` comes back as
/// one. Nothing aborts.
#[test]
fn an_argument_of_another_kind_is_interpreted() {
    let id = function("id", &["x"], "i64", vec![ret(var("x"))]);
    let main = function(
        "main",
        &[],
        "i64",
        vec![
            def("one", "const", vec![int(1)], "i64"),
            def("b", "cmp_eq", vec![var("one"), var("one")], "bool"),
            call("r", "id", &[var("b")]),
            ret(var("r")),
        ],
    );
    let m = module(vec![main, id]);
    let (interpreted, _) = run_on(&m, &[], &|_| {});
    let (jitted, ran) = run_on(&m, &["main", "id"], &|_| {});
    assert_eq!(ran, ["main"], "`id` must decline the Bool");
    assert_eq!(jitted, interpreted);
    assert_eq!(jitted.ending, "ok Some(Bool(true))");
}

/// A result no register can hold refuses the caller at compile time, but
/// only if it is read.
#[test]
fn an_unholdable_result_refuses_only_a_caller_that_reads_it() {
    let void = function("nothing", &[], "void", vec![act("ret_void", vec![])]);
    let reads = function("main", &[], "i64", vec![call("r", "nothing", &[]), ret(var("r"))]);
    let drops = function(
        "main",
        &[],
        "i64",
        vec![call("r", "nothing", &[]), def("z", "const", vec![int(3)], "i64"), ret(var("z"))],
    );
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    assert!(!jit.compile(&mut vm, &module(vec![reads, void.clone()]), "main").unwrap());
    let m = module(vec![drops, void]);
    assert_parity(&m, &["main", "nothing"]);
}

#[test]
fn a_call_of_a_missing_function_fails_alike() {
    let m = module(vec![function(
        "main",
        &[],
        "void",
        vec![call("", "gone", &[]), act("ret_void", vec![])],
    )]);
    let seen = assert_parity(&m, &["main"]);
    assert!(seen.ending.starts_with("error"), "{seen:?}");
}

/// A compiled `call` carries no float argument: the caller is refused, so
/// the bits are never passed as an integer.
#[test]
fn a_float_argument_refuses_the_caller() {
    let take = function("take", &["x"], "void", vec![act("ret_void", vec![])]);
    for x in [def("x", "const", vec![Operand::Float(65.5)], "f64"), def("x", "const", vec![int(1)], "i64")] {
        let float = matches!(x.srcs[0], Operand::Float(_));
        let main = function(
            "main",
            &[],
            "void",
            vec![x, call("", "take", &[var("x")]), act("ret_void", vec![])],
        );
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
        let m = module(vec![main, take.clone()]);
        assert_eq!(jit.compile(&mut vm, &m, "main").unwrap(), !float);
    }
}

// ── What the compiler assumed, broken ─────────────────────────────────────

/// `main = f(); r + 1`, where `f` returns the global `g`.
fn reads_a_global() -> IIRModule {
    let g = Operand::Str("g".into());
    let f = function(
        "f",
        &[],
        "i64",
        vec![def("v", "global_load", vec![g], "i64"), ret(var("v"))],
    );
    let main = function("main", &[], "i64", vec![call("r", "f", &[]), ret(var("r"))]);
    module(vec![main, f])
}

/// Run a function that stores `value`, then `main` of [`reads_a_global`],
/// on the same VM.
fn after_storing(value: Operand, compile: bool) -> (String, u64) {
    let g = Operand::Str("g".into());
    let mut setup = module(vec![function(
        "setup",
        &[],
        "void",
        vec![act("global_store", vec![g, value]), act("ret_void", vec![])],
    )]);
    let mut m = reads_a_global();
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    if compile {
        assert!(jit.compile(&mut vm, &m, "main").unwrap());
    }
    vm.execute(&mut setup, "setup", &[]).unwrap();
    let result = ending(vm.execute(&mut m, "main", &[]));
    let ran = jit.cache_stats().get("main").map_or("0".into(), |s| s["exec_count"].clone());
    (result, ran.parse().unwrap())
}

/// `VMCore` keeps globals between runs. A value left there of a kind the
/// module never stores sends the caller to the interpreter instead of
/// aborting; one of a kind it could have stored does not.
#[test]
fn a_global_left_by_an_earlier_run_is_checked_on_entry() {
    for value in [Operand::Float(2.5), Operand::Bool(true), Operand::Str("s".into())] {
        let (interpreted, _) = after_storing(value.clone(), false);
        assert_eq!(after_storing(value.clone(), true), (interpreted, 0), "{value:?}");
    }
    // Negative control: an integer is what the compiler assumed.
    assert_eq!(after_storing(int(9), true), ("ok Some(Int(9))".into(), 1));
}

/// An opcode extension may redefine any op, so a VM with one compiles no
/// `call`, and registering one later drops the compiled code.
#[test]
fn an_extended_vm_compiles_no_calls() {
    let m = module(vec![main_calling("fib", &[int(5)]), fib()]);
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    assert!(jit.compile(&mut vm, &m, "main").unwrap());
    assert!(vm.is_jit_compiled("main"));
    vm.register_opcode("noop", Box::new(|_, _, _| Ok(None)));
    assert!(!vm.is_jit_compiled("main"));
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    assert!(!jit.compile(&mut vm, &m, "main").unwrap());
    assert!(jit.compile(&mut vm, &m, "fib").is_ok());
}

/// A callee replaced after compiling, so that it now returns nothing: the
/// caller stops with a typed error and never keeps the register's old word.
#[test]
fn a_callee_that_stops_returning_a_value_is_refused() {
    let old = function("f", &[], "i64", vec![ret(int(7))]);
    let new = function("f", &[], "void", vec![act("ret_void", vec![])]);
    let main = function(
        "main",
        &[],
        "i64",
        vec![def("r", "const", vec![int(1)], "i64"), call("r", "f", &[]), ret(var("r"))],
    );
    let compiled_against = module(vec![main.clone(), old]);
    let mut run = module(vec![main, new]);
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    assert!(jit.compile(&mut vm, &compiled_against, "main").unwrap());
    let error = vm.execute(&mut run, "main", &[]).unwrap_err();
    assert!(matches!(error, VMError::CompiledKindMismatch { .. }), "{error}");
}

// ── Traps and budgets ─────────────────────────────────────────────────────

/// Writes `!`, then traps two calls down.
fn trapping() -> IIRModule {
    let deep = function(
        "deep",
        &[],
        "void",
        vec![
            def("c", "const", vec![int(33)], "u8"),
            act("host_write_byte", vec![var("c")]),
            act("trap", vec![Operand::Str("Trap.User".into())]),
        ],
    );
    let middle =
        function("middle", &[], "void", vec![call("", "deep", &[]), act("ret_void", vec![])]);
    let main = function("main", &[], "void", vec![call("", "middle", &[]), act("ret_void", vec![])]);
    module(vec![main, middle, deep])
}

#[test]
fn a_trap_in_a_callee_keeps_its_kind() {
    let m = trapping();
    for compiled in [&["main", "middle", "deep"][..], &["main"], &["deep"], &["middle"]] {
        let seen = assert_parity(&m, compiled);
        assert_eq!(seen.ending, "error trap: Trap.User", "{compiled:?}");
        assert_eq!(seen.output, b"!");
    }
}

/// `down()` calls itself for ever.
fn endless() -> IIRModule {
    let down = function("down", &[], "i64", vec![call("r", "down", &[]), ret(var("r"))]);
    module(vec![main_calling("down", &[]), down])
}

#[test]
fn unbounded_recursion_ends_at_the_same_depth() {
    let m = endless();
    let seen = assert_parity(&m, &["main", "down"]);
    assert_eq!(seen.ending, r#"error call stack depth 512 exceeded calling "down""#);
    for limit in [1usize, 2, 7] {
        let configure = move |vm: &mut VMCore| vm.max_frames = limit;
        let interpreted = run_on(&m, &[], &configure).0;
        assert_eq!(run_on(&m, &["main", "down"], &configure).0, interpreted, "{limit}");
    }
}

/// A recursion that stops exactly at the limit, and one that is one past it.
#[test]
fn the_last_allowed_depth_is_the_same() {
    let count = function(
        "count",
        &["n"],
        "i64",
        vec![
            def("z", "cmp_le", vec![var("n"), int(0)], "bool"),
            act("jmp_if_false", vec![var("z"), var("more")]),
            ret(var("n")),
            act("label", vec![var("more")]),
            def("m", "sub", vec![var("n"), int(1)], "i64"),
            call("r", "count", &[var("m")]),
            ret(var("r")),
        ],
    );
    // `main` plus `count(n) … count(0)` is n + 2 frames.
    for (n, fits) in [(510, true), (511, false)] {
        let m = module(vec![main_calling("count", &[int(n)]), count.clone()]);
        let seen = assert_parity(&m, &["main", "count"]);
        assert_eq!(seen.ending.starts_with("ok"), fits, "count({n}): {seen:?}");
    }
}

/// The register-slot budget is spent frame by frame, as the interpreter
/// spends it, at every budget from nothing to plenty.
#[test]
fn the_register_budget_runs_out_alike() {
    let m = module(vec![main_calling("fib", &[int(6)]), fib()]);
    let mut endings = std::collections::BTreeSet::new();
    for budget in 0..80usize {
        let configure = move |vm: &mut VMCore| vm.max_register_slots = budget;
        let interpreted = run_on(&m, &[], &configure).0;
        assert_eq!(run_on(&m, &["main", "fib"], &configure).0, interpreted, "budget {budget}");
        endings.insert(interpreted.ending);
    }
    assert!(endings.len() > 2, "the sweep must cross the budget: {endings:?}");
}

/// Every step limit, from 1 to past the end of the run, stops both tiers at
/// the same instruction with the same output.
#[test]
fn the_step_limit_stops_both_tiers_at_the_same_instruction() {
    let shout = function(
        "shout",
        &["n"],
        "void",
        vec![
            def("i", "const", vec![int(0)], "i64"),
            act("label", vec![var("top")]),
            def("more", "cmp_lt", vec![var("i"), var("n")], "bool"),
            act("jmp_if_false", vec![var("more"), var("end")]),
            def("c", "const", vec![int(46)], "u8"),
            act("host_write_byte", vec![var("c")]),
            def("i", "add", vec![var("i"), int(1)], "i64"),
            act("jmp", vec![var("top")]),
            act("label", vec![var("end")]),
            act("ret_void", vec![]),
        ],
    );
    let main = function(
        "main",
        &[],
        "i64",
        vec![
            def("three", "const", vec![int(3)], "i64"),
            call("", "shout", &[var("three")]),
            call("r", "fib", &[var("three")]),
            act("global_store", vec![Operand::Str("g".into()), var("r")]),
            ret(var("r")),
        ],
    );
    let m = module(vec![main, shout, fib()]);
    let total = assert_parity(&m, &["main", "shout", "fib"]).instructions;
    for limit in 1..=total + 2 {
        let configure = move |vm: &mut VMCore| vm.max_instructions = Some(limit);
        let interpreted = run_on(&m, &[], &configure).0;
        for compiled in [&["main", "shout", "fib"][..], &["main"], &["shout"]] {
            assert_eq!(run_on(&m, compiled, &configure).0, interpreted, "{limit} {compiled:?}");
        }
    }
}

// ── The core prelude ──────────────────────────────────────────────────────

/// A program that prints with `print_i64` runs with `main` compiled, and so
/// does the whole prelude chain below it.
#[test]
fn print_i64_runs_with_main_compiled() {
    let main = function(
        "main",
        &[],
        "void",
        vec![
            def("v", "const", vec![int(-305)], "i64"),
            act("call_builtin", vec![var("print_i64"), var("v")]),
            act("ret_void", vec![]),
        ],
    );
    let mut m = module(vec![main]);
    iir_builtin_lowering::lower_core_io(&mut m).unwrap();
    let seen = assert_parity(&m, &["main", "__prelude_print_i64", "__prelude_write_i64"]);
    assert_eq!(seen.output, b"-305\n");
}

/// The profile types nothing about a call: an `any` call that has only ever
/// returned small integers is not treated as a `u8`.
#[test]
fn a_profiled_callee_type_does_not_change_the_caller() {
    let mut call = call("r", "big", &[var("n")]);
    call.type_hint = "any".into();
    call.observed_type = Some("u8".into());
    call.observation_count = 100;
    let big = function("big", &["x"], "i64", vec![ret(var("x"))]);
    let main = function(
        "main",
        &[],
        "i64",
        vec![def("n", "const", vec![int(1000)], "i64"), call, ret(var("r"))],
    );
    let m = module(vec![main, big]);
    assert_eq!(assert_parity(&m, &["main", "big"]).ending, "ok Some(Int(1000))");
}

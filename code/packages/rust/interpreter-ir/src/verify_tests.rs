//! Tests for the verifier: one negative case per rule, each asserting the
//! typed variant; positive cases; and a mutation test for the promise that
//! `verify` never panics.

use super::*;
use crate::module_exports::{IIRExport, IIRImport};
use VerifyError as E;

// ---------------------------------------------------------------------------
// Builders
// ---------------------------------------------------------------------------

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}
fn int(n: i64) -> Operand {
    Operand::Int(n)
}
fn lit(s: &str) -> Operand {
    Operand::Str(s.into())
}
fn ins(op: &str, dest: Option<&str>, srcs: Vec<Operand>) -> IIRInstr {
    IIRInstr::new(op, dest.map(String::from), srcs, "i64")
}
fn typed(op: &str, dest: Option<&str>, srcs: Vec<Operand>, hint: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(String::from), srcs, hint)
}
fn konst(dest: &str, n: i64) -> IIRInstr {
    ins("const", Some(dest), vec![int(n)])
}
fn label(name: &str) -> IIRInstr {
    ins("label", None, vec![var(name)])
}
fn jmp(name: &str) -> IIRInstr {
    ins("jmp", None, vec![var(name)])
}
fn jmp_if(cond: &str, name: &str) -> IIRInstr {
    ins("jmp_if_true", None, vec![var(cond), var(name)])
}
fn ret_void() -> IIRInstr {
    ins("ret_void", None, vec![])
}
fn func(name: &str, params: &[&str], body: Vec<IIRInstr>) -> IIRFunction {
    let params = params.iter().map(|p| (p.to_string(), "i64".to_string())).collect();
    IIRFunction::new(name, params, "void", body)
}
fn module(functions: Vec<IIRFunction>) -> IIRModule {
    let mut m = IIRModule::new("m", "iir");
    m.functions = functions;
    m
}
/// A module whose only function is `main` with `body`.
fn main_with(body: Vec<IIRInstr>) -> IIRModule {
    module(vec![func("main", &[], body)])
}
/// `body` followed by `ret_void`.
fn then_ret(mut body: Vec<IIRInstr>) -> IIRModule {
    body.push(ret_void());
    main_with(body)
}

fn errors_with(m: &IIRModule, options: &VerifyOptions<'_>) -> Vec<VerifyError> {
    verify_with(m, options).err().map_or_else(Vec::new, |r| r.errors)
}
fn errors(m: &IIRModule) -> Vec<VerifyError> {
    errors_with(m, &VerifyOptions::default())
}
fn lowered(column: ColumnId) -> VerifyOptions<'static> {
    VerifyOptions { stage: StageId::Lowered(column), ..Default::default() }
}
fn experimental() -> VerifyOptions<'static> {
    VerifyOptions { experimental: true, ..Default::default() }
}

/// Assert that `m` is refused and that some error matches the pattern.
macro_rules! refused {
    ($m:expr, $pattern:pat $(if $guard:expr)?) => {{
        let found = errors(&$m);
        assert!(found.iter().any(|e| matches!(e, $pattern $(if $guard)?)), "got {found:?}");
    }};
}
macro_rules! accepted {
    ($m:expr) => {{
        let found = errors(&$m);
        assert!(found.is_empty(), "got {found:?}");
    }};
}

// ---------------------------------------------------------------------------
// Positive cases
// ---------------------------------------------------------------------------

/// A loop, a call, a diamond, globals, strings, arrays and a registry builtin.
fn rich_module() -> IIRModule {
    let helper = func("helper", &["x"], vec![ins("ret", None, vec![var("x")])]);
    let main = func(
        "main",
        &[],
        vec![
            konst("i", 0),
            konst("n", 3),
            label("loop"),
            typed("cmp_ge", Some("done"), vec![var("i"), var("n")], "bool"),
            jmp_if("done", "exit"),
            ins("add", Some("i"), vec![var("i"), int(1)]),
            jmp("loop"),
            label("exit"),
            ins("call", Some("r"), vec![var("helper"), var("i")]),
            ins("jmp_if_false", None, vec![var("done"), var("else")]),
            konst("y", 1),
            jmp("join"),
            label("else"),
            konst("y", 2),
            label("join"),
            ins("call_builtin", None, vec![var("print_i64"), var("y")]),
            ins("global_store", None, vec![lit("g"), var("y")]),
            ins("global_load", Some("g"), vec![lit("g")]),
            typed("str_const", Some("s"), vec![lit("hi")], "str"),
            typed("str_const", Some("b"), vec![Operand::Bytes(vec![0xff])], "str"),
            typed("alloc_array", Some("a"), vec![int(2)], "array<i64>"),
            ins("array_set", None, vec![var("a"), int(0), var("g")]),
            typed("alloc_closure", Some("c"), vec![lit("helper"), var("g")], "closure"),
            ins("call_closure", None, vec![var("c")]),
            typed("const", Some("sym"), vec![var("name")], "symbol"),
            typed("cast", Some("f"), vec![var("g"), var("f64")], "f64"),
            ins("ret", None, vec![var("r")]),
        ],
    );
    let mut m = module(vec![main, helper]);
    m.exports.push(IIRExport::new("helper").with_alias("h"));
    m.imports.push(IIRImport::new("other", "far", "i64"));
    m
}

#[test]
fn a_well_formed_module_is_accepted_and_wrapped() {
    let m = rich_module();
    accepted!(m);
    let verified = verify_portable(m).expect("verifies");
    assert_eq!(verified.module().functions.len(), 2);
    assert_eq!(verified.clone().into_module().name, "m");
}

#[test]
fn an_imported_callee_is_known_and_its_arity_is_left_to_the_linker() {
    let mut m = then_ret(vec![ins("call", None, vec![var("far"), int(1), int(2)])]);
    m.imports.push(IIRImport::new("other", "far", "i64"));
    accepted!(m);
}

#[test]
fn every_registry_builtin_verifies_in_call_builtin_form() {
    for spec in crate::op_registry::STANDARD_OPS {
        let mut body = vec![konst("v", 1)];
        let mut srcs = vec![var(spec.name)];
        srcs.extend(spec.operand_types.iter().map(|t| match *t {
            "kind" => lit("Trap.User"),
            "literal" => lit("x"),
            _ => var("v"),
        }));
        body.push(ins("call_builtin", None, srcs));
        accepted!(then_ret(body));
    }
}

// ---------------------------------------------------------------------------
// Module rules
// ---------------------------------------------------------------------------

#[test]
fn v01_duplicate_function() {
    let m = module(vec![func("main", &[], vec![ret_void()]), func("main", &[], vec![ret_void()])]);
    refused!(m, E::DuplicateFunction { name } if name.as_str() == "main");
}

#[test]
fn v02_missing_entry_point() {
    let mut m = then_ret(vec![]);
    m.entry_point = Some("nope".into());
    refused!(m, E::MissingEntryPoint { .. });
    m.entry_point = None;
    accepted!(m);
}

#[test]
fn v03_export_not_found_and_v04_duplicate_export() {
    let mut m = then_ret(vec![]);
    m.exports.push(IIRExport::new("gone"));
    refused!(m, E::ExportNotFound { .. });
    m.exports = vec![IIRExport::new("main"), IIRExport::new("main")];
    refused!(m, E::DuplicateExport { .. });
}

#[test]
fn v05_ceiling_and_v06_long_literal() {
    let mut m = then_ret(vec![typed("str_const", Some("s"), vec![lit("12345")], "str")]);
    m.str_max_bytes = Some(STR_MAX_BYTES + 1);
    refused!(m, E::StrCeilingTooLarge { .. });
    m.str_max_bytes = Some(4);
    refused!(m, E::StrLiteralTooLong { len: 5, max: 4, .. });
    // The call_builtin spelling of the same op.
    let mut m = then_ret(vec![ins("call_builtin", Some("s"), vec![var("str_const"), lit("12345")])]);
    m.str_max_bytes = Some(4);
    refused!(m, E::StrLiteralTooLong { .. });
}

#[test]
fn v07_bytes_outside_str_const() {
    let m = then_ret(vec![ins("global_load", Some("g"), vec![Operand::Bytes(vec![1])])]);
    assert_eq!(errors(&m).len(), 1, "V13 must not report it twice");
    refused!(m, E::MisplacedBytesOperand { operand: 0, .. });
}

#[test]
fn v08_ambiguous_import() {
    let mut m = then_ret(vec![]);
    m.imports.push(IIRImport::new("other", "main", "i64"));
    refused!(m, E::BadImport { .. });
    m.imports = vec![IIRImport::new("a", "f", "i64"), IIRImport::new("b", "f", "i64")];
    refused!(m, E::BadImport { .. });
}

// ---------------------------------------------------------------------------
// Which ops exist
// ---------------------------------------------------------------------------

#[test]
fn v10_unknown_op() {
    refused!(then_ret(vec![ins("frobnicate", None, vec![])]), E::UnknownOp { .. });
    // A registry builtin is not a mnemonic.
    refused!(then_ret(vec![ins("print_i64", None, vec![int(1)])]), E::UnknownOp { .. });
    // Unreachable code is still checked (#22829).
    let m = main_with(vec![ret_void(), ins("frobnicate", None, vec![]), ret_void()]);
    refused!(m, E::UnknownOp { .. });
}

#[test]
fn v10_ops_vm_core_runs_are_known() {
    let m = then_ret(vec![
        konst("a", 1),
        ins("mov", Some("b"), vec![var("a")]),
        ins("alloc_bytes", Some("p"), vec![int(8)]),
        ins("store_byte", None, vec![var("p"), int(0), var("b")]),
        ins("load_byte", Some("c"), vec![var("p"), int(0)]),
    ]);
    accepted!(m);
}

#[test]
fn v10_experimental_ops_need_the_opt_in() {
    let m = main_with(vec![konst("x", 1), ins("throw", None, vec![var("x")])]);
    refused!(m, E::ExperimentalOp { .. });
    assert_eq!(errors_with(&m, &experimental()), []);
}

#[test]
fn v10_lowered_only_forms() {
    let gc = then_ret(vec![ins("safepoint", None, vec![])]);
    refused!(gc, E::LoweredOnlyOp { .. });
    assert_eq!(errors_with(&gc, &lowered(ColumnId::Vm)), []);

    let builtin = then_ret(vec![ins("call_builtin", None, vec![var("getchar")])]);
    refused!(builtin, E::LoweredOnlyOp { .. });
    assert_eq!(errors_with(&builtin, &lowered(ColumnId::Vm)), []);
}

#[test]
fn v10_extension_ops() {
    let extension = |name: &str| ExtensionOp { name: name.into(), min_srcs: 1, max_srcs: 1, dest: DestRule::Required };
    let ops = [extension("peek")];
    let options = VerifyOptions { extension_ops: &ops, ..Default::default() };
    assert_eq!(errors_with(&then_ret(vec![ins("peek", Some("v"), vec![int(1)])]), &options), []);
    let found = errors_with(&then_ret(vec![ins("peek", None, vec![])]), &options);
    assert!(matches!(found[..], [E::WrongArity { .. }, E::DestMissing { .. }]), "{found:?}");

    let ops = [extension("add"), extension("jmp")];
    let options = VerifyOptions { extension_ops: &ops, ..Default::default() };
    let found = errors_with(&then_ret(vec![]), &options);
    assert!(matches!(found[..], [E::ExtensionShadowsStandardOp { .. }, E::ExtensionShadowsStandardOp { .. }]));
}

// ---------------------------------------------------------------------------
// Shapes
// ---------------------------------------------------------------------------

#[test]
fn v11_call_builtin_needs_a_name() {
    refused!(then_ret(vec![ins("call_builtin", None, vec![])]), E::MalformedBuiltinCall { .. });
    refused!(then_ret(vec![ins("call_builtin", None, vec![lit("print_i64")])]), E::MalformedBuiltinCall { .. });
}

#[test]
fn v12_arity() {
    refused!(then_ret(vec![ins("add", Some("v"), vec![int(1)])]), E::WrongArity { got: 1, min: 2, max: 2, .. });
    // `ret` takes exactly one operand; `ret_void` is the empty form.
    refused!(main_with(vec![ins("ret", None, vec![])]), E::WrongArity { .. });
    let builtin = then_ret(vec![ins("call_builtin", None, vec![var("putchar"), int(1), int(2)])]);
    refused!(builtin, E::WrongArity { got: 2, max: 1, .. });
}

#[test]
fn v12_str_concat_third_operand_only_for_native() {
    let srcs = vec![var("str_concat"), var("a"), var("a"), int(64)];
    let a = typed("str_const", Some("a"), vec![lit("a")], "str");
    let m = then_ret(vec![a, ins("call_builtin", Some("s"), srcs)]);
    refused!(m, E::WrongArity { .. });
    assert_eq!(errors_with(&m, &lowered(ColumnId::NativeAot)), []);
    assert_ne!(errors_with(&m, &lowered(ColumnId::Jit)), []);
}

#[test]
fn v13_operand_kinds() {
    let cases = [
        ins("add", Some("v"), vec![lit("a"), int(1)]),
        ins("add", Some("v"), vec![Operand::Bool(true), int(1)]),
        ins("cmp_lt", Some("v"), vec![Operand::Bool(true), int(1)]),
        ins("f64_sin", Some("v"), vec![int(1)]),
        ins("str_len", Some("v"), vec![int(1)]),
        ins("i64_div_floor", Some("v"), vec![Operand::Float(1.0), int(1)]),
        ins("call_builtin", Some("v"), vec![var("dyn_tag"), int(1)]),
        ins("str_const", Some("v"), vec![var("x")]),
        ins("trap", None, vec![lit("Ruby.Oops")]),
        ins("global_load", Some("v"), vec![int(1)]),
        ins("cast", Some("v"), vec![int(1), int(2)]),
        ins("call", None, vec![lit("main")]),
        ins("const", Some("v"), vec![var("x")]),
    ];
    for case in cases {
        refused!(then_ret(vec![case.clone()]), E::WrongOperandKind { .. });
    }
    accepted!(then_ret(vec![ins("cmp_eq", Some("v"), vec![Operand::Bool(true), Operand::Bool(false)])]));
}

#[test]
fn v14_dest() {
    refused!(then_ret(vec![ins("add", None, vec![int(1), int(1)])]), E::DestMissing { .. });
    refused!(then_ret(vec![ins("io_out", Some("v"), vec![int(1), int(1)])]), E::DestForbidden { .. });
    let builtin = ins("call_builtin", Some("v"), vec![var("putchar"), int(1)]);
    refused!(then_ret(vec![builtin]), E::DestForbidden { .. });
}

// ---------------------------------------------------------------------------
// Labels, branches, catch
// ---------------------------------------------------------------------------

#[test]
fn v15_labels() {
    refused!(then_ret(vec![ins("label", None, vec![])]), E::MalformedLabel { .. });
    refused!(then_ret(vec![ins("label", None, vec![int(1)])]), E::MalformedLabel { .. });
    // #22833: the validator kept the last, vm-core the first.
    refused!(then_ret(vec![label("L"), label("L")]), E::DuplicateLabel { first: 0, .. });
}

#[test]
fn v16_branch_operands() {
    let m = then_ret(vec![label("L"), ins("jmp_if_true", None, vec![int(1), var("L")])]);
    refused!(m, E::BadBranchOperand { operand: 0, .. });
    let m = then_ret(vec![ins("jmp", None, vec![lit("L")])]);
    refused!(m, E::BadBranchOperand { operand: 0, .. });
}

#[test]
fn v17_the_label_is_the_operand_vm_core_reads() {
    // #22827 case A: srcs[1] is missing, srcs[last] exists.
    let body = vec![konst("c", 1), ins("jmp_if_true", None, vec![var("c"), var("missing"), var("ok")]), label("ok")];
    let m = then_ret(body);
    refused!(m, E::UndefinedLabel { label, .. } if label.as_str() == "missing");
    refused!(m, E::WrongArity { .. });
    // Case B: srcs[1] exists, the extra operand does not matter for V17.
    let body = vec![konst("c", 1), ins("jmp_if_true", None, vec![var("c"), var("ok"), var("missing")]), label("ok")];
    let found = errors(&then_ret(body));
    assert!(matches!(found[..], [E::WrongArity { .. }]), "{found:?}");
    refused!(then_ret(vec![jmp("nowhere")]), E::UndefinedLabel { .. });
}

/// `catch kind try_end handler` around one instruction.
fn guarded(kind: &str, end: &str, handler: &str, pad: bool) -> IIRModule {
    let mut body = vec![
        ins("catch", None, vec![lit(kind), var(end), var(handler)]),
        konst("x", 1),
        label("end"),
        ret_void(),
        label("h"),
    ];
    if pad {
        body.push(ins("landingpad", Some("e"), vec![]));
    }
    body.push(ret_void());
    main_with(body)
}

#[test]
fn v18_catch_and_landingpad() {
    assert_eq!(errors_with(&guarded("Trap", "end", "h", true), &experimental()), []);
    assert_eq!(errors_with(&guarded("*", "end", "h", true), &experimental()), []);
    let check = |m: IIRModule, pick: fn(&VerifyError) -> bool| {
        let found = errors_with(&m, &experimental());
        assert!(found.iter().any(pick), "{found:?}");
    };
    check(guarded("Nope", "end", "h", true), |e| matches!(e, E::MalformedCatch { .. }));
    check(guarded("Trap", "gone", "h", true), |e| matches!(e, E::MalformedCatch { .. }));
    check(guarded("Trap", "end", "gone", true), |e| matches!(e, E::MalformedCatch { .. }));
    check(guarded("Trap", "end", "h", false), |e| matches!(e, E::MissingLandingpad { .. }));
    check(then_ret(vec![ins("landingpad", Some("e"), vec![])]), |e| matches!(e, E::StrayLandingpad { .. }));
    // try_end must come after the catch.
    let body = vec![label("end"), ins("catch", None, vec![lit("Trap"), var("end"), var("end")])];
    check(then_ret(body), |e| matches!(e, E::MalformedCatch { .. }));
}

// ---------------------------------------------------------------------------
// Calls
// ---------------------------------------------------------------------------

#[test]
fn v19_v21_unknown_callee() {
    let call = then_ret(vec![ins("call", None, vec![var("ghost")])]);
    refused!(call, e @ E::UnknownCallee { .. } if e.rule() == RuleId::V19);
    let closure = then_ret(vec![ins("alloc_closure", Some("c"), vec![lit("ghost")])]);
    refused!(closure, e @ E::UnknownCallee { .. } if e.rule() == RuleId::V21);
    let spawn = then_ret(vec![
        konst("g", 1),
        ins("group_spawn", Some("t"), vec![var("g"), var("ghost"), int(0)]),
    ]);
    let found = errors_with(&spawn, &experimental());
    assert!(matches!(found[..], [E::UnknownCallee { .. }]), "{found:?}");
}

#[test]
fn v20_call_arity() {
    let helper = func("helper", &["a"], vec![ret_void()]);
    for args in [vec![], vec![int(1), int(2)]] {
        let mut srcs = vec![var("helper")];
        srcs.extend(args);
        let main = func("main", &[], vec![ins("call", None, srcs), ret_void()]);
        refused!(module(vec![main, helper.clone()]), E::CallArity { want: 1, .. });
    }
}

// ---------------------------------------------------------------------------
// Flow
// ---------------------------------------------------------------------------

fn use_of(name: &str) -> IIRInstr {
    ins("call_builtin", None, vec![var("print_i64"), var(name)])
}
fn undefined(m: &IIRModule) -> Vec<String> {
    errors_with(m, &experimental())
        .into_iter()
        .filter_map(|e| match e {
            E::UseBeforeDef { variable, .. } => Some(variable.as_str().to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn v22_assigned_on_only_one_path() {
    // The engine difference recorded on #22812: compiled code reads 0 here,
    // vm-core reads "no value". Neither can happen if the module is refused.
    let m = main_with(vec![
        konst("c", 0),
        ins("jmp_if_false", None, vec![var("c"), var("skip")]),
        konst("x", 1),
        label("skip"),
        ins("ret", None, vec![var("x")]),
    ]);
    assert_eq!(undefined(&m), ["x"]);
    refused!(m, E::UseBeforeDef { at, .. } if at.index == 4);
}

#[test]
fn v22_assigned_on_both_paths_and_around_loops() {
    let diamond = then_ret(vec![
        konst("c", 0),
        jmp_if("c", "other"),
        konst("x", 1),
        jmp("join"),
        label("other"),
        konst("x", 2),
        label("join"),
        use_of("x"),
    ]);
    accepted!(diamond);
    // A variable made inside a loop body is not certain after the loop.
    let looping = then_ret(vec![
        konst("c", 1),
        label("top"),
        jmp_if("c", "out"),
        konst("x", 1),
        jmp("top"),
        label("out"),
        use_of("x"),
    ]);
    assert_eq!(undefined(&looping), ["x"]);
    // A back edge to the entry block cannot add to its IN set.
    let entry = then_ret(vec![label("top"), use_of("x"), konst("x", 1), jmp_if("x", "top")]);
    assert_eq!(undefined(&entry), ["x"]);
}

#[test]
fn v22_same_instruction_parameters_and_unreachable_code() {
    assert_eq!(undefined(&then_ret(vec![ins("add", Some("x"), vec![var("x"), int(1)])])), ["x"]);
    let m = module(vec![func("main", &["p"], vec![label("l"), use_of("p"), ret_void()])]);
    accepted!(m);
    // Dead code is not checked for V22 or V23.
    accepted!(main_with(vec![ret_void(), use_of("never")]));
}

#[test]
fn v22_many_variables_cross_word_boundaries() {
    let mut body: Vec<IIRInstr> = (0..150).map(|i| konst(&format!("v{i}"), i)).collect();
    body.push(label("next"));
    body.extend((0..150).map(|i| use_of(&format!("v{i}"))));
    accepted!(then_ret(body));
}

#[test]
fn v22_exception_edges_carry_the_weakest_state() {
    // `x` is assigned inside the protected range, after an instruction that
    // may transfer: the handler cannot rely on it. `w` was assigned before
    // the catch, so the handler can.
    let body = vec![
        konst("w", 1),
        ins("catch", None, vec![lit("Trap"), var("end"), var("h")]),
        ins("div", Some("q"), vec![var("w"), var("w")]),
        konst("x", 1),
        label("end"),
        ret_void(),
        label("h"),
        ins("landingpad", Some("e"), vec![]),
        use_of("w"),
        use_of("x"),
        ret_void(),
    ];
    assert_eq!(undefined(&main_with(body)), ["x"]);
    // A jump into the middle of the range must not be believed either.
    let body = vec![
        konst("c", 1),
        jmp_if("c", "mid"),
        konst("y", 1),
        ins("catch", None, vec![lit("Trap"), var("end"), var("h")]),
        label("mid"),
        konst("c", 2),
        label("end"),
        ret_void(),
        label("h"),
        ins("landingpad", Some("e"), vec![]),
        use_of("y"),
        ret_void(),
    ];
    assert_eq!(undefined(&main_with(body)), ["y"]);
}

#[test]
fn v23_falling_off() {
    refused!(main_with(vec![]), E::EmptyBody { .. });
    refused!(main_with(vec![konst("x", 1)]), E::FallsOffEnd { .. });
    refused!(main_with(vec![jmp("end"), label("end")]), E::FallsOffEnd { .. });
    refused!(main_with(vec![konst("c", 1), label("l"), jmp_if("c", "l")]), E::FallsOffEnd { .. });
    for terminator in [ins("trap", None, vec![lit("Trap.User")]), jmp("l")] {
        accepted!(main_with(vec![label("l"), terminator]));
    }
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[test]
fn v24_grammar() {
    let good = [
        "u4", "i64", "str", "dyn", "void", "symbol", "closure", "ref<any>", "ref<exception>", "ref<array<u8>>",
        "array<ref<any>>", "task<void>", "channel<i32>", "option<i32>", "task_group", "deadline",
    ];
    for hint in good {
        assert!(parses(hint, StageId::Portable), "{hint}");
    }
    let lowered = StageId::Lowered(ColumnId::Vm);
    for hint in ["any", "array<any>", "ref<LispyPair>", "ref<array<any>>"] {
        assert!(!parses(hint, StageId::Portable), "{hint}");
        assert!(parses(hint, lowered), "{hint}");
    }
    for hint in ["", "polymorphic", "int", "ref<>", "ref<a b>", "array<Pair>", "ref<u8", "ref <u8>"] {
        assert!(!parses(hint, lowered), "{hint}");
    }
    let nested = |n: usize| format!("{}u8{}", "ref<".repeat(n), ">".repeat(n));
    assert!(parses(&nested(MAX_TYPE_DEPTH - 1), lowered));
    assert!(!parses(&nested(MAX_TYPE_DEPTH), lowered));
}

#[test]
fn v24_bad_hints_are_reported_wherever_they_are() {
    refused!(then_ret(vec![typed("const", Some("x"), vec![int(1)], "any")]), E::BadTypeHint { .. });
    refused!(then_ret(vec![typed("const", Some("x"), vec![int(1)], "void")]), E::BadTypeHint { .. });
    for (param, ret) in [("any", "void"), ("i64", "mystery")] {
        let mut f = func("main", &[], vec![ret_void()]);
        f.params = vec![("p".into(), param.into())];
        f.return_type = ret.into();
        refused!(module(vec![f]), E::BadTypeHint { at: Some(at), .. } if at.op.as_str() == "<signature>");
    }
}

#[test]
fn v24_width_rules() {
    for op in ["add", "cmp_lt", "shl", "i64_add_ovf"] {
        let m = then_ret(vec![typed(op, Some("v"), vec![int(1), int(1)], "u64")]);
        refused!(m, E::BadTypeHint { .. });
    }
    // Not yet registered, but the rule already applies to their names.
    refused!(then_ret(vec![typed("int_add_wrap", Some("v"), vec![], "f64")]), E::BadTypeHint { .. });
    refused!(then_ret(vec![typed("i64_add_overflows", Some("v"), vec![], "i64")]), E::BadTypeHint { .. });
    // u64 stays valid elsewhere.
    accepted!(then_ret(vec![typed("const", Some("x"), vec![int(1)], "u64")]));
}

// ---------------------------------------------------------------------------
// Ceilings
// ---------------------------------------------------------------------------

fn exceeds(m: &IIRModule, which: LimitId) {
    let found = errors_with(m, &lowered(ColumnId::Vm));
    assert!(
        found.iter().any(|e| matches!(e, E::LimitExceeded { limit, .. } if *limit == which)),
        "{which:?}: {found:?}"
    );
}

#[test]
fn v25_register_index() {
    for n in [-1, MAX_FRAME_REGISTERS as i64] {
        exceeds(&then_ret(vec![ins("load_reg", Some("v"), vec![int(n)])]), LimitId::RegisterIndex);
        exceeds(&then_ret(vec![ins("store_reg", None, vec![int(n), int(0)])]), LimitId::RegisterIndex);
    }
    let edge = then_ret(vec![ins("load_reg", Some("v"), vec![int(65_535)])]);
    assert_eq!(errors_with(&edge, &lowered(ColumnId::Vm)), []);
}

#[test]
fn v25_names_and_hints() {
    let long = "x".repeat(MAX_IDENTIFIER_BYTES + 1);
    exceeds(&then_ret(vec![konst(&long, 1)]), LimitId::IdentifierBytes);
    exceeds(&module(vec![func(&long, &[], vec![ret_void()])]), LimitId::IdentifierBytes);
    exceeds(&module(vec![func("main", &[&long], vec![ret_void()])]), LimitId::IdentifierBytes);
    let global = ins("global_load", Some("g"), vec![lit(&long)]);
    exceeds(&then_ret(vec![global]), LimitId::IdentifierBytes);
    let mut m = then_ret(vec![]);
    m.name = long.clone();
    exceeds(&m, LimitId::IdentifierBytes);
    exceeds(&then_ret(vec![typed("const", Some("v"), vec![int(1)], &long)]), LimitId::TypeHintBytes);
}

#[test]
fn v25_counts() {
    let mut f = func("main", &[], vec![ret_void()]);
    f.register_count = MAX_FRAME_REGISTERS + 1;
    exceeds(&module(vec![f]), LimitId::RegisterCount);

    let mut f = func("main", &[], vec![ret_void()]);
    f.params = vec![(String::new(), "i64".into()); MAX_PARAMS + 1];
    exceeds(&module(vec![f]), LimitId::ParamsPerFunction);

    let many = vec![int(0); MAX_OPERANDS + 1];
    exceeds(&then_ret(vec![ins("call_closure", None, many)]), LimitId::OperandsPerInstruction);

    let body: Vec<IIRInstr> = (0..=MAX_FRAME_REGISTERS).map(|i| konst(&i.to_string(), 0)).collect();
    exceeds(&then_ret(body), LimitId::RegistersPerFunction);

    exceeds(&main_with(vec![ret_void(); MAX_INSTRUCTIONS + 1]), LimitId::InstructionsPerFunction);

    let functions = (0..=MAX_FUNCTIONS).map(|i| func(&i.to_string(), &[], vec![])).collect();
    exceeds(&module(functions), LimitId::Functions);
}

#[test]
fn v25_the_flow_analysis_is_bounded() {
    // Many variables carried across many blocks: blocks × words is too big.
    let variables = 3_000;
    let blocks = MAX_FLOW_WORDS as usize / (variables / 64) + 1;
    let mut body: Vec<IIRInstr> = (0..variables).map(|i| konst(&format!("v{i}"), 0)).collect();
    body.push(label("uses"));
    body.extend((0..variables).map(|i| use_of(&format!("v{i}"))));
    body.extend((0..blocks).map(|i| label(&format!("l{i}"))));
    exceeds(&then_ret(body), LimitId::FlowAnalysis);

    // Too many catch-to-handler edges.
    let catches = 600;
    let mut body: Vec<IIRInstr> =
        (0..catches).map(|_| ins("catch", None, vec![lit("Trap"), var("end"), var("end")])).collect();
    body.extend((0..catches).map(|i| label(&format!("l{i}"))));
    body.push(label("end"));
    exceeds(&then_ret(body), LimitId::FlowAnalysis);
}

#[test]
fn v25_the_flow_work_budget() {
    // A chain visited in the worst order: each back jump re-opens it.
    let variables = 640;
    let mut body: Vec<IIRInstr> = (0..variables).map(|i| konst(&format!("v{i}"), 0)).collect();
    body.push(label("uses"));
    body.extend((0..variables).map(|i| use_of(&format!("v{i}"))));
    let blocks = 200_000;
    body.extend((0..blocks).flat_map(|i| [label(&format!("l{i}")), jmp_if("v0", "uses")]));
    let found = errors(&then_ret(body));
    // Either it converges quickly or it is refused; it is never half-checked.
    assert!(found.iter().all(|e| e.rule() == RuleId::V25), "{found:?}");
}

// ---------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------

#[test]
fn errors_are_ordered_capped_and_deterministic() {
    let bad = func("b", &[], vec![use_of("z"), ins("frob", None, vec![])]);
    let mut m = module(vec![bad]);
    m.entry_point = Some("main".into());
    let found = errors(&m);
    // Module rules, then by instruction: V22 at 0 sorts before V10 at 1
    // although the flow pass runs last.
    let rules: Vec<RuleId> = found.iter().map(VerifyError::rule).collect();
    assert_eq!(rules, [RuleId::V02, RuleId::V22, RuleId::V10, RuleId::V23]);

    let many = main_with(vec![ins("frob", None, vec![]); MAX_VERIFY_ERRORS * 2]);
    let report = verify(&many).unwrap_err();
    assert_eq!(report.errors.len(), MAX_VERIFY_ERRORS);
    assert_eq!(report.suppressed, MAX_VERIFY_ERRORS + 1);
    assert_eq!(verify(&many).unwrap_err(), report);
    let text = report.to_string();
    assert!(text.ends_with("and 101 more\n"), "{text}");

    let first = verify_portable(many).unwrap_err();
    assert_eq!(first.rule(), RuleId::V10);
}

#[test]
fn every_variant_has_a_code_and_two_sentences() {
    let name = || Name::new("n");
    let at = || Location { function: name(), index: 0, op: name() };
    let k = OperandKind::Var;
    let all = vec![
        E::DuplicateFunction { name: name() },
        E::MissingEntryPoint { name: name() },
        E::ExportNotFound { name: name() },
        E::DuplicateExport { public_name: name() },
        E::StrCeilingTooLarge { got: 2, max: 1 },
        E::StrLiteralTooLong { at: at(), len: 2, max: 1 },
        E::MisplacedBytesOperand { at: at(), operand: 0 },
        E::BadImport { local_name: name() },
        E::UnknownOp { at: at() },
        E::ExperimentalOp { at: at() },
        E::LoweredOnlyOp { at: at() },
        E::ExtensionShadowsStandardOp { name: name() },
        E::MalformedBuiltinCall { at: at() },
        E::WrongArity { at: at(), got: 0, min: 1, max: 1 },
        E::WrongOperandKind { at: at(), operand: 0, want: k, got: k },
        E::DestMissing { at: at() },
        E::DestForbidden { at: at(), dest: name() },
        E::MalformedLabel { at: at() },
        E::DuplicateLabel { at: at(), label: name(), first: 0 },
        E::BadBranchOperand { at: at(), operand: 0 },
        E::UndefinedLabel { at: at(), label: name() },
        E::MalformedCatch { at: at() },
        E::MissingLandingpad { at: at(), handler: name() },
        E::StrayLandingpad { at: at() },
        E::UnknownCallee { at: at(), callee: name() },
        E::CallArity { at: at(), callee: name(), got: 0, want: 1 },
        E::UseBeforeDef { at: at(), variable: name() },
        E::EmptyBody { function: name() },
        E::FallsOffEnd { at: at() },
        E::BadTypeHint { at: Some(at()), hint: name() },
        E::BadTypeHint { at: None, hint: name() },
        E::LimitExceeded { at: Some(at()), limit: LimitId::Functions, got: 2, max: 1 },
        E::LimitExceeded { at: None, limit: LimitId::Functions, got: 2, max: 1 },
    ];
    let mut codes = BTreeMap::new();
    for error in all {
        let text = error.to_string();
        assert!(text.starts_with(error.code().0), "{text}");
        assert_eq!(text.matches(". ").count(), 1, "{text}");
        assert!(text.ends_with('.'), "{text}");
        assert_eq!(error.trap_kind(), None);
        // One code per rule, never two rules on one code.
        let previous = codes.insert(error.code(), error.rule());
        assert!(previous.is_none_or(|rule| rule == error.rule()));
        assert_eq!(error.code().0, format!("IIR-V0{}", &error.rule().to_string()[1..]));
    }
}

#[test]
fn names_are_bounded_on_character_boundaries() {
    let long = "é".repeat(100);
    let name = Name::new(&long);
    assert!(name.as_str().len() < 90, "{name}");
    assert!(name.as_str().ends_with("(200 bytes)"));
}

// ---------------------------------------------------------------------------
// Never panic
// ---------------------------------------------------------------------------

/// xorshift64*: a seeded generator, so a failure replays exactly.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n.max(1)
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn random_operand(rng: &mut Rng) -> Operand {
    let names = ["a", "b", "loop", "exit", "helper", "main", "print_i64", "str_concat", "Trap", "*", ""];
    match rng.below(6) {
        0 => var(rng.pick(&names)),
        1 => int([i64::MIN, -1, 0, 1, 65_536, i64::MAX][rng.below(6)]),
        2 => Operand::Float(f64::NAN),
        3 => Operand::Bool(true),
        4 => lit(rng.pick(&names)),
        _ => Operand::Bytes(vec![0xff]),
    }
}

/// Damage one thing in the module.
fn mutate(m: &mut IIRModule, rng: &mut Rng) {
    let mut ops: Vec<&str> = crate::op_registry::STRUCTURAL_OPS.iter().map(|o| o.name).collect();
    ops.extend(crate::op_registry::STANDARD_OPS.iter().map(|o| o.name));
    ops.push("nonsense");
    let hints = ["any", "u64", "void", "ref<ref<", "array<>", ">", "é<é>", "symbol"];
    let f = rng.below(m.functions.len());
    let function = &mut m.functions[f];
    let len = function.instructions.len();
    let i = rng.below(len);
    match rng.below(12) {
        0 if len > 0 => drop(function.instructions.remove(i)),
        1 if len > 0 => {
            let copy = function.instructions[i].clone();
            function.instructions.insert(rng.below(len), copy);
        }
        2 if len > 0 => function.instructions.swap(i, rng.below(len)),
        3 if len > 0 => function.instructions[i].op = rng.pick(&ops).to_string(),
        4 if len > 0 => {
            let srcs = &mut function.instructions[i].srcs;
            srcs.truncate(rng.below(srcs.len() + 1));
        }
        5 if len > 0 => function.instructions[i].srcs.push(random_operand(rng)),
        6 if len > 0 => {
            let srcs = &mut function.instructions[i].srcs;
            if !srcs.is_empty() {
                let at = rng.below(srcs.len());
                srcs[at] = random_operand(rng);
            }
        }
        7 if len > 0 => function.instructions[i].dest = (rng.below(2) == 0).then(|| "a".to_string()),
        8 if len > 0 => function.instructions[i].type_hint = rng.pick(&hints).to_string(),
        9 => function.params.push(("a".into(), rng.pick(&hints).to_string())),
        10 => m.entry_point = Some("gone".into()),
        _ => function.instructions.truncate(i),
    }
}

#[test]
fn verify_never_panics_on_mutated_modules() {
    let mut seeds = [rich_module(), guarded("Trap", "end", "h", true)];
    seeds[1].functions.push(func("helper", &[], vec![ret_void()]));
    let extension = [ExtensionOp { name: "nonsense".into(), min_srcs: 1, max_srcs: 0, dest: DestRule::Optional }];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut refused = 0;
    for round in 0..6_000 {
        let mut m = seeds[round % seeds.len()].clone();
        for _ in 0..=rng.below(8) {
            mutate(&mut m, &mut rng);
        }
        let columns = [ColumnId::Vm, ColumnId::NativeAot, ColumnId::Beam];
        let options = VerifyOptions {
            stage: if rng.below(2) == 0 { StageId::Portable } else { StageId::Lowered(*rng.pick(&columns)) },
            extension_ops: if rng.below(2) == 0 { &extension } else { &[] },
            experimental: rng.below(2) == 0,
        };
        let first = verify_with(&m, &options);
        assert_eq!(first, verify_with(&m, &options), "deterministic");
        if let Err(report) = first {
            refused += 1;
            assert!(!report.errors.is_empty());
            let _ = report.to_string();
        }
    }
    assert!(refused > 1_000, "the mutations must reach the rules: {refused}");
}

// ---------------------------------------------------------------------------
// A `Str` is never a value (LANG107 2.4)
// ---------------------------------------------------------------------------
//
// vm-core reads `Str("x")` in a value slot as the string "x"; the lift to CIR
// reads register `x`. Each test below is one way that difference got through.

/// The one `WrongOperandKind` for a `Str` at `operand`, wanted as `want`.
fn refuses_str(m: &IIRModule, operand: usize, want: OperandKind) {
    let found = errors_with(m, &lowered(ColumnId::Vm));
    assert!(
        matches!(
            found.as_slice(),
            [E::WrongOperandKind { operand: at, want: w, got: OperandKind::Str, .. }]
                if *at == operand && *w == want
        ),
        "{found:?}"
    );
}

#[test]
fn v13_ret_takes_no_str() {
    // `x` is never defined anywhere: compiled code would read it.
    refuses_str(&main_with(vec![ins("ret", None, vec![lit("x")])]), 0, OperandKind::Value);
}

#[test]
fn v13_mov_takes_no_str() {
    refuses_str(&then_ret(vec![ins("mov", Some("d"), vec![lit("x")])]), 0, OperandKind::Value);
}

#[test]
fn v13_a_call_argument_takes_no_str() {
    let body = vec![ins("call", None, vec![var("g"), lit("x")]), ret_void()];
    let m = module(vec![func("main", &[], body), func("g", &["p"], vec![ret_void()])]);
    refuses_str(&m, 1, OperandKind::Value);
    // The same holds for the argument of a builtin no table knows.
    let call = ins("call_builtin", None, vec![var("host_thing"), lit("x")]);
    refuses_str(&then_ret(vec![call]), 1, OperandKind::Value);
}

#[test]
fn v13_a_bit_op_takes_no_str() {
    let m = then_ret(vec![ins("and", Some("d"), vec![lit("a"), lit("b")])]);
    let found = errors_with(&m, &lowered(ColumnId::Vm));
    let operands: Vec<_> = found
        .iter()
        .filter_map(|e| match e {
            E::WrongOperandKind { operand, got: OperandKind::Str, .. } => Some(*operand),
            _ => None,
        })
        .collect();
    assert_eq!((operands, found.len()), (vec![0, 1], 2), "{found:?}");
}

#[test]
fn v13_a_registry_str_operand_is_a_register() {
    let m = then_ret(vec![ins("str_len", Some("d"), vec![lit("x")])]);
    refuses_str(&m, 0, OperandKind::StrValue);
}

#[test]
fn v13_const_takes_no_str() {
    let m = then_ret(vec![typed("const", Some("d"), vec![lit("x")], "i64")]);
    refuses_str(&m, 0, OperandKind::Value);
    // Not even with the string hint: `str_const` is the one spelling.
    let m = then_ret(vec![typed("const", Some("d"), vec![lit("x")], "str")]);
    refuses_str(&m, 0, OperandKind::Value);
}

#[test]
fn v13_literals_and_names_keep_str() {
    let helper = func("helper", &["p"], vec![ret_void()]);
    let main = func(
        "main",
        &[],
        vec![
            typed("str_const", Some("s"), vec![lit("x")], "str"),
            ins("str_len", Some("n"), vec![var("s")]),
            ins("call_builtin", Some("y"), vec![var("dyn_symbol"), lit("x")]),
            ins("global_store", None, vec![lit("g"), var("s")]),
            ins("global_load", Some("h"), vec![lit("g")]),
            typed("alloc_closure", Some("c"), vec![lit("helper"), var("n")], "closure"),
            ins("trap", None, vec![lit("Trap.Bounds")]),
        ],
    );
    assert_eq!(errors_with(&module(vec![main, helper]), &lowered(ColumnId::Vm)), []);
}

#[test]
fn v13_names_are_spelled_as_vm_core_reads_them() {
    // `global_name` reads only `Str`; `cast` reads its type only from a `Var`.
    let load = then_ret(vec![konst("g", 0), ins("global_load", Some("v"), vec![var("g")])]);
    let found = errors(&load);
    assert!(
        matches!(found.as_slice(), [E::WrongOperandKind { want: OperandKind::Name, got: OperandKind::Var, .. }]),
        "{found:?}"
    );
    let cast = then_ret(vec![konst("g", 0), ins("cast", Some("v"), vec![var("g"), lit("u8")])]);
    refuses_str(&cast, 1, OperandKind::TypeName);
}

// ---------------------------------------------------------------------------
// The module-wide flow budget, and how big numbers print
// ---------------------------------------------------------------------------

/// A function that is within every per-function ceiling but costly: `n`
/// `catch`es in one block make `n` exception edges, and edge `k` scans `k`
/// instructions, about `n²/2` in all.
fn costly(name: &str, n: usize) -> IIRFunction {
    let mut body: Vec<IIRInstr> =
        (0..n).map(|_| ins("catch", None, vec![lit("Trap"), var("end"), var("handler")])).collect();
    body.push(label("end"));
    body.push(ret_void());
    body.push(label("handler"));
    body.push(ins("landingpad", Some("e"), vec![]));
    body.push(ret_void());
    func(name, &[], body)
}

#[test]
fn v25_the_flow_budget_is_module_wide() {
    let options = VerifyOptions { experimental: true, ..lowered(ColumnId::Vm) };
    let n = 12_000;
    // Alone, the function is well inside its own budget.
    let one = module(vec![costly("main", n)]);
    assert_eq!(errors_with(&one, &options), []);

    // Many of them are not. One more function, with a use-before-def, comes
    // last: once the budget is spent the flow rules no longer run.
    let each = (n * n / 2) as u64;
    let count = (MAX_MODULE_FLOW_WORK / each) as usize * 4;
    let mut functions = vec![costly("main", n)];
    functions.extend((1..count).map(|i| costly(&format!("f{i}"), n)));
    functions.push(func("last", &[], vec![use_of("nothing"), ret_void()]));
    let found = errors_with(&module(functions), &options);
    assert!(
        matches!(
            found.as_slice(),
            [E::LimitExceeded { limit: LimitId::ModuleFlowAnalysis, max: MAX_MODULE_FLOW_WORK, .. }]
        ),
        "{found:?}"
    );
}

#[test]
fn a_large_limit_value_prints_unsigned() {
    let big = E::LimitExceeded { at: None, limit: LimitId::FlowAnalysis, got: u64::MAX, max: 1 };
    assert!(big.to_string().contains("is 18446744073709551615 which"), "{big}");
    let index = E::LimitExceeded { at: None, limit: LimitId::RegisterIndex, got: u64::MAX, max: 65_535 };
    assert!(index.to_string().contains("is -1 which"), "{index}");
}

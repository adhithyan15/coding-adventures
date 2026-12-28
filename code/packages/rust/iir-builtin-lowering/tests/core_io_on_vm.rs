//! The core prelude on the reference engine (LANG83 A3): the lowered module
//! runs on vm-core with fake byte streams. vm-core's own builtins for these
//! names are never reached, because no `call_builtin` is left.

use std::sync::{Arc, Mutex};

use iir_builtin_lowering::{lower_core_io, CoreIoError};
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use vm_core::{ByteInput, ByteOutput, HostError, VMCore, Value};

struct Input(std::vec::IntoIter<u8>);

impl ByteInput for Input {
    fn read_byte(&mut self) -> Result<Option<u8>, HostError> {
        Ok(self.0.next())
    }
}

struct Output(Arc<Mutex<Vec<u8>>>);

impl ByteOutput for Output {
    fn write_byte(&mut self, byte: u8) -> Result<(), HostError> {
        self.0.lock().unwrap().push(byte);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), HostError> {
        Ok(())
    }
}

fn var(n: &str) -> Operand {
    Operand::Var(n.into())
}

fn builtin(name: &str, dest: Option<&str>, args: Vec<Operand>, ty: &str) -> IIRInstr {
    let mut srcs = vec![var(name)];
    srcs.extend(args);
    IIRInstr::new("call_builtin", dest.map(String::from), srcs, ty)
}

fn module(mut body: Vec<IIRInstr>) -> IIRModule {
    body.push(IIRInstr::new("ret_void", None, vec![], "void"));
    let mut m = IIRModule::new("t", "iir");
    m.add_or_replace(IIRFunction::new("main", vec![], "void", body));
    m.entry_point = Some("main".into());
    m
}

/// Lower and run; the output bytes, or the error's debug text.
fn run(body: Vec<IIRInstr>, input: &[u8]) -> (Vec<u8>, Result<(), String>) {
    let mut m = module(body);
    lower_core_io(&mut m).expect("lowering");
    assert!(m.functions.iter().flat_map(|f| &f.instructions).all(|i| i.op != "call_builtin"));
    let out = Arc::new(Mutex::new(Vec::new()));
    let mut vm = VMCore::new();
    vm.max_instructions = Some(2_000_000);
    vm.set_byte_input(Input(Vec::from(input).into_iter()));
    vm.set_byte_output(Output(Arc::clone(&out)));
    let result = vm
        .execute(&mut m, "main", &[])
        .map(|_: Option<Value>| ())
        .map_err(|e| format!("{e:?}"));
    let bytes = out.lock().unwrap().clone();
    (bytes, result)
}

fn text(body: Vec<IIRInstr>, input: &[u8]) -> String {
    let (bytes, result) = run(body, input);
    result.expect("run");
    String::from_utf8(bytes).expect("ascii")
}

fn print_i64(v: i64) -> IIRInstr {
    builtin("print_i64", None, vec![Operand::Int(v)], "void")
}

#[test]
fn integers_print_exactly() {
    for v in [0, 1, -1, 9, 10, -10, 100, -305, i64::MAX, i64::MIN, i64::MIN + 1] {
        assert_eq!(text(vec![print_i64(v)], b""), format!("{v}\n"), "{v}");
    }
    let body = vec![builtin("write_i64", None, vec![Operand::Int(-42)], "void")];
    assert_eq!(text(body, b""), "-42");
}

#[test]
fn putchar_keeps_the_low_eight_bits() {
    let body = [65, 0x141, -1]
        .into_iter()
        .map(|v| builtin("putchar", None, vec![Operand::Int(v)], "void"))
        .collect();
    let (bytes, result) = run(body, b"");
    result.unwrap();
    assert_eq!(bytes, [65, 65, 255]);
}

#[test]
fn print_str_writes_the_bytes_op_or_builtin() {
    let body = vec![
        IIRInstr::new("str_const", Some("s".into()), vec![Operand::Bytes(vec![0, 13, 255])], "str"),
        IIRInstr::new("print_str", None, vec![var("s")], "void"),
        builtin("print_str", None, vec![var("s")], "void"),
    ];
    let (bytes, result) = run(body, b"");
    result.unwrap();
    assert_eq!(bytes, [0, 13, 255, 0, 13, 255]);
}

/// Read one integer and print it.
fn echo_int() -> Vec<IIRInstr> {
    vec![
        builtin("input_i64", Some("n"), vec![], "i64"),
        builtin("print_i64", None, vec![var("n")], "void"),
    ]
}

#[test]
fn input_i64_accepts_the_grammar_and_the_whole_range() {
    for (input, expected) in [
        ("42\n", "42"),
        ("  \t-7 \t\r\n", "-7"),
        ("+9", "9"),
        ("-0\n", "0"),
        ("000000000000000000000000123\n", "123"),
        ("9223372036854775807\n", "9223372036854775807"),
        ("-9223372036854775808\n", "-9223372036854775808"),
    ] {
        assert_eq!(text(echo_int(), input.as_bytes()), format!("{expected}\n"), "{input:?}");
    }
}

#[test]
fn input_i64_traps_on_overflow_before_anything_else() {
    for input in [
        "9223372036854775808\n",
        "-9223372036854775809\n",
        "92233720368547758070\n",
        "99999999999999999999garbage\n",
    ] {
        let (_, result) = run(echo_int(), input.as_bytes());
        let error = result.expect_err(input);
        assert!(error.contains("Trap.Overflow"), "{input:?}: {error}");
    }
}

#[test]
fn input_i64_traps_on_a_bad_line_or_end_of_input() {
    for input in ["", "\n", "  \n", "x\n", "-\n", "+\n", "1x\n", "1 2\n", "1\r\r\n", "\r1\n", "1\0\n"] {
        let (bytes, result) = run(echo_int(), input.as_bytes());
        let error = result.expect_err(input);
        assert!(error.contains("Trap.ConvRange"), "{input:?}: {error}");
        assert!(bytes.is_empty(), "never a silent value: {input:?}");
    }
}

#[test]
fn input_str_keeps_cr_and_nul_and_is_empty_at_the_end() {
    let line = |d: &str| {
        vec![
            builtin("input_str", Some(d), vec![], "str"),
            IIRInstr::new("print_str", None, vec![var(d)], "void"),
            builtin("putchar", None, vec![Operand::Int(124)], "void"),
        ]
    };
    let body = [line("a"), line("b"), line("c")].concat();
    let (bytes, result) = run(body, b"x\0\xff\r\ntail");
    result.unwrap();
    assert_eq!(bytes, b"x\0\xff\r|tail||");
}

#[test]
fn input_more_peeks_without_consuming_and_shares_the_position() {
    let more = |d: &str| builtin("input_more", Some(d), vec![], "i64");
    let show = |d: &str| builtin("print_i64", None, vec![var(d)], "void");
    let host = |d: &str| IIRInstr::new("host_read_byte", Some(d.into()), vec![Operand::Int(0)], "u8");
    let body = vec![
        more("m1"), more("m2"), show("m1"), show("m2"),
        host("h"), show("h"),               // the peeked 'A', not 'B'
        more("m3"), show("m3"),
        builtin("getchar", Some("g"), vec![], "i64"), show("g"),
        more("m4"), show("m4"),
        host("e"), show("e"),               // end of input: the operand
        builtin("getchar", Some("f"), vec![], "i64"), show("f"),
    ];
    assert_eq!(text(body, b"AB"), "1\n1\n65\n1\n66\n0\n0\n-1\n");
}

#[test]
fn only_reached_functions_are_linked_and_lowering_is_deterministic() {
    let mut a = module(echo_int());
    let mut b = module(echo_int());
    lower_core_io(&mut a).unwrap();
    lower_core_io(&mut b).unwrap();
    assert_eq!(a.function_names(), b.function_names());
    assert_eq!(
        a.function_names(),
        ["main", "__prelude_input_i64", "__prelude_next_byte", "__prelude_print_i64", "__prelude_write_i64"]
    );
    let mut quiet = module(vec![]);
    let before = quiet.clone();
    lower_core_io(&mut quiet).unwrap();
    assert_eq!(quiet.function_names(), before.function_names());
}

#[test]
fn reserved_names_and_malformed_forms_are_typed_errors() {
    for instr in [
        IIRInstr::new("global_store", None, vec![Operand::Str("__prelude_peek".into()), var("x")], "void"),
        IIRInstr::new("call", None, vec![var("__prelude_print_i64"), var("x")], "void"),
    ] {
        let mut m = module(vec![instr]);
        assert!(matches!(lower_core_io(&mut m), Err(CoreIoError::ReservedName { .. })));
    }
    let mut m = module(vec![builtin("putchar", None, vec![], "void")]);
    assert!(matches!(lower_core_io(&mut m), Err(CoreIoError::Arity { .. })));
    assert_eq!(m.functions.len(), 1, "a refused module is left alone");
    let mut m = module(vec![builtin("print_i64", Some("d"), vec![var("x")], "any")]);
    assert!(matches!(lower_core_io(&mut m), Err(CoreIoError::UnexpectedDest { .. })));
}

/// Two boundaries may both run the pass: the second run changes nothing. A
/// prelude look-alike is still refused.
#[test]
fn lowering_twice_is_lowering_once() {
    let mut once = module(vec![
        IIRInstr::new("const", Some("x".into()), vec![Operand::Int(1)], "i64"),
        builtin("print_i64", None, vec![var("x")], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    lower_core_io(&mut once).unwrap();
    let mut twice = once.clone();
    lower_core_io(&mut twice).unwrap();
    assert_eq!(once.function_names(), twice.function_names());

    let mut forged = once.clone();
    let fake = forged.functions.iter_mut().find(|f| f.name == "__prelude_write_i64").unwrap();
    fake.instructions.truncate(1);
    assert!(matches!(lower_core_io(&mut forged), Err(CoreIoError::ReservedName { .. })));
}

/// A module that already holds a shipped prelude function takes the "already
/// lowered" path. That path accepts the pass's own calls and nothing else in
/// the reserved namespace.
#[test]
fn a_lowered_looking_module_still_cannot_use_reserved_names() {
    use interpreter_ir::{IIRExport, IIRImport};
    let shipped = interpreter_ir::core_prelude::function("__prelude_next_byte").unwrap();
    let hand_built = |body: Vec<IIRInstr>| {
        let mut m = module(body);
        m.add_or_replace(shipped.clone());
        m
    };
    // The pass's own shape is accepted, and left as it is.
    let mut own = hand_built(vec![IIRInstr::new(
        "call", Some("c".into()), vec![var("__prelude_next_byte")], "i64",
    )]);
    let names: Vec<String> = own.functions.iter().map(|f| f.name.clone()).collect();
    lower_core_io(&mut own).unwrap();
    assert_eq!(own.function_names(), names);

    let store = IIRInstr::new("global_store", None, vec![Operand::Str("__prelude_peek".into()), var("x")], "void");
    let load = IIRInstr::new("global_load", Some("p".into()), vec![Operand::Str("__prelude_peek".into())], "i64");
    let call = IIRInstr::new("call", None, vec![var("__prelude_no_such")], "void");
    let via_builtin = builtin("__prelude_next_byte", Some("c"), vec![], "i64");
    for instr in [store, load, call, via_builtin] {
        let mut m = hand_built(vec![instr.clone()]);
        assert!(
            matches!(lower_core_io(&mut m), Err(CoreIoError::ReservedName { .. })),
            "{instr:?}"
        );
    }
    let mut exported = hand_built(vec![]);
    exported.exports.push(IIRExport::new("__prelude_next_byte"));
    assert!(matches!(lower_core_io(&mut exported), Err(CoreIoError::ReservedName { .. })));
    let mut imported = hand_built(vec![]);
    imported.imports.push(IIRImport::new("other", "__prelude_peek_helper", "i64"));
    assert!(matches!(lower_core_io(&mut imported), Err(CoreIoError::ReservedName { .. })));
}

/// The already-lowered path accepts a `call` of a prelude function only when
/// the function is in the module. Here one shipped function makes the module
/// look lowered, and the call (or a shipped body's own call) has no target.
#[test]
fn a_call_of_an_absent_prelude_function_is_a_typed_error() {
    use interpreter_ir::core_prelude::function;
    // The module's own code calls an absent function.
    let mut own = module(vec![IIRInstr::new(
        "call", None, vec![var("__prelude_write_i64"), var("x")], "void",
    )]);
    own.add_or_replace(function("__prelude_next_byte").unwrap());
    // A shipped body calls one: `print_i64` without `write_i64`.
    let mut shipped = module(vec![]);
    shipped.add_or_replace(function("__prelude_print_i64").unwrap());

    for (mut m, caller) in [(own, "main"), (shipped, "__prelude_print_i64")] {
        let count = m.functions.len();
        assert_eq!(
            lower_core_io(&mut m),
            Err(CoreIoError::MissingPrelude {
                function: caller.into(),
                name: "__prelude_write_i64".into(),
            })
        );
        assert_eq!(m.functions.len(), count, "a refused module is left alone");
    }
}

/// The already-lowered path asks "is this callee in the module?" for every
/// `call`. Both counts are unbounded input, so the answer comes from a set
/// built once (#24003).
///
/// This is a large-module regression check: it shows that such a module is
/// accepted and left alone. It is **not** a proof of linearity. It asserts no
/// time or lookup count, and at this size the old per-call scan passes it too,
/// only slower. To see the difference, run it in release with 200,000
/// functions and calls (build them with `functions.push`): the old scan took
/// minutes where the set takes well under a second.
#[test]
fn a_lowered_module_with_many_functions_and_calls_is_checked() {
    use interpreter_ir::core_prelude::{function, PRINT_I64, WRITE_I64};
    const FUNCTIONS: usize = 4_000;
    let call = || IIRInstr::new("call", None, vec![var(PRINT_I64), var("x")], "void");

    let mut m = module((0..20_000).map(|_| call()).collect());
    for i in 0..FUNCTIONS {
        let body = vec![IIRInstr::new("ret_void", None, vec![], "void")];
        m.add_or_replace(IIRFunction::new(format!("f{i}"), vec![], "void", body));
    }
    m.add_or_replace(function(PRINT_I64).unwrap());
    m.add_or_replace(function(WRITE_I64).unwrap());

    let before = m.functions.len();
    assert_eq!(lower_core_io(&mut m), Ok(()));
    assert_eq!(m.functions.len(), before, "an already-lowered module is left as it was");
}

//! Reference types in the binary format, checked byte for byte against V8.
//!
//! Each case is a whole module written out by hand. `VALID` is what Node
//! 22.24.0's `WebAssembly.validate` answers for exactly those bytes, and this
//! file asserts that `parse` followed by `validate` answers the same. There is
//! one deliberate exception, marked `V8 IS LENIENT` below.
//!
//! ## The lattice these cases walk
//!
//! ```text
//!        any            func          extern        exn
//!         |              |               |            |
//!         eq        concrete func        |            |
//!       / | \            |               |            |
//!   i31 struct array   nofunc        noextern       noexn
//!        |     |
//!   concrete concrete
//!        \    /
//!         none
//! ```
//!
//! A value may go where a type above it is expected, never sideways or down,
//! and a nullable reference never goes where a non-null one is expected.
//!
//! ## Reading the bytes
//!
//! Every module starts `00 61 73 6D 01 00 00 00`. Each section is
//! `id size contents`: 1 types, 3 functions, 4 tables, 6 globals, 10 code.
//! `60 params results` is a function type and `50 00 5F fields` a struct type.

use wasm_runtime::WasmRuntime;

const VALID: bool = true;
const INVALID: bool = false;

fn bytes(hex: &str) -> Vec<u8> {
    let digits: String = hex.split_whitespace().collect();
    assert!(digits.len().is_multiple_of(2), "odd number of hex digits: {hex}");
    (0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).expect("hex digit pair"))
        .collect()
}

/// Assemble a module from `(section id, contents in hex)`. Every section here
/// is shorter than 128 bytes, so its size is one byte.
fn module(sections: &[(u8, &str)]) -> Vec<u8> {
    let mut out = bytes("00 61 73 6D 01 00 00 00");
    for (id, contents) in sections {
        let contents = bytes(contents);
        assert!(contents.len() < 128);
        out.push(*id);
        out.push(contents.len() as u8);
        out.extend(contents);
    }
    out
}

/// One function: `types` is the type section, the function has type 0, and
/// `body` is the local declarations followed by the instructions.
fn function(types: &str, body: &str) -> Vec<u8> {
    let body = bytes(body);
    let code: String = std::iter::once(format!("01 {:02X} ", body.len()))
        .chain(body.iter().map(|b| format!("{b:02X}")))
        .collect();
    module(&[(1, types), (3, "01 00"), (10, &code)])
}

/// `[] -> [result]`, with the body `instructions`.
fn returning(result: &str, instructions: &str) -> Vec<u8> {
    function(&format!("01 60 00 01 {result}"), &format!("00 {instructions} 0B"))
}

/// Like [`returning`], with an empty struct type (type 1) and a `[] -> []`
/// function type (type 2) also declared. Function types come first in this
/// implementation, so the struct is type 2 here.
fn with_concrete(result: &str, instructions: &str) -> Vec<u8> {
    function(&format!("03 60 00 01 {result} 60 00 00 50 00 5F 00"), &format!("00 {instructions} 0B"))
}

fn accepts(wasm: &[u8]) -> bool {
    let runtime = WasmRuntime::new();
    runtime.load(wasm).is_ok_and(|m| runtime.validate(&m).is_ok())
}

#[track_caller]
fn check(cases: Vec<(&str, Vec<u8>, bool)>) {
    let wrong: Vec<String> = cases
        .iter()
        .filter(|(_, wasm, expected)| accepts(wasm) != *expected)
        .map(|(name, _, expected)| format!("{name}: expected valid = {expected}"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// ── Item 1: soundness ────────────────────────────────────────────────────

#[test]
fn a_reference_is_not_a_number() {
    // `i32.const 1; ref.null ht; i32.add`. Before this change every row here
    // except `any` validated.
    let add = |ht: &str| returning("7F", &format!("41 01 D0 {ht} 6A"));
    check(vec![
        ("eq", add("6D"), INVALID),
        ("i31", add("6C"), INVALID),
        ("struct", add("6B"), INVALID),
        ("array", add("6A"), INVALID),
        ("exn", add("69"), INVALID),
        ("any", add("6E"), INVALID),
        ("none", add("71"), INVALID),
        ("func", add("70"), INVALID),
    ]);
}

#[test]
fn abstract_heap_types_follow_the_lattice() {
    let null = |result: &str, ht: &str| returning(result, &format!("D0 {ht}"));
    check(vec![
        ("none <: any", null("6E", "71"), VALID),
        ("none <: eq", null("6D", "71"), VALID),
        ("none <: i31", null("6C", "71"), VALID),
        ("none <: struct", null("6B", "71"), VALID),
        ("none <: array", null("6A", "71"), VALID),
        ("nofunc <: func", null("70", "73"), VALID),
        ("noextern <: extern", null("6F", "72"), VALID),
        ("i31 <: eq", null("6D", "6C"), VALID),
        ("struct <: eq", null("6D", "6B"), VALID),
        ("array <: any", null("6E", "6A"), VALID),
        ("func </: any", null("6E", "70"), INVALID),
        ("extern </: any", null("6E", "6F"), INVALID),
        ("any </: eq", null("6D", "6E"), INVALID),
        ("eq </: i31", null("6C", "6D"), INVALID),
        ("i31 </: struct", null("6B", "6C"), INVALID),
        ("none </: func", null("70", "71"), INVALID),
        ("nofunc </: any", null("6E", "73"), INVALID),
    ]);
}

#[test]
fn nullability_is_part_of_the_type() {
    check(vec![
        // `(result (ref i31))`: `ref.i31` is non-null, `ref.null` is not.
        ("ref.i31 is (ref i31)", returning("64 6C", "41 00 FB 1C"), VALID),
        ("null </: (ref i31)", returning("64 6C", "D0 6C"), INVALID),
        ("(ref i31) <: eqref", returning("6D", "41 00 FB 1C"), VALID),
    ]);
}

#[test]
fn dead_code_still_types_the_values_it_pushes() {
    check(vec![
        // `unreachable; f32.const 0; i32.eqz; drop`
        ("real f32 in dead code", function("01 60 00 00", "00 00 43 00 00 00 00 45 1A 0B"), INVALID),
        ("missing operand in dead code", function("01 60 00 00", "00 00 45 1A 0B"), VALID),
        // `unreachable; i32.const 1`: a value pushed in dead code is still a
        // value, and nothing consumes it.
        ("left over after unreachable", function("01 60 00 00", "00 00 41 01 0B"), INVALID),
        // `block; br 0; i32.const 1; end`
        ("left over after br", function("01 60 00 00", "00 02 40 0C 00 41 01 0B 0B"), INVALID),
    ]);
}

#[test]
fn gc_instructions_have_real_types() {
    check(vec![
        // `struct.new 1; i32.eqz`
        ("a struct is not an i32", with_concrete("7F", "FB 00 02 45"), INVALID),
        ("struct.new is a structref", with_concrete("6B", "FB 00 02"), VALID),
        // `ref.null any; i31.get_s` needs a cast first.
        ("anyref </: i31ref", returning("7F", "D0 6E FB 1D"), INVALID),
        ("cast then unbox", returning("7F", "D0 6E FB 17 6C FB 1D"), VALID),
        ("unknown 0xFB opcode", returning("7F", "41 00 FB 7F"), INVALID),
    ]);
}

// ── Item 2: table element types ──────────────────────────────────────────

#[test]
fn table_element_types_are_read_before_the_limits() {
    // `count reftype flags min`
    let table = |contents: &str| module(&[(4, contents)]);
    check(vec![
        ("(ref null func)", table("01 63 70 00 00"), VALID),
        ("(ref null extern)", table("01 63 6F 00 00"), VALID),
        ("(ref null any)", table("01 63 6E 00 00"), VALID),
        ("anyref shorthand", table("01 6E 00 00"), VALID),
        ("(ref null $0)", module(&[(1, "01 60 00 00"), (4, "01 63 00 00 00")]), VALID),
        ("no such type", table("01 63 05 00 00"), INVALID),
        ("non-null without initializer", table("01 64 70 00 00"), INVALID),
        ("not a heap type", table("01 63 40 00 00"), INVALID),
        ("not a reference type", table("01 7F 00 00"), INVALID),
    ]);
}

// ── Item 3: value types everywhere ───────────────────────────────────────

#[test]
fn every_position_reads_a_whole_value_type() {
    let global = |contents: &str| module(&[(6, contents)]);
    check(vec![
        // param (ref i31), result (ref null eq): `local.get 0`
        ("param and result", function("01 60 01 64 6C 01 63 6D", "00 20 00 0B"), VALID),
        // one local of type (ref null any)
        ("local", function("01 60 00 00", "01 01 63 6E 0B"), VALID),
        ("global", global("01 63 70 00 D0 70 0B"), VALID),
        ("result (ref null $0)", returning("63 00", "D0 00"), VALID),
        ("result type out of range", returning("63 05", "00"), INVALID),
        ("not a value type", returning("40", "00"), INVALID),
        ("truncated", module(&[(6, "01 63")]), INVALID),
        // A non-null local has no default value.
        ("unset non-null local", function("01 60 00 00", "01 01 64 6C 20 00 1A 0B"), INVALID),
    ]);
}

// ── Items 4 and 5: block types ───────────────────────────────────────────

#[test]
fn block_types_are_bounded() {
    let block = |blocktype: &str| function("01 60 00 00", &format!("00 02 {blocktype} 0B 0B"));
    check(vec![
        ("empty", block("40"), VALID),
        ("type index 0", block("00"), VALID),
        ("non-minimal index 0", block("80 00"), VALID),
        // 2^32 - 1: in range for s33, far out of range for this module.
        ("type index u32::MAX", block("FF FF FF FF 0F"), INVALID),
        // 2^32 does not fit in an s33 at all.
        ("type index 2^32", block("80 80 80 80 10"), INVALID),
        ("negative non-value-type", block("68"), INVALID),
        ("two-byte negative", block("FF 7F"), INVALID),
    ]);
}

/// The execution decoder refuses an unreadable block type instead of guessing
/// its arity, so it stays safe for a caller that skipped validation.
#[test]
fn the_execution_decoder_returns_a_typed_error_for_a_bad_block_type() {
    use wasm_execution::{decode_function_body, BlockTypeError};
    let decode = |code: &str| decode_function_body(&wasm_types::FunctionBody { locals: vec![], code: bytes(code) });
    assert!(matches!(decode("02 68 0B 0B"), Err(BlockTypeError::ValueType(_))));
    assert!(matches!(decode("02 FF 7F 0B 0B"), Err(BlockTypeError::Negative { value: -1, .. })));
    assert!(matches!(decode("02 80 80 80 80 10 0B 0B"), Err(BlockTypeError::Index { .. })));
    assert!(matches!(decode("02 63 40 0B 0B"), Err(BlockTypeError::ValueType(_))));
    assert!(decode("02 63 6E 0B 0B").is_ok());
}

// ── Item 6: what a concrete `ref.null` is ────────────────────────────────

#[test]
fn a_concrete_ref_null_takes_the_kind_of_its_type() {
    check(vec![
        // Type 1 is `[] -> []`, type 2 is the struct.
        ("func type <: funcref", with_concrete("70", "D0 01"), VALID),
        ("func type </: structref", with_concrete("6B", "D0 01"), INVALID),
        ("struct type <: structref", with_concrete("6B", "D0 02"), VALID),
        ("struct type <: anyref", with_concrete("6E", "D0 02"), VALID),
        ("struct type </: funcref", with_concrete("70", "D0 02"), INVALID),
        ("struct type </: arrayref", with_concrete("6A", "D0 02"), INVALID),
        ("no such type", with_concrete("70", "D0 05"), INVALID),
    ]);
}

// ── Over-long abstract heap types ────────────────────────────────────────

/// **V8 IS LENIENT** here: it accepts `D0 EE 7F`, reading the two bytes as the
/// signed LEB128 of -18 (`any`). The specification does not. Its grammar gives
/// each abstract heap type as one literal byte (`Babsheaptype ::= 0x6E => ANY`)
/// and the only other alternative is a NON-NEGATIVE `s33` index; the
/// reference interpreter reads the abstract form with `s7`, which cannot span
/// two bytes. A non-minimal type index, by contrast, is ordinary LEB128.
#[test]
fn over_long_abstract_heap_types_are_rejected_as_the_specification_requires() {
    check(vec![
        ("over-long any", returning("6E", "D0 EE 7F"), INVALID), // V8: valid
        ("non-minimal type index", returning("63 00", "D0 80 00"), VALID),
    ]);
}

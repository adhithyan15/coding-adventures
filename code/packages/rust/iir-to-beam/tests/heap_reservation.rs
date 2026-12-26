//! Every list cell is built on heap that `test_heap` reserved.
//!
//! `put_list` writes at the heap top without checking for room. Without a
//! `test_heap` the heap grows into the stack, and real `erl` crashes: a loop
//! consing 300 000 cells ended in SIGSEGV. `beam_validator` rejects such code
//! (`heap_overflow`), but `erl` does not run it when it loads a `.beam`.

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use iir_to_beam::{lower_iir_to_beam, IIRBeamConfig};

const CALL: u8 = 4;
const CALL_EXT: u8 = 7;
const ALLOCATE: u8 = 12;
const TEST_HEAP: u8 = 16;
const LABEL: u8 = 1;
const PUT_LIST: u8 = 69;
const GC_BIF1: u8 = 124;
const GC_BIF2: u8 = 125;

/// Walk the code in order. A label or anything that can collect ends a
/// reservation (what we emit never reserves across either).
fn assert_reserved(name: &str, body: Vec<IIRInstr>, params: Vec<(String, String)>) {
    let module = IIRModule {
        name: "m".into(),
        functions: vec![IIRFunction::new("f", params, "i64", body)],
        entry_point: None,
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let beam = lower_iir_to_beam(&module, &IIRBeamConfig::new("m")).expect(name);
    let (mut words, mut cells) = (0u64, 0);
    for insn in &beam.instructions {
        match insn.opcode {
            TEST_HEAP => words = insn.operands[0].value,
            LABEL | CALL | CALL_EXT | ALLOCATE | GC_BIF1 | GC_BIF2 => words = 0,
            PUT_LIST => {
                words = words.checked_sub(2).unwrap_or_else(|| panic!("{name}: put_list without heap"));
                cells += 1;
            }
            _ => {}
        }
    }
    assert!(cells > 0, "{name}: the case builds no cell");
}

fn instr(op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(Into::into), srcs, ty)
}

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

#[test]
fn a_cons_cell_reserves_its_two_words() {
    let body = vec![
        instr("alloc", Some("cell"), vec![], "ref<LispyPair>"),
        instr("field_store", None, vec![var("cell"), Operand::Int(0), var("a")], "void"),
        instr("field_store", None, vec![var("cell"), Operand::Int(1), var("a")], "void"),
        instr("ret", None, vec![var("cell")], "i64"),
    ];
    assert_reserved("cons", body, vec![("a".into(), "i64".into())]);
}

#[test]
fn closures_reserve_their_captures_and_arguments() {
    let params = vec![("a".to_string(), "i64".to_string())];
    let make = vec![
        instr("alloc_closure", Some("k"), vec![Operand::Str("f".into()), var("a"), var("a")], "any"),
        instr("ret", None, vec![var("k")], "i64"),
    ];
    assert_reserved("alloc_closure", make, params.clone());
    let call = vec![
        instr("call_closure", Some("r"), vec![var("a"), var("a"), var("a")], "i64"),
        instr("ret", None, vec![var("r")], "i64"),
    ];
    assert_reserved("call_closure", call, params);
}

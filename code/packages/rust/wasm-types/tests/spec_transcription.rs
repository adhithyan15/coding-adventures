//! # Shared tables, transcribed from the specification (LANG110 SM20a)
//!
//! `wasm-types` and `wasm-leb128` are linked by both the IIR-to-Wasm back end
//! and the in-repo Wasm machine. If one of their tables is wrong, the writer
//! and the reader agree with each other and every round-trip test stays green.
//! The only check that can catch that is a value copied **by hand from the
//! specification**, which is what this file is. Do not "fix" an expectation
//! here by copying what the code produces.
//!
//! Section numbers are those of the
//! [WebAssembly Core Specification](https://webassembly.github.io/spec/core/):
//! §5.2.2 integers, §5.3 types, §5.4.1 control instructions, §5.5.5 and
//! §5.5.10 import and export descriptions.
//!
//! ## Not covered
//!
//! * The canonical-type functions (`canonicalize_types`,
//!   `nominal_subtype_chain` and friends) have their own unit tests but no
//!   transcription here.
//! * Concrete type indices of 64 and above. See
//!   [`a_concrete_type_index_is_an_s33`].

use wasm_types::{BlockType, ExternalKind, ValueType, BLOCK_TYPE_EMPTY, EXTERNREF, FUNCREF};

/// Every value type that has a single-byte encoding, with that byte.
fn single_byte_types() -> Vec<(ValueType, u8)> {
    use ValueType::*;
    vec![
        (I32, 0x7F),           // §5.3.1 number types: i32
        (I64, 0x7E),           // §5.3.1 i64
        (F32, 0x7D),           // §5.3.1 f32
        (F64, 0x7C),           // §5.3.1 f64
        (V128, 0x7B),          // §5.3 vector types: v128
        (NullExnref, 0x74),    // §5.3 heap types: noexn
        (NullFuncref, 0x73),   // §5.3 heap types: nofunc
        (NullExternref, 0x72), // §5.3 heap types: noextern
        (NullRef, 0x71),       // §5.3 heap types: none
        (Funcref, 0x70),       // §5.3 heap types: func
        (Externref, 0x6F),     // §5.3 heap types: extern
        (Anyref, 0x6E),        // §5.3 heap types: any
        (Eqref, 0x6D),         // §5.3 heap types: eq
        (I31ref, 0x6C),        // §5.3 heap types: i31
        (StructRefAny, 0x6B),  // §5.3 heap types: struct
        (ArrayRefAny, 0x6A),   // §5.3 heap types: array
        (Exnref, 0x69),        // §5.3 heap types: exn
    ]
}

#[test]
fn single_byte_value_types_match_the_specification() {
    for (value_type, byte) in single_byte_types() {
        assert_eq!(value_type.byte_tag(), Some(byte), "{value_type:?} byte_tag");
        assert_eq!(value_type.encode(), vec![byte], "{value_type:?} encode");
    }
}

/// §5.3 reference types: `0x64 ht` is `(ref ht)`, `0x63 ht` is `(ref null ht)`.
#[test]
fn prefixed_reference_types_match_the_specification() {
    use ValueType::*;
    let vectors: [(ValueType, [u8; 2]); 8] = [
        (StructRef(3), [0x63, 0x03]),
        (ConcreteFuncRef(3), [0x63, 0x03]),
        (ArrayRef(3), [0x63, 0x03]),
        (NonNullStructRef(3), [0x64, 0x03]),
        (NonNullConcreteFuncRef(3), [0x64, 0x03]),
        (NonNullArrayRef(3), [0x64, 0x03]),
        (NonNullArrayAny, [0x64, 0x6A]), // (ref array)
        (NonNullAnyref, [0x64, 0x6E]),   // (ref any)
    ];
    for (value_type, bytes) in vectors {
        assert_eq!(value_type.byte_tag(), None, "{value_type:?} byte_tag");
        assert_eq!(value_type.encode(), bytes.to_vec(), "{value_type:?} encode");
    }
}

/// §5.3 heap types: a type index is `x:s33`, a **signed** LEB128. 64 has bit 6
/// set in its only unsigned byte, so as an s33 it needs a second byte.
///
/// Ignored because `ValueType::encode` and the binary readers both use
/// unsigned LEB128, so they agree with each other and not with the
/// specification. Fixing it changes the writer and every reader together.
/// The IIR back end emits no concrete reference types today.
#[test]
#[ignore = "known deviation: concrete type indices are written as u32, not s33"]
fn a_concrete_type_index_is_an_s33() {
    assert_eq!(ValueType::StructRef(64).encode(), vec![0x63, 0xC0, 0x00]);
}

/// §5.4.1 block types: `0x40` is the empty result type; a value type is its
/// own encoding.
#[test]
fn the_empty_block_type_matches_the_specification() {
    assert_eq!(BLOCK_TYPE_EMPTY, 0x40);
    assert_ne!(BlockType::Empty, BlockType::Value(ValueType::I32));
}

/// §5.5.5 import section and §5.5.10 export section: `0x00` func, `0x01`
/// table, `0x02` memory, `0x03` global, `0x04` tag.
#[test]
fn external_kind_bytes_match_the_specification() {
    assert_eq!(ExternalKind::Function as u8, 0x00);
    assert_eq!(ExternalKind::Table as u8, 0x01);
    assert_eq!(ExternalKind::Memory as u8, 0x02);
    assert_eq!(ExternalKind::Global as u8, 0x03);
    assert_eq!(ExternalKind::Tag as u8, 0x04);
}

/// §5.3 heap types, as used by table types: `funcref` and `externref`.
#[test]
fn table_element_type_constants_match_the_specification() {
    assert_eq!(FUNCREF, 0x70);
    assert_eq!(EXTERNREF, 0x6F);
}

// ── Matching (§3.3) ──────────────────────────────────────────────────────────

/// Heap types, abstract and concrete, as §3.3 (type matching) orders them.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Heap {
    None,
    I31,
    Struct,
    Array,
    Eq,
    Any,
    NoFunc,
    Func,
    NoExtern,
    Extern,
    NoExn,
    Exn,
    StructType(u32),
    ArrayType(u32),
    FuncTypeIndex(u32),
}

/// §3.3 heap type matching, transcribed rule by rule.
fn heap_matches(sub: Heap, sup: Heap) -> bool {
    use Heap::*;
    sub == sup
        || match sub {
            None => matches!(sup, I31 | Struct | Array | Eq | Any | StructType(_) | ArrayType(_)),
            I31 | Struct | Array => matches!(sup, Eq | Any),
            Eq => sup == Any,
            StructType(_) => matches!(sup, Struct | Eq | Any),
            ArrayType(_) => matches!(sup, Array | Eq | Any),
            NoFunc => matches!(sup, Func | FuncTypeIndex(_)),
            FuncTypeIndex(_) => sup == Func,
            NoExtern => sup == Extern,
            NoExn => sup == Exn,
            Any | Func | Extern | Exn => false,
        }
}

/// Each reference `ValueType` as `(nullable, heap type)`.
fn reference(value_type: ValueType) -> Option<(bool, Heap)> {
    use ValueType as V;
    Some(match value_type {
        V::NullFuncref => (true, Heap::NoFunc),
        V::NullExternref => (true, Heap::NoExtern),
        V::NullExnref => (true, Heap::NoExn),
        V::NullRef => (true, Heap::None),
        V::Funcref => (true, Heap::Func),
        V::Externref => (true, Heap::Extern),
        V::Anyref => (true, Heap::Any),
        V::Eqref => (true, Heap::Eq),
        V::I31ref => (true, Heap::I31),
        V::StructRefAny => (true, Heap::Struct),
        V::ArrayRefAny => (true, Heap::Array),
        V::Exnref => (true, Heap::Exn),
        V::StructRef(i) => (true, Heap::StructType(i)),
        V::ArrayRef(i) => (true, Heap::ArrayType(i)),
        V::ConcreteFuncRef(i) => (true, Heap::FuncTypeIndex(i)),
        V::NonNullStructRef(i) => (false, Heap::StructType(i)),
        V::NonNullArrayRef(i) => (false, Heap::ArrayType(i)),
        V::NonNullConcreteFuncRef(i) => (false, Heap::FuncTypeIndex(i)),
        V::NonNullArrayAny => (false, Heap::Array),
        V::NonNullAnyref => (false, Heap::Any),
        V::I32 | V::I64 | V::F32 | V::F64 | V::V128 => return Option::None,
    })
}

fn all_types() -> Vec<ValueType> {
    use ValueType::*;
    let mut types: Vec<ValueType> = single_byte_types().into_iter().map(|(t, _)| t).collect();
    for i in [0, 1] {
        types.extend([
            StructRef(i),
            ArrayRef(i),
            ConcreteFuncRef(i),
            NonNullStructRef(i),
            NonNullArrayRef(i),
            NonNullConcreteFuncRef(i),
        ]);
    }
    types.extend([NonNullArrayAny, NonNullAnyref]);
    types
}

/// The two subtype predicates are deliberately partial (the validator adds the
/// rest), so the property checked over every pair is soundness: whatever they
/// accept, §3.3 accepts.
#[test]
fn subtype_predicates_never_accept_what_the_specification_rejects() {
    for sub in all_types() {
        for sup in all_types() {
            if sub.is_bottom_subtype_of(&sup) || sub.is_non_null_subtype_of(&sup) {
                let (sub_null, sub_heap) = reference(sub).expect("a reference type");
                let (sup_null, sup_heap) = reference(sup).expect("a reference type");
                assert!(
                    (!sub_null || sup_null) && heap_matches(sub_heap, sup_heap),
                    "{sub:?} must not be a subtype of {sup:?}"
                );
            }
        }
    }
}

/// The edges a bottom type or a non-null type must have (§3.3).
#[test]
fn subtype_predicates_accept_the_basic_edges() {
    use ValueType::*;
    for (sub, sup) in [
        (NullFuncref, Funcref),
        (NullExternref, Externref),
        (NullExnref, Exnref),
        (NullRef, Anyref),
        (NullRef, Eqref),
        (NullRef, I31ref),
        (NullRef, StructRefAny),
        (NullRef, ArrayRefAny),
    ] {
        assert!(sub.is_bottom_subtype_of(&sup), "{sub:?} <: {sup:?}");
    }
    for (sub, sup) in [
        (NonNullStructRef(1), StructRef(1)),
        (NonNullArrayRef(1), ArrayRef(1)),
        (NonNullStructRef(1), Anyref),
        (NonNullConcreteFuncRef(1), Funcref),
        (NonNullAnyref, Anyref),
    ] {
        assert!(sub.is_non_null_subtype_of(&sup), "{sub:?} <: {sup:?}");
    }
}

// ── LEB128 (§5.2.2) ──────────────────────────────────────────────────────────

/// The examples in the notes of §5.2.2: `0x03` and `0x83 0x00` both encode 3
/// as a u8; `0x7E` and `0xFE 0x7F` both encode -2 as an s16.
#[test]
fn leb128_accepts_the_specifications_well_formed_examples() {
    use wasm_leb128::{decode_signed_bounded, decode_unsigned_bounded};
    assert_eq!(decode_unsigned_bounded(&[0x03], 0, 8).unwrap(), (3, 1));
    assert_eq!(decode_unsigned_bounded(&[0x83, 0x00], 0, 8).unwrap(), (3, 2));
    assert_eq!(decode_signed_bounded(&[0x7E], 0, 16).unwrap(), (-2, 1));
    assert_eq!(decode_signed_bounded(&[0xFE, 0x7F], 0, 16).unwrap(), (-2, 2));
    assert_eq!(decode_signed_bounded(&[0xFE, 0xFF, 0x7F], 0, 16).unwrap(), (-2, 3));
}

/// §5.2.2 also lists these as malformed: unused bits of the last byte must be
/// zero (unsigned) or copies of the sign bit (signed).
#[test]
fn leb128_rejects_the_specifications_malformed_examples() {
    use wasm_leb128::{decode_signed_bounded, decode_unsigned_bounded};
    assert!(decode_unsigned_bounded(&[0x83, 0x10], 0, 8).is_err());
    assert!(decode_signed_bounded(&[0x83, 0x3E], 0, 8).is_err());
    assert!(decode_signed_bounded(&[0xFF, 0x7B], 0, 8).is_err());
}

/// §5.2.2's grammar, at the byte boundaries, in shortest form. The writer half.
#[test]
fn leb128_encoders_follow_the_grammar_at_byte_boundaries() {
    use wasm_leb128::{encode_signed, encode_unsigned};
    assert_eq!(encode_unsigned(0), [0x00]);
    assert_eq!(encode_unsigned(3), [0x03]);
    assert_eq!(encode_unsigned(127), [0x7F]); // n < 2^7: one byte
    assert_eq!(encode_unsigned(128), [0x80, 0x01]);
    assert_eq!(encode_signed(-2), [0x7E]);
    assert_eq!(encode_signed(63), [0x3F]); // n < 2^6: one byte, sign bit clear
    assert_eq!(encode_signed(64), [0xC0, 0x00]);
    assert_eq!(encode_signed(-64), [0x40]);
    assert_eq!(encode_signed(-65), [0xBF, 0x7F]);
}

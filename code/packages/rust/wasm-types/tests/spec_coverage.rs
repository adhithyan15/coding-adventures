//! # Both directions: nothing untranscribed, nothing silently missing
//!
//! `spec_transcription.rs` checks the bytes of the entries it names. That
//! alone lets two things through: a variant added to the crate with no row,
//! and a specification byte the crate quietly has no entry for. This file
//! closes both (LANG110 SM20a):
//!
//! * [`variant_number`] is an exhaustive `match`, so a new `ValueType` variant
//!   stops this file compiling until it gets a number and a sample.
//! * Every one of the 256 bytes is checked against the specification's
//!   value-type grammar, so a byte is claimed by exactly one variant or by
//!   none.
//!
//! The values are typed by hand from the binary format of the WebAssembly Core
//! Specification 3.0 draft, §5.3 types (§5.3 in 2.0 too):
//! <https://webassembly.github.io/spec/core/binary/types.html>
//!
//! ## What the crate lacks
//!
//! `wasm-types` models types, not their encoding, outside `ValueType`,
//! `ExternalKind` and three constants. The specification defines the following
//! and the crate has **no constant** for any of them. Each writer and reader
//! crate spells them out itself, so no transcription here can cover them:
//!
//! | Specification | Values |
//! |---|---|
//! | composite types (§5.3) | array `0x5E`, struct `0x5F`, func `0x60` |
//! | subtypes and recursion groups (§5.3) | `0x4F` sub final, `0x50` sub, `0x4E` rec |
//! | packed storage types (§5.3) | i16 `0x77`, i8 `0x78` |
//! | mutability (§5.3) | const `0x00`, var `0x01` |
//! | limits flags (§5.3) | `0x00`, `0x01` (32-bit); `0x04`, `0x05` (64-bit) |
//! | shared-memory limits (threads proposal) | `0x03` |
//! | tag type attribute (§5.3) | `0x00` |
//! | section ids (§5.5) | 0 custom to 13 tag |
//!
//! `wasm-runtime` reads a hand-assembled module to check the section ids it
//! reads.

use wasm_types::{ExternalKind, StorageType, ValueType};

/// One number per variant. Exhaustive on purpose: see the module docs.
fn variant_number(value_type: ValueType) -> usize {
    use ValueType::*;
    match value_type {
        I32 => 0,
        I64 => 1,
        F32 => 2,
        F64 => 3,
        V128 => 4,
        Funcref => 5,
        Externref => 6,
        Anyref => 7,
        Eqref => 8,
        I31ref => 9,
        StructRefAny => 10,
        ArrayRefAny => 11,
        Exnref => 12,
        NullFuncref => 13,
        NullExternref => 14,
        NullExnref => 15,
        NullRef => 16,
        StructRef(_) => 17,
        ArrayRef(_) => 18,
        ConcreteFuncRef(_) => 19,
        NonNullStructRef(_) => 20,
        NonNullArrayRef(_) => 21,
        NonNullConcreteFuncRef(_) => 22,
        NonNullArrayAny => 23,
        NonNullAnyref => 24,
    }
}

const VARIANTS: usize = 25;

/// One value of every variant, concrete ones at type index `i`.
fn every_variant(i: u32) -> [ValueType; VARIANTS] {
    use ValueType::*;
    [
        I32,
        I64,
        F32,
        F64,
        V128,
        Funcref,
        Externref,
        Anyref,
        Eqref,
        I31ref,
        StructRefAny,
        ArrayRefAny,
        Exnref,
        NullFuncref,
        NullExternref,
        NullExnref,
        NullRef,
        StructRef(i),
        ArrayRef(i),
        ConcreteFuncRef(i),
        NonNullStructRef(i),
        NonNullArrayRef(i),
        NonNullConcreteFuncRef(i),
        NonNullArrayAny,
        NonNullAnyref,
    ]
}

#[test]
fn the_sample_list_holds_every_variant_once() {
    for (number, value_type) in every_variant(0).into_iter().enumerate() {
        assert_eq!(variant_number(value_type), number, "{value_type:?}");
    }
}

/// §5.3 `valtype`, one-byte forms: number types, the vector type, and each
/// abstract heap type, which alone means `(ref null ht)`.
const ONE_BYTE_VALTYPES: &[(u8, &str)] = &[
    (0x7F, "i32"),
    (0x7E, "i64"),
    (0x7D, "f32"),
    (0x7C, "f64"),
    (0x7B, "v128"),
    (0x74, "noexn"),
    (0x73, "nofunc"),
    (0x72, "noextern"),
    (0x71, "none"),
    (0x70, "func"),
    (0x6F, "extern"),
    (0x6E, "any"),
    (0x6D, "eq"),
    (0x6C, "i31"),
    (0x6B, "struct"),
    (0x6A, "array"),
    (0x69, "exn"),
];

#[test]
fn each_specification_byte_is_claimed_by_exactly_one_value_type() {
    for byte in 0..=u8::MAX {
        let claimants = every_variant(0)
            .iter()
            .filter(|t| t.byte_tag() == Some(byte))
            .count();
        let expected = usize::from(ONE_BYTE_VALTYPES.iter().any(|(b, _)| *b == byte));
        assert_eq!(claimants, expected, "byte 0x{byte:02X}");
    }
}

/// §5.3 `reftype`, the `0x64 ht` (non-null) forms of the abstract heap types:
/// the two the crate has, then the ten it lacks.
#[test]
fn non_null_abstract_reference_types_present_and_missing() {
    let present: &[(u8, ValueType)] = &[
        (0x6A, ValueType::NonNullArrayAny),
        (0x6E, ValueType::NonNullAnyref),
    ];
    let missing: &[u8] = &[0x74, 0x73, 0x72, 0x71, 0x70, 0x6F, 0x6D, 0x6C, 0x6B, 0x69];
    for &(heap, value_type) in present {
        assert_eq!(value_type.encode(), [0x64, heap]);
    }
    for &heap in missing {
        for value_type in every_variant(0) {
            assert_ne!(value_type.encode(), [0x64, heap], "{value_type:?} is no longer missing");
        }
    }
    let abstract_heap_types = ONE_BYTE_VALTYPES.iter().filter(|(b, _)| *b <= 0x74).count();
    assert_eq!(present.len() + missing.len(), abstract_heap_types);
}

/// A concrete heap type is an `s33`. Up to index 63 that is the same single
/// byte as a `u32`; index 64 is where the crate deviates, recorded by the
/// ignored test in `spec_transcription.rs` (#23661).
#[test]
fn concrete_type_indices_up_to_63_are_one_byte() {
    for i in [0u8, 1, 63] {
        for value_type in every_variant(u32::from(i)) {
            let expected = match value_type {
                ValueType::StructRef(_)
                | ValueType::ArrayRef(_)
                | ValueType::ConcreteFuncRef(_) => [0x63, i],
                ValueType::NonNullStructRef(_)
                | ValueType::NonNullArrayRef(_)
                | ValueType::NonNullConcreteFuncRef(_) => [0x64, i],
                _ => continue,
            };
            assert_eq!(value_type.encode(), expected, "{value_type:?}");
        }
    }
}

/// §5.3 `externtype`: exactly five kinds. Exhaustive, so a sixth stops this
/// compiling.
#[test]
fn external_kinds_are_exactly_the_specifications() {
    let kinds = [
        ExternalKind::Function,
        ExternalKind::Table,
        ExternalKind::Memory,
        ExternalKind::Global,
        ExternalKind::Tag,
    ];
    for (byte, kind) in kinds.into_iter().enumerate() {
        let expected = match kind {
            ExternalKind::Function => 0x00,
            ExternalKind::Table => 0x01,
            ExternalKind::Memory => 0x02,
            ExternalKind::Global => 0x03,
            ExternalKind::Tag => 0x04,
        };
        assert_eq!((kind as u8, byte as u8), (expected, expected));
    }
}

/// §4.2 packed types: `i8` and `i16` are 8 and 16 bits wide, and are read and
/// written as `i32` on the operand stack (§3.3).
#[test]
fn packed_storage_types_have_the_specified_widths() {
    for (storage, bits) in [(StorageType::I8, 8), (StorageType::I16, 16)] {
        assert_eq!(storage.packed_bits(), Some(bits));
        assert_eq!(storage.widened_type(), ValueType::I32);
    }
    assert_eq!(StorageType::Val(ValueType::I64).packed_bits(), None);
}

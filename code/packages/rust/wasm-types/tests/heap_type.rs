//! Heap types at the `s33` boundaries (#23661).
//!
//! The byte strings here are written out from the specification's grammar
//! (`specification/wasm-3.0/5.2-binary.types.spectec`, `Bheaptype`), not
//! produced by this crate's encoder, so an encoder and decoder that agree on
//! a wrong format still fail.

use wasm_types::{AbstractHeapType, HeapType, HeapTypeError, ValueType};

/// (type index, its `s33` bytes)
const INDEX_VECTORS: [(u32, &[u8]); 8] = [
    (0, &[0x00]),
    (63, &[0x3F]),
    (64, &[0xC0, 0x00]),
    (110, &[0xEE, 0x00]), // 110 == 0x6E, the byte that means `any`
    (127, &[0xFF, 0x00]),
    (128, &[0x80, 0x01]),
    (1 << 31, &[0x80, 0x80, 0x80, 0x80, 0x08]),
    (u32::MAX, &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]), // the largest type index
];

#[test]
fn type_indices_encode_and_decode_as_the_specification_writes_them() {
    for (index, bytes) in INDEX_VECTORS {
        let heap = HeapType::Concrete(index);
        assert_eq!(heap.encode(), bytes, "encode {index}");
        assert_eq!(HeapType::decode(bytes, 0), Ok((heap, bytes.len())), "decode {index}");
    }
}

#[test]
fn abstract_heap_types_are_the_single_bytes_0x69_to_0x74() {
    let bytes: [u8; 12] = [0x6E, 0x6D, 0x6C, 0x6B, 0x6A, 0x70, 0x6F, 0x69, 0x71, 0x73, 0x72, 0x74];
    for (abs, byte) in AbstractHeapType::ALL.into_iter().zip(bytes) {
        assert_eq!(HeapType::Abstract(abs).encode(), vec![byte], "{abs:?}");
        assert_eq!(HeapType::decode(&[byte], 0), Ok((HeapType::Abstract(abs), 1)), "{abs:?}");
    }
}

#[test]
fn decoding_starts_at_the_offset_and_stops_after_the_heap_type() {
    assert_eq!(HeapType::decode(&[0xAA, 0xC0, 0x00, 0x0B], 1), Ok((HeapType::Concrete(64), 2)));
}

#[test]
fn a_padded_index_within_five_bytes_is_still_the_same_index() {
    let padded = [0xC0, 0x80, 0x80, 0x80, 0x00];
    assert_eq!(HeapType::decode(&padded, 0), Ok((HeapType::Concrete(64), 5)));
}

#[test]
fn unknown_single_byte_abstract_types_are_rejected() {
    // Every one-byte negative number that is not in `Babsheaptype`, including
    // 0x40 (-64) and 0x7F (-1, `i32` as a value type, not a heap type).
    for byte in (0x40u8..=0x7F).filter(|b| !(0x69..=0x74).contains(b)) {
        assert_eq!(
            HeapType::decode(&[byte], 0),
            Err(HeapTypeError::UnknownAbstract { offset: 0, byte }),
            "0x{byte:02X}"
        );
    }
}

#[test]
fn a_multi_byte_negative_number_is_not_an_abstract_type() {
    // -18 (`any`) padded to two bytes, and -65, the first value needing two.
    for (bytes, value) in [([0xEE, 0x7F], -18i64), ([0xBF, 0x7F], -65)] {
        assert_eq!(
            HeapType::decode(&bytes, 0),
            Err(HeapTypeError::NegativeIndex { offset: 0, value })
        );
    }
}

#[test]
fn over_long_wrongly_extended_and_truncated_encodings_are_rejected() {
    let cases: [&[u8]; 6] = [
        &[],                                   // nothing
        &[0x80],                               // continuation, then nothing
        &[0x80, 0x80, 0x80, 0x80, 0x80, 0x00], // six bytes
        &[0xFF, 0xFF, 0xFF, 0xFF, 0x1F],       // bit 32 set, bits 33-34 clear: 2^33 - 1
        &[0x80, 0x80, 0x80, 0x80, 0x10],       // 2^32: sign bit 32, not extended
        &[0x80, 0x80, 0x80, 0x80, 0x60],       // extension bits set, sign bit clear
    ];
    for bytes in cases {
        assert!(
            matches!(HeapType::decode(bytes, 0), Err(HeapTypeError::Malformed { offset: 0, .. })),
            "{bytes:02X?} gave {:?}",
            HeapType::decode(bytes, 0)
        );
    }
}

#[test]
fn value_types_carry_their_index_as_an_s33() {
    assert_eq!(ValueType::NonNullArrayRef(64).encode(), vec![0x64, 0xC0, 0x00]);
    assert_eq!(ValueType::ConcreteFuncRef(u32::MAX).encode(), vec![0x63, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
}

#[test]
fn abstract_heap_types_map_to_value_types() {
    let concrete = |index, _| ValueType::StructRef(index);
    for abs in AbstractHeapType::ALL {
        let value_type = HeapType::Abstract(abs).to_value_type(true, concrete);
        assert_eq!(value_type.byte_tag(), Some(abs.byte()), "{abs:?}");
    }
    let any = HeapType::Abstract(AbstractHeapType::Any);
    assert_eq!(any.to_value_type(false, concrete), ValueType::NonNullAnyref);
    let eq = HeapType::Abstract(AbstractHeapType::Eq);
    let non_null_eq = ValueType::NonNullAbstractRef(AbstractHeapType::Eq);
    assert_eq!(eq.to_value_type(false, concrete), non_null_eq);
    assert_eq!(non_null_eq.encode(), vec![0x64, 0x6D]);
    assert_eq!(HeapType::Concrete(3).to_value_type(true, concrete), ValueType::StructRef(3));
}

#[test]
fn errors_say_what_is_wrong() {
    let text = |bytes: &[u8]| HeapType::decode(bytes, 0).unwrap_err().to_string();
    assert!(text(&[0x68]).contains("unknown abstract heap type byte 0x68"));
    assert!(text(&[0xEE, 0x7F]).contains("negative heap type index -18"));
    assert!(text(&[0x80]).contains("malformed heap type"));
}

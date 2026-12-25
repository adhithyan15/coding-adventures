# BVM04c — C and C++ zero-length decoder slice contract

## Scope

This specification defines the host-language contract for zero-length direct decoder slices in the C17 and C++17 Board VM protocol codecs. It does not change BVM01 wire bytes, payload schemas, encoder behavior, or composite decoding. It specifies an API boundary only.

## Decoder input precondition

The decoder object and cursor must be valid and initialized. A null input pointer is permitted only when the declared input size is zero. A nonnull input pointer must designate a valid position in a live byte object or array, with at least the declared number of readable bytes remaining from that position. A zero-sized input may use a valid one-past position. The storage must remain alive while any borrowed view is used. For C, the output pointer passed to read_slice must be valid, writable, and not alias decoder state.

## Direct read_slice behavior

read_slice checks offset-plus-length overflow before checking whether the resulting end cursor is within the declared input. Overflow returns BVM_ERR_PAYLOAD_TOO_LARGE in C or throws ProtocolError whose code() is Error::PayloadTooLarge in C++. An out-of-input range returns BVM_ERR_INPUT_TOO_SHORT in C or throws ProtocolError whose code() is Error::InputTooShort in C++. Either failure leaves the cursor unchanged. C also leaves its output pointer unchanged on failure. Failures are not sticky decoder state.

A zero-length read succeeds at any valid cursor, including the end cursor. It reads or copies no input and does not advance the cursor. Repeating it has the same result. For a null source, C writes NULL through the output pointer and C++ returns a logically empty ByteView without requiring a particular data-pointer representation. For a nonnull source, both APIs preserve the zero-width view at input plus cursor, including the valid one-past view at the end.

A positive-length read requires a nonnull source and a fully in-bounds range. On success it returns a borrowed view and advances the cursor by that positive length.

## Composition and language boundary

read_bytes still consumes its ULEB128 length prefix. A zero-byte value therefore advances over the prefix even though its following zero-length read_slice does not advance. Other composite decoders retain their existing order and error precedence.

C must not form input plus cursor when the source is null. C++17 [expr.add]/7 permits adding zero to a null pointer; no C++ runtime guard is specified. Any implementation change, if needed, is confined to the C null-source path; C++ work is documentation and tests.

Wire decoding of a null, zero-length wire input continues to return InputTooShort before reading input. Encoder behavior and nonempty protocol behavior remain outside this change.

## Finite acceptance plan

Add deterministic C and C++ test targets separate from existing test mains, which also run fuzz loops. Keep those mains and fuzz code unchanged.

- C test c_null_empty_slice_is_repeatable_and_zero_width: construct a null/zero decoder; call read_slice(0) twice; require BVM_OK, NULL output, unchanged offset, zero remaining length, and successful finish.
- C++ test cpp_null_empty_slice_is_repeatable_and_zero_width: construct a decoder from an empty ByteView; call read_slice(0) twice; require an empty view, unchanged offset, zero remaining length, and successful finish. Do not assert a pointer representation.
- C and C++ test nonnull_zero_slice_preserves_cursor: use literal bytes {0x11, 0x22}; verify zero reads at offsets 0, 1, and 2, including the one-past cursor. Require a zero-width view at the same cursor and no cursor advance. A nonnull zero-sized input is valid when its pointer designates a valid position in live storage.
- C and C++ test failed_read_preserves_state: move to the end of a one-byte input, then check a short read and an overflowing read. Require the specified error, unchanged cursor, and unchanged C output sentinel. After each failure, a zero read and finish must succeed.
- Preserve a literal composite case proving that a zero-byte value consumes its ULEB128 zero prefix while the direct zero-length slice itself does not move the cursor.
- Use valid nonnull inputs for compiled controls: a zero-read refusal and a zero-read cursor-advance mutation in each language must fail their named assertions. A crash, sanitizer output, or undefined null operation is not an acceptable negative oracle.

These finite cases do not establish exhaustive parser safety, fuzz qualification, formal proof, hardware behavior, or a package release tier.

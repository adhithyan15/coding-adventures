# BVM04f - C and C++ encoder input extents and empty appends

## Scope

This specification defines valid input extents and empty appends for C17 `bvm_encoder_write_slice` / `bvm_encoder_write_bytes` and C++17 `Encoder::write_slice` / `Encoder::write_bytes`. [BVM01](BVM01-board-vm-protocol.md) wire bytes and existing encoder error/composition order remain unchanged. [BVM04c](BVM04c-c-cpp-zero-length-decoder-slices.md) remains the separate decoder contract.

This is a source-only contract with unexecuted expectations. It establishes no current runtime defect and presumes no implementation patch.

## Caller storage and input extents

Use a valid, initialized encoder. Keep the caller-owned C output buffer and C++ output vector valid for their encoder and calls; the C++ Encoder refers to that vector, rather than owning it.

A null source is admitted only with count zero. A nonnull source must designate a valid position in live byte storage with at least count readable bytes from it. Count zero admits a valid one-past position. Keep input stable and alive through the call/copy; encoder input does not acquire the decoder borrowed-view lifetime.

Existing language/library copy and range preconditions apply. Acceptance uses input storage separate from mutable output storage. Self-referential vector ranges, overlapping copies, invalid extents and null-positive inputs are outside this contract; no aliasing support, fix or new diagnostic is specified.

C output storage/state retain their existing preconditions. The finite cases use nonnull writable storage, including a live one-byte object with declared capacity zero. This does not introduce a null-output-buffer contract.

## Direct write_slice

For admitted count-zero input, C returns `BVM_OK`, preserves logical length and writes no output bytes, including when no output capacity remains. C++ observations on normal successful completion are unchanged logical bytes and length. No input byte is read or copied.

Positive counts retain existing nonempty behavior. The literal positive `write_slice` case appends `11` to prefix `AA`, yielding `AA11` when C has room or C++ completes normally. This positive case does not call `write_bytes`.

No allocation, vector capacity, data-address stability or `noexcept` promise is added. Existing C++ container/allocation exceptions and encoder errors retain their contracts.

## write_bytes composition

`write_bytes` still emits the ULEB128 count before the slice body. An empty byte value emits literal `00`; after prefix `AA`, normal successful completion yields `AA00`. Direct count-zero `write_slice` appends nothing.

Existing length-limit checks, C capacity failures and composition order remain unchanged. Failed composite writes gain no atomicity, rollback or error-precedence guarantee.

## Language boundary

C already skips `memcpy` for count zero. C++17 [expr.add]/7 permits null-plus-zero and null-minus-null. Its empty-range and sequence-insertion requirements apply; input iterators must not refer into the output container. No C++ arithmetic guard or current range-insertion defect is asserted.

Primary C++17 draft references: [N4659 expressions](https://github.com/cplusplus/draft/blob/n4659/source/expressions.tex), [iterator requirements](https://github.com/cplusplus/draft/blob/n4659/source/iterators.tex), and [sequence/container requirements](https://github.com/cplusplus/draft/blob/n4659/source/containers.tex). Reading them is not compiler/library execution evidence.

## Literal casebook and materialization

The [v1 casebook](fixtures/c-cpp-encoder-input-extents-v1/cases.json) has 15 authored rows: eight C and seven C++. `execution_status: UNRUN` classifies an expectation document, not a run receipt. Actual results belong in separately bound manifests; publication executes no cases.

Every expected status, length and hexadecimal string is a literal. A codec under test must not compute, replace or bless expectations. Preserve all row identifiers, fields and values.

Use only the casebook's fixed source-token mapping. Separate live array B contains `{0x11,0x22}` and P contains `{0x11}`. B+0/B+1/B+2 select checked positions; B+2 is used only with count zero. NULL maps to the language's null pointer and requires count zero. Use fixed dispatch, bounds checks and live objects, never string evaluation or integer-to-pointer casts.

Create fresh source/output objects per row. Establish prefix AA through a successful public `write_u8(0xAA)` setup call, not private state assignment. C capacity is a setup premise; compare the whole declared physical storage, including A5 sentinels, to literal fields. C++ compares only normal-completion logical bytes and length.

## Future validation bar

All consumers, compiler runs, controls and coverage measurements are UNRUN in this change and require separate reviewed source/runtime admission.

1. Actual deterministic consumers must exercise all eight C and seven C++ rows. Bind exact casebook bytes, complete IDs/materialization and production source/tool inputs to observed results. Generated compiler tables require an independently checked complete mapping and observed execution of every row; static parsing or mapping alone earns no execution credit.
2. Require clean positive baselines before controls. Setup failures, unexpected exceptions, crashes, partial captures and resource/containment failures invalidate affected evidence. Existing fuzz-bearing test mains and code stay unchanged; fuzzing is deferred.
3. Compile separate source-sensitive zero-refusal and zero-growth controls in each language. Use valid nonnull count-zero inputs and C storage with spare capacity, allowing one extra literal byte without invalid access. An outside judge must discriminate the predeclared intended status/normal-completion or logical size/byte mismatch after the clean positive premise.
4. Compile separate empty-prefix sabotage controls in each language. Require the intended failure at the `AA00` empty-`write_bytes` length or byte assertion. Freeze each delta, selected cases and exact expected failures before compilation. An unrelated nonzero result, crash or timeout is insufficient.
5. Preserve actual compiler/subject statuses, raw results, source/tool/casebook identities, ownership/cleanup evidence and failed attempts. Report per-language line and branch coverage for the same source bytes; show whole implementation/header profiles and unmeasured inline bodies separately. Keep governing VER/BVM10 thresholds, every gap and denominator. Do not pool languages, compiler lanes or incompatible profiles, or exclude code to raise percentages.

These finite cases do not qualify full adapters, other compilers/operating systems, provider containment, hardware, formal proof or an SDK release tier.

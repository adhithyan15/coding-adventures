# BVMS-49 — Bound `RUN_REPORT` return-count allocation

**Status:** Implemented bounded candidate; local qualification passed, awaiting independent review.
**Priority:** P0, malformed-input allocation denial of service.
**Audit base:** `origin/main` at `fadfc8af314c619f4ad6d69bb70b8b4ad199ce18`.
**Protocol contract:** [BVM01](BVM01-board-vm-protocol.md), `RunReport`.
**SDK contract:** [BVM04](BVM04-board-vm-host-sdks.md), Error Handling.

## Problem

`RUN_REPORT` encodes `return_count` as an untrusted ULEB128 followed by that
many `Value` encodings. In `board-vm-language-core/src/lib.rs`,
`decode_response_body` currently calls
`Vec::with_capacity(report.return_count as usize)` before attempting to read
any values. A tiny validly-framed response can therefore request a very large
reservation and panic, abort, or exhaust memory before ordinary truncation
validation runs.

The public Rust `decode_raw_response` and `decode_wire_response` paths reach
this code. The Python native extension's `py_decode_response` calls
`decode_wire_response`, exposed as `board_vm_native.decode_response` and used
by `Session.decode_response` / `Session._dispatch`. Other wrappers that invoke
these semantic Rust decoders inherit the same issue. A source audit also
confirmed the Ruby native extension's `session_decode_response` calls
`decode_wire_response` and maps failures through its existing Ruby error
surface. This candidate does not claim that every SDK lane has been inventoried;
bounded qualification includes a direct Python public-path regression, while a
Ruby public-path regression remains out of scope unless separately approved.
The C ABI `board_vm_language_decode_wire_frame` currently decodes only the frame
envelope and returns a view into the raw payload; it does not decode
`RUN_REPORT` values. Preserve that structural API's behavior and ABI.

The reviewed Rust client fix at
`codex/board-vm-client-hardening` (`4f2cd910cb345903d0c76a20503f6c1582a124db`)
uses checked count conversion, a remaining-byte guard, and `try_reserve_exact`
with typed errors. It is a useful local pattern, not a fix for this distinct
language-core decoder or its Python binding.

## Implemented behavior

For the `RUN_REPORT` arm of `decode_response_body`, after decoding the header
and before allocating the return vector, the implementation must:

1. Convert the protocol `u32` count to `usize` with `usize::try_from` and
   return a typed language-core error if it is not representable.
2. Compare the converted count with `Decoder::remaining_len()`. Every protocol
   `Value` starts with a one-byte tag, so `count > remaining_len()` is
   impossible and must return a typed malformed-report error before any
   count-derived reservation. Do not use saturating arithmetic or a
   count-derived temporary buffer.
3. Create an empty vector and call `try_reserve_exact(count)`. Map reservation
   failure to a typed language-core error; do not use infallible
   `with_capacity` / `reserve` for this untrusted count.
4. Decode exactly `count` values using the existing protocol decoder, retain
   complete per-value validation, and require `decoder.finish()` to reject
   trailing bytes.

The check proves only that the payload has at least the minimum one-byte tag
for every declared value. It does not replace validation of value bodies,
ULEB lengths, UTF-8, or trailing data. It also does not impose a new maximum on
valid reports. A frame-size cap is useful defense in depth but does not replace
this semantic count check: it neither validates count-to-payload consistency
nor makes an infallible count-derived allocation safe.

## Error and compatibility contract

Use typed `LanguageCoreError` variants for (a) a count that cannot be
represented, (b) a count larger than the remaining minimum tag bytes, and (c)
reservation failure. The malformed-count variant must remain distinguishable
from later `ProtocolError::InputTooShort`, so callers and tests can verify that
the pre-allocation check ran.

Do not change the layout or numeric values of `BoardVmLanguageStatusCode`,
`BoardVmLanguageStatus`, exported C symbols, Python function signatures, or
existing SDK exception/result categories. Map the internal variants through
the existing error surfaces: malformed payload to the existing protocol-error
status, and representability/reservation failure to an existing bounded-size
error status. Python's current `decode_response` continues to raise its
existing `RuntimeError` category with a useful typed Rust diagnostic. Do not
add a new C status number merely for this decoder guard. Since the current C
wire-frame export does not perform semantic decoding, do not change it to do
so in this work.

## Bounded qualification

Build independent malformed-response fixtures at the public Rust semantic
decoder boundary. Encode the header and frame independently of the guard
helper, with a valid frame CRC, and assert exact typed dispositions:

| `return_count` | Minimum value-tag bytes remaining | Expected result |
|---:|---:|---|
| 0 | 0 | Accept empty return list |
| 1 | 0 | Reject with typed count-exceeds-payload error |
| 1 | 1 (`Unit`) | Accept one return |
| 8 | 7 (`Unit` tags) | Reject with typed count-exceeds-payload error |
| 8 | 8 (`Unit` tags) | Accept eight returns |
| 8 | 9 bytes | Reject trailing bytes after decoding eight values |

Add cases that isolate malformed variable-length/value encodings after the
minimum-tag check, and exact-size payload consumption. Keep the forged count
small (for example, 8) whenever the test includes a payload mismatch; never
send a maximum count through an allocating public decoder, including in
negative-control builds. Exercise both
`decode_raw_response` and `decode_wire_response`; the latter must use a valid
COBS wire encoding. Add a Python native-extension public-path control for a
malformed `decode_response` input when the extension can be built in the
normal package workflow. Preserve existing Python exception type. A raw C ABI
control should affirm only its documented structural-decoding behavior, not
claim it performs semantic report validation.

Exercise the maximum wire count only through a private, pure, nonallocating
admission helper that performs checked count conversion and the minimum-tag
comparison. With zero remaining tag bytes, `u32::MAX` must yield the count
exceeds-payload error on targets where it is representable as `usize`, or the
not-representable error otherwise. Derive the expected branch from
`usize::try_from(u32::MAX)` on the target; do not assume pointer width.

Test the reservation-error mapping without memory pressure through a private
reservation helper whose vector element is the non-zero-sized
`LanguageValue`: requesting `usize::MAX` capacity must return the typed
reservation failure via `try_reserve_exact` capacity overflow, without
attempting a large allocation. This helper is not a public fault-injection
API. Wrap its invocation in a test-only `catch_unwind`, first assert that it
returned normally, then assert the exact typed error. This makes a mutant that
uses infallible reservation fail a named assertion while containing the
capacity-overflow panic before any allocator request. Separately test the
private count-admission helper with the maximum `u32` and derive conversion
expectations from the target. Map malformed count to the existing
`BoardVmLanguageStatusCode::ProtocolError` and representability/reservation
failure to the existing `BoardVmLanguageStatusCode::ValueTooLarge`; do not
renumber the C status enum.

Run source-mutation controls only in exclusively owned isolated source/build
copies. One mutation removes the early remaining-byte guard; the bounded
8-count/7-tag public test must fail on its named typed-error assertion (not
merely fail to compile or exit nonzero). A second mutation replaces the
fallible reservation path with an infallible one; the private `usize::MAX`
reservation test must fail its named `catch_unwind` success assertion without
large allocations. Capture complete output and source/build-copy hashes, and
verify the working checkout remains unchanged. Never patch and restore the
active source tree for mutation evidence.

## Limits and follow-up

This closes only the untrusted `RUN_REPORT.return_count` vector-capacity path
in the Rust language-core decoder and its demonstrated Python consumer path.
It does not prove every SDK's decoding behavior, all allocation behavior in
the package, or universal resistance to memory exhaustion. In particular,
`Bytes` and `String` values are cloned into owned `LanguageValue`s and can
allocate separately; clone-allocation behavior is outside this bounded fix.
The language-core API also does not establish correlated-session ownership
for decoded responses; response/session correlation remains a separate gap.
The host frame-size limit and VM semantic limits remain separately specified
and do not discharge this count-validation requirement.

No fuzzing, package-wide security proof, or release-ready claim follows from
these finite tests. Any later claim must name the exact tested public surfaces,
source revision, commands, coverage denominator, and remaining unchecked
wrappers.

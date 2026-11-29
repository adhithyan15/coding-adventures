# TLS `HkdfLabel` Python package contract

This specification defines the second-language implementation slice F02 for
`tls13-hkdf-label` in Python. It depends on the F01a framing contract and the
F01b canonical corpus. Normative framing is RFC 9846 §7.1; the package does
not implement HKDF or TLS protocol behavior.

## Public API

The package exports immutable `HkdfLabel`, `HkdfLabelError`, and
`HkdfLabelErrorCode` types. `HkdfLabel.create(output_length, label, context)`
and direct `HkdfLabel(output_length, label, context)` construction perform
identical validation; no unchecked construction path is public. `output_length`
must have exact type `int` (so `bool` and integer subclasses are rejected) and
be in `0..65535`. `label` and `context` must have exact type `bytes` (subclasses
and bytes-like alternatives are rejected). Label must contain 1 through 249
bytes; context must contain 0 through 255 bytes. Validation order is output
length type/range, label type, empty label, oversized label, context type,
then oversized context. Errors are typed and carry stable codes:
`INVALID_OUTPUT_LENGTH`, `INVALID_LABEL`, `EMPTY_LABEL`, `LABEL_TOO_LONG`,
`INVALID_CONTEXT`, `CONTEXT_TOO_LONG`, `OUTPUT_TOO_SMALL`, and
`INVALID_OUTPUT_BUFFER`.

The public read-only properties are `output_length`, `label`, and `context`.
`encoded_len` is a property reporting `10 + len(label) + len(context)`.
`encode_into(output)` requires an actual, live `memoryview` with `ndim == 1`,
`format == "B"`, C-contiguous storage, and writable access. Only unsigned-byte
views are accepted; signed-char (`"b"`), char (`"c"`), and other formats are
rejected without casting. A released view is invalid. Buffer validation
precedes capacity validation. If the accepted view is shorter than
`encoded_len`, it raises `HkdfLabelError(OUTPUT_TOO_SMALL)` without modifying
any byte. Otherwise it writes and returns the encoded prefix length, leaving
the remaining buffer unchanged. Read-only, non-contiguous, non-byte, non-view,
or released buffers raise `HkdfLabelError(INVALID_OUTPUT_BUFFER)` without
mutation.

The wire output is `BE16(output_length) || U8(6 + len(label)) || b"tls13 " ||
label || U8(len(context)) || context`. The full encoding is 11 through 514
bytes. Labels are opaque bytes, including non-ASCII values. Output length is
the full u16 framing domain; no HKDF-Expand bound applies here.

## Evidence and boundaries

Tests consume the single canonical source
`code/packages/rust/tls13-hkdf-label/tests/fixtures/cases.json`; no copied or
Python-specific corpus is permitted. The Python standard-library candidate
oracle replay must remain separate from tests invoking the actual public
`HkdfLabel` API. Both consumers compare exact bytes and errors. Preserve all
canonical valid/invalid boundaries, failure sentinels, success tail sentinels,
and fixture mutation controls. Fixture-only edits must select both the Rust
and Python consumers through narrow external-input registrations. If the
repository cannot express this without broad build infrastructure changes,
split selection wiring into a dependent child rather than widening this
package PR.

The package contains no decoder, HKDF, hash, network, transcript, or secret
handling API. Results establish only the listed framing cases, not TLS
conformance, timing properties, or exhaustive correctness.

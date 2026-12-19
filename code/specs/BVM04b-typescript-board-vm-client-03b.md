# BVM04b — TypeScript Board VM Client, Slice 03b

## Status

The bounded CAPS_QUERY prerequisite described below is implemented in the
private TypeScript candidate for review. This status does not claim completion
of the broader 03b upload, module, run, stop, reset, or facade work.

## Intended boundary

The next review may add BVM02 module validation and construction, bounded
program upload, RUN/STOP/RESET requests, and a small TypeScript facade. The
CAPS_QUERY snapshot prerequisite is already defined and implemented above. All new payloads must consume the shared BVM09
corpus. The client must reject modules or operations the board descriptor does
not support before transmitting them.

The follow-up design must specify upload chunk limits, retries and idempotency,
program-ID lifetime, run deadlines, response/status handling, cancellation,
and close cleanup. It must not introduce Rust subprocesses, shell execution,
implicit board discovery, unbounded buffers, or hidden retries. Any retry must
be safe for the named request and constrained by a caller-visible limit.

## Bounded prerequisite: CAPS_QUERY snapshot

The first implementation slice adds only one empty CAPS_QUERY request and its correlated CAPS_REPORT response. It does not implement upload, module validation, RUN, STOP, RESET, or a facade. Begin this slice only on the integrated and independently reviewed BVM04a client and Board VM server.

The public operation is queryCapabilities(). Each call sends one empty CAPS_QUERY with the existing finite request timeout and no retry. A second request during an active operation fails immediately with RequestInFlight; the rejected overlap must not clear or alter the active operation or its current snapshot. Once the query acquires the request slot, clear the previous snapshot before dispatch. Publish a replacement only after a fully correlated response while the session remains open and the same query is still current. A failed refresh leaves no published snapshot, and a timeout or close must not publish a late response.

The client validates the successful response envelope before decoding the complete report. CAPS_REPORT decoding validates the header, exact boolean, bounded ULEB descriptor count, every descriptor and its UTF-8 name, and rejects trailing bytes. Before allocating descriptor storage, the count must be no greater than floor(remaining_payload_bytes / 6), the minimum encoded size of one descriptor. Preserve descriptor order, duplicates, and the complete flags field. Expose an owned immutable snapshot.

The public `encodeCapsReport()` applies the same payload bound before it reads or encodes descriptor elements. `supportsStoreProgram` must be a primitive boolean; values such as `0`, `1`, strings, `null`, and objects fail with `BoardVmError("InvalidField", "supportsStoreProgram must be a boolean")`. Before inspecting any descriptor, the encoder rejects a declared count greater than `floor(maxFramePayload / 6)` with `BoardVmError("PayloadTooLarge", "capability count exceeds maxFramePayload")`. At the default maximum of 4096 bytes, 683 sparse entries fail this count guard, while a sparse array of exactly 682 entries passes the count guard and then fails with `BoardVmError("InvalidField", "capabilities must be dense own data elements")`. This ordering keeps descriptor access and allocation bounded.

A valid CAPS ERROR is recoverable only when flags are exactly 0x06, type is ERROR, the outer request ID matches, and the decoded inner request ID matches. Return a typed remote error and leave the session open, with no snapshot. Malformed or mismatched envelopes/payloads, timeout, EOF, and transport failure remain fatal and close the session. Preserve existing HELLO/PING ERROR behavior unchanged. Upload ERROR policy is outside this prerequisite slice.

Validation consumes the existing BVM09 capability, CAPS_REPORT header, and ERROR vectors through production decode and encode APIs. The non-empty report cases are composed test-side from those vectors plus independent literal descriptors, including unsorted duplicate IDs; do not change the shared BVM09 schema or existing fixture rows in this slice. Keep fixture reads in dedicated corpus tests because source-mutant copies contain package files but not external fixtures. Include count-before-allocation, exact round-trip, malformed boolean/UTF-8/trailing bytes, correlated recoverable ERROR, malformed error-correlation, snapshot refresh, close/late-response, and unchanged PING control cases.

## CAPS_REPORT fixed header bytes

The CAPS_REPORT fixed header contains the four-byte little-endian
`maxProgramBytes`, followed by three contiguous one-byte fields in this order:
`maxStackValues`, `maxHandles`, and `supportsStoreProgram` (0 for false, 1
for true). The encoder validates the boolean before encoding. These three bytes
begin four bytes after the start of `maxProgramBytes`; the ULEB128 capability
count follows at the next byte. This contract preserves existing validation,
bounds, field order, and wire bytes, and does not extend the bounded
CAPS_QUERY prerequisite to upload or other 03b work.

## Verification gate

03b requires its own specs-first review, deterministic vectors and malformed
payload matrices, localhost or in-memory server integration, source mutation
controls, source-scoped coverage above 80% with a 95% target, capability audit,
security review, and package build/test metadata. It is not part of BVM04a's
completion or evidence claims.

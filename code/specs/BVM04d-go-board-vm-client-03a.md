# BVM04d — Go Board VM Protocol and Session, Slice 03a

**Status:** proposed normative specification draft for review. No Go implementation, adapter, generated evidence, test run, or lane adoption is included.

## 1. Purpose and scope

Define a bounded Go implementation of the existing BVM01 v1 codec and a host session that performs HELLO/HELLO_ACK version and payload-limit negotiation, then PING/PONG. This is hardware-free protocol software. The only transport is an injected bounded raw-frame exchange seam. This slice does not ship TCP, serial, USB, BLE, discovery, board capability queries, a complete board descriptor, or a physical-board adapter.

The codec covers raw BVM frames, COBS wire frames, CRC-16/CCITT-FALSE, ULEB128 and payload types represented in BVM09. The session uses HELLO/HELLO_ACK and PING/PONG only. BVM09's CAPS_REPORT / capability-header vectors remain structural codec tests, not session-level descriptor discovery. No bytecode upload or execution, GPIO/peripheral facade, storage, firmware build/flash, or board HAL implementation is included.

This is not an interpreter for Go programs on the board. It is not MCU instruction emulation, electrical behavior, analog/peripheral timing, or hardware-in-loop evidence. `sim://` is a real protocol/runtime with recording FakeHal; `hardware-vm` is a separate HDL event-driven simulator.

## 2. Normative source precedence

Use BVM01 from main `0ad59a068697277442b40d08b1513e1fc6617424`, remote blob `248bd24e80777471a68803f8c560cc4ad58181fc`. Its repository locator is `code/specs/BVM01-board-vm-protocol.md`; this exact main object defines the rules below.

BVM09 and its fixture define byte-level vectors. BVM04 defines host-client layering; BVM04a is a TypeScript protocol/session reference, not inherited Go implementation. BVM10 is a review aid only; it grants no pass, assurance tier, certification, or security result.

Current main BVM01 semantics are normative: the generic codec structurally accepts flag values `0x00..=0x07` (and rejects reserved/compressed bits), while session success flags are exactly `0x02` and session error flags exactly `0x06`. `0x03`/`0x07` yield session `flags-mismatch`, not codec `reserved_flags`. BVM01's historical sentence that “TypeScript and Go session clients already rejected” older combinations is not evidence of a shipped Go SDK; the pinned main Go tree has no Board VM package.

## 3. Codec and bounds

Fixed-width multi-byte values are little-endian. Strings are UTF-8 bytes with ULEB128 byte lengths and no NUL terminator. Boolean is exactly `00` or `01`; closed enums reject unknown values. Byte-stream wire form is `COBS(raw_frame || crc16_le) || 00`; CRC-16/CCITT-FALSE covers the raw frame, not the delimiter. Packet adapters may exchange raw frames where packet boundaries are preserved, as BVM01 allows.

The codec is structural: validate bounds, lengths, COBS, CRC, UTF-8, version, and reserved/compressed bits. Do not infer direction, response identity, or session state from flags at codec level. Preserve opaque message tags at the frame boundary. Session admission is separate (section 5).

A local frame payload cap `P` is at most 65,535 bytes, matching the maximum value representable in BVM01 `HELLO_ACK.max_frame_payload`; this is the Go SDK's local maximum, not a universal limit for ULEB128. The frame's length field is ULEB128/u32 and BVM09 permits bounded nonminimal spellings. Decoder input may therefore use up to five ULEB bytes even when the value fits within `P`; byte five may contain only payload bits 0..3 and no continuation bit. Accept valid nonminimal spellings, including the exact `ULEB_NONMINIMAL_ZERO_COMPAT` (`80 00` decodes zero); encoders emit shortest canonical ULEB. Reject decoded lengths above `P`, overflow, and truncation before slicing, copying, or converting to `int`.

For bound `P`, a canonical raw frame including CRC needs at most `P + 10` bytes: five fixed header bytes, at most three canonical ULEB bytes for payloads <=65,535, payload, and two CRC bytes. Decoder input including CRC may need `P + 12` bytes because it accepts five-byte nonminimal u32 ULEB lengths. The safe COBS wire capacity for `N = P + 12` raw bytes is `N + floor(N/254) + 2`, including the delimiter; this conservative bound covers the exact 254-byte edge even when the canonical encoder elides an empty terminal block. Check all arithmetic before allocation. Reject input beyond the configured wire/raw bound before copying or parsing.

Standalone codec calls accept a caller-selected payload bound up to 65,535. The session has separate outbound and inbound limits: local TX cap defaults to 4,096 and may be configured to 65,535; after HELLO, outbound payloads are bounded by `min(local_tx_cap, peer HELLO_ACK.max_frame_payload)`. Local RX cap defaults to 4,096 and is enforced independently on every inbound frame before payload copying/decoding; peer TX capability does not enlarge local RX. HELLO_ACK itself is bounded by local RX before peer limits are known. Reject an advertised peer limit below four bytes because PING/PONG payloads are four bytes; use a typed negotiation/limit error. The defaults are local resource policy, not protocol-wide constraints.

Length parsing validates the at-most-five-byte ULEB, fifth-byte constraints, decoded value, checked conversion/addition, and remaining input before slicing or allocation. Wire encoder uses the corpus's canonical COBS/CRC/ULEB form. For a decoded frame with bounded nonminimal ULEB, re-encoding produces the canonical bytes specified by BVM09.

CAPS_REPORT is codec-only in this slice. Its count must be checked against remaining payload before any allocation; each descriptor has at least six encoded bytes, so `count <= remaining/6`. Also apply the configured local payload-derived element/storage cap before allocating. Preserve input order and duplicate capability identifiers as decoded data; this slice does not invent a duplicate-id rule or expose a negotiated descriptor API. Strings are immutable; byte slices returned by public codecs are bounded owned copies and do not alias caller-owned mutable input.

A configured local size-cap refusal is a distinct typed SDK limit error (for example `PayloadLimitExceeded`); do not relabel it as a BVM09 parse category. Malformed input within the configured bound maps to exact BVM09 categories: `input_too_short`, `missing_terminator`, `invalid_cobs`, `truncated_uleb`, `uleb_overflow`, `payload_length_mismatch`, `bad_crc`, `unsupported_version:<u8>`, `reserved_flags:<u8>`, `invalid_utf8`, `trailing_bytes`, `unsupported_value:<u8>`, `invalid_bool:<u8>`. Preserve vector IDs/expected values/categories; do not collapse structural and session errors.

Boundary tests explicitly include payload 0, 127, 128, 16,383, 16,384, 65,535 and 65,536; ULEB shortest/canonical output, nonminimal two-byte zero, five-byte nonminimal zero, five-byte low-15-bit boundary, fifth-byte high-bit overflow and continuation, truncation at each prefix; COBS 253/254/255-byte runs; and exact configured capacity / one-byte-over refusal. Corpus cases remain authoritative for their published values.

## 4. Injected bounded transport

The proposed public seam has semantics equivalent to:

```go
type RawFrameTransport interface {
    ExchangeRawFrame(ctx context.Context, request []byte, maxResponseBytes int) ([]byte, error)
    Close() error
}
```

Request/response are complete raw BVM frames including CRC, without COBS. A future stream adapter owns wire framing. Exchange must enforce `maxResponseBytes` before buffer growth, return exactly one complete raw frame or error (never partial success), and observe a finite deadline. `Close` is idempotent and cooperatively unblocks a pending exchange. The session owns the transport after a valid constructor succeeds and closes it once on `Close` or fatal transport/protocol failure. A callback that ignores both context cancellation and `Close` cannot be forcibly preempted; that nonconforming transport is outside the SDK guarantee and is an explicit gap.

The interface has no implicit discovery, process spawn, retry, or fallback. It performs no second exchange and fabricates no response. No mutex is held across transport callbacks.

## 5. Session state and exact response semantics

States are `new`, `connecting`, `ready`, and `closed`, with a separate single-flight bit while an operation is active. A valid constructor validates non-nil transport and all options before taking ownership; invalid construction performs no I/O and leaves ownership with the caller. After a successful constructor, ownership is transferred. `Connect` is valid only in `new`; wrong state, invalid arguments, nil context, or an already canceled/expired context returns before transport I/O.

`Connect(ctx, hostName, hostNonce)` sends HELLO with request ID `1`, flags exactly `0x01` (`response_required`), offered versions `[1,1]`, host name and nonce. It accepts only HELLO_ACK success flags exactly `0x02`, expected type, outer request ID `1`, selected version `1` within the offer, exact host-nonce echo, valid UTF-8 names, and a peer payload limit >=4. Store only `HelloAckInfo` (`selected_version`, board/runtime names, echoed host nonce, opaque board nonce, max payload). This is not a complete `BoardDescriptor`; CAPS_QUERY/CAPS_REPORT, capabilities and full descriptor discovery are a named follow-up.

`Ping(ctx, nonce)` is allowed only in `ready`; it sends PING with request ID `2` (later IDs increment through 65535 then wrap while skipping zero), flags exactly `0x01`, and the nonce. It requires PONG with success flags exactly `0x02`, expected type, same nonzero outer id and exact nonce. There is at most one outstanding request, so IDs are never reused while outstanding.

For responses, apply this precedence after structural frame decoding: (1) missing `is_response` -> `response-not-marked`; (2) `response_required` set on a response, including `0x03`/`0x07` -> `flags-mismatch`; (3) outer id mismatch -> `outer-id-mismatch`; (4) only for exact flags `0x06` and message type ERROR, decode ERROR payload and compare inner id; with those flags and another type return `error-wrong-type`; (5) success flags `0x02` with ERROR type -> `error-not-marked` without decoding its body; (6) other unexpected success type -> typed response-type error; (7) only then decode the expected response payload/nonce. Before decode, reject any callback result whose length exceeds `local_rx_cap + 12`, regardless of the transport's own enforcement. A valid correlated ERROR is returned as typed `BoardError`, not PONG. A valid board error after connection leaves session ready. An ERROR during Connect means handshake failure and closes the session.

The ten `response-exchanges.tsv` expected results are binding: `normal_exact` -> `ok`; `normal_response_required` -> `flags-mismatch`; `normal_unmarked` -> `response-not-marked`; `error_exact` -> `board-error`; `error_response_required` -> `flags-mismatch`; `error_wrong_inner_id` -> `error-id-mismatch`; `error_wrong_type` -> `error-wrong-type`; `error_unmarked` -> `error-not-marked`; `outer_id_mismatch` -> `outer-id-mismatch`; `error_marker_without_response` -> `response-not-marked`.

The client is single-flight regardless of peer pipelining advertisement. A concurrent method call fails immediately with typed `Busy`; a `closed` state takes precedence and returns `ClientClosed`. Hold in-flight ownership through full response identity, flags, payload and nonce/error validation. `Close` linearizes `closed` under the session lock before calling the transport, prevents new I/O, closes transport once outside the lock, and unblocks pending work. `Close` must return promptly; the transport close callback must not re-enter the session or deadlock with an in-flight exchange. If `Close` races with a callback, the operation rechecks state and suppresses stale success. No mutex is held across transport methods/callbacks.

A nil context is invalid before I/O. If context is already canceled or deadline expired before an exchange starts, return the typed context error without transport I/O or state mutation. After a callback returns, a concurrently linearized `Close` wins; otherwise check cancellation/effective deadline before accepting any response, including a board error. Once an exchange is in flight, cancellation/deadline is fatal and closes the session. Each operation uses one effective deadline: `min(caller deadline, now + configured finite timeout)`; never reset it for substeps. Use a finite configured timeout default of one second unless the caller supplies a shorter deadline or configured timeout. A transport must cooperate with context and `Close`; no automatic retry. After an exchange has begun, Connect failures close the session. Malformed frames, response mismatch, oversize/truncated input, timeout and transport errors close a ready session; preflight refusals leave state unchanged. A valid correlated board ERROR does not.

## 6. Shared vectors

Consume `code/fixtures/board-vm/protocol/v1/frames.tsv` directly, preserving all 150 row IDs, bytes, semantic values and error names; exact-main blob `4259da45429fc09e4c62d927fb1b385ed6ee4289`. It covers CRC, COBS, ULEB/frame boundaries, HELLO/PING and payload structures, including CAPS headers structurally. The independent `code/fixtures/board-vm/protocol/v1/reference.py` (main blob `5e2aec58a30e1e41b5b5ef8de9125007c89e651b`) has `--check`, uses only Python's standard library, and does not import Board VM code.

The exact fixture locator is `code/fixtures/board-vm/protocol/v1/response-exchanges.tsv` at main `0ad59a068697277442b40d08b1513e1fc6617424`, blob `ea4a05dd79a65a83ea80e38b9032b2b07b26430f`, mode `100644`, size 690. Its `expected` column is authoritative; ignore `ts_expected`. These rows are response-admission templates, not full wire/payload exchanges: `payload=none` is not a literal successful PONG body, and `payload=error` represents a valid ERROR payload. For a real PING happy path, provide an independently specified four-byte PONG nonce payload and assert the returned nonce. For each negative template, use a syntactically valid underlying payload and mutate only the indicated envelope/identity field so the intended classifier error is reached. A valid ERROR body remains valid bytes even when a control intentionally changes its message-type tag; response classification precedence checks the type before decoding that body. This fixture is a classifier oracle, not a generated Go test suite.

Session tests add independently specified HELLO/PING exchange and state/error cases; expected values must not come from the Go subject. BVM09 is the first corpus slice; bytecode and remaining follow-up slices are not implied. No CAPS session, descriptor negotiation, BVM02 compilation or execution claim.

## 7. Warrant and qualification boundary

`board-vm-crc.warrant` and `board-vm-crc-warrant-v2` are CRC-only: one `Bytes<1>` claim, exactly 256 singleton inputs. They do not cover frames/session, bytecode, a Go export, or observed Go-lane execution. Go `warrant-corpus` presently documents/runs v1. Main `VER04r` specifies S6 as Python and S7 as TypeScript; its Go decision is to finish v1 then land a separate Go v2 runner before S13/v1 deletion. Issue #20957 is the shared verified-corpus/real-session handoff/provider prerequisite. This draft claims no generated Go-v2 cases, source-bound Warrant evidence, or session evidence.

A future CRC Warrant claim must bind a real public Go CRC export through a supported source-bound producer, run pinned Warrant/model/corpus verification, and distinguish real export execution from independent expected values and externally judged negative controls. If Go v2 runner or #20957 provider is missing, log and implement that prerequisite; do not call handwritten vectors generated or call Go v2 adopted.

BVM10 requires a separate Go profile covering all 29 global IDs plus Go-local threats, exact symbols/tests/assumptions/gaps. No profile/source review grants `tested`, `bounded`, `exhaustive`, `checked`, `proved`, `release-ready`, or a VER tier.

## 8. Future acceptance; not performed here

A separate implementation PR adds README, Go BUILD/transitive dependency closure, changelog, BVM10 profile, and exports. Source-bound runs record exact commit/source/tool/run identities, actual commands/statuses, and regeneration/drift checks. The package must consume all applicable BVM09 vectors and response-exchange cases; add deterministic handshake/PING state/error tests, externally judged production negative controls, bounded malformed-input tests, Go vet and concurrency/race checks where meaningful. Library integer line coverage must meet the project threshold (>=95%); coverage is measurement, not proof. Fuzzing is deferred. Independent source/security review and exact-head CI remain required.

No full network backend, hardware support, MCU emulation, HIL, universal CWE exclusion, full VER adoption, or all-18 completion is claimed. #21326 remains separate from Go build-tool #21237 and virtual board #20933.

### 8.1. Go client library line measurement

For this slice, measure physical source lines by compiler block entry. Bind the exact production file set, hashes, build configuration, Go toolchain, instrumentation source, raw profile and reporter. Account for every physical line in the selected library, including generated production source. Keep tests and dependencies separate. Derive eligibility from source before reading execution counts.

- Count each file and line once if it contains an executable statement token, a switch or select clause header, or an `else`. Include multiline statements, in-body declarations, one-line function bodies and empty arms. Blank lines, comments, structural delimiters, signatures and non-executable declarations alone add no lines.
- Map each statement token to its unique containing profile block using one-based, half-open byte columns. Under Go 1.26.1 `src/cmd/cover/cover.go`, map each clause header to the unique entry starting immediately after its colon (`clause.Colon+1`) and each `else` to the entry immediately after the keyword (`elseOffset+4`). Include zero-statement entry counters. Retain all associations on shared lines, including `else if`.
- Credit a line only if every associated counter is positive. Reject missing or ambiguous mappings, orphan profile rows, source drift and unsupported layouts. Revalidate the mapping on instrumentation changes. Retain the per-line counter ledger and integer totals. Require a nonempty denominator and `100 * hit_lines >= 95 * eligible_lines`.

Exercise the reporter with missing and orphan mappings, an unentered empty arm and a mixed-hit line. Report Go statement coverage separately. Entry counts establish no individual operand, branch or machine-instruction coverage.

## 9. Decisions before implementation

- Confirm `ExchangeRawFrame`, ownership, cancellation and cooperative close contract.
- Confirm 4,096 local TX/RX defaults, 65,535 local maximum and peer-TX/local-RX distinction.
- Confirm the finite timeout default and public typed error names; constructor ownership transfers only after successful validation.
- Confirm the independent Go CRC export producer and #20957/provider/Go-v2 prerequisite; make no evidence claim before source-bound support exists.

## Additive operation clarification

After HELLO succeeds, the first subsequently dispatched operation uses request
ID 2. CAPS uses ID 2 when it is first; PING uses ID 2 when it is first. IDs are
consumed only at dispatch, remain nonzero, wrap 65535 to 1, and are not
consumed by preflight refusal. A valid correlated BoardError after a ready
03a operation leaves the session ready. BVM04e multipart upload is an explicit
exception: after PROGRAM_BEGIN dispatch, ambiguous partial-upload failures
close the session. BVM01 request-only board admission remains unchanged.

# BVMS-47 — Bounded Python Board VM response framing

**Status:** implemented candidate; scoped review and exact-head qualification pending.
**Baseline:** `origin/main` at `fadfc8af314c619f4ad6d69bb70b8b4ad199ce18`.
**Scope:** bounded receive framing and response deadlines in the Python Board VM
host SDK's built-in TCP and stream-backed RFCOMM transports. The native BLE
bridge is inspected below but is a separate follow-up because its platform
notification queue is outside the Python `_read_frame` path. This proposal adds
no protocol message, device capability, or hardware behavior.

## 1. Findings and source scope

`BVM01` defines a zero-terminated COBS stream frame and a `u16`
`HelloAck.max_frame_payload`, but it does not define a hard maximum for a
pre-handshake response frame or for the encoded wire length. `BVM04` calls for
transport timeouts and fake transport timeout tests, and says discovery should
send a single short `HELLO`; neither spec currently defines a total-frame byte
bound or an absolute receive deadline.

At the baseline, `TcpTransport._read_frame` and the RFCOMM path in
`BluetoothTransport._read_frame` append one byte at a time until a zero
delimiter, with no byte limit. TCP sets one socket timeout for each read loop;
continued trickle traffic can keep resetting the inactivity window. Bluetooth
accepts `timeout_ms` but does not apply it to the blocking stream read. Both
methods return a full owned `bytes` copy after accumulation, so the delimiter
alone does not bound memory.

The Python native Bluetooth path is separate from those `_read_frame` loops.
`board_vm_native.bluetooth_transact` currently allocates `wire.len() + 4096`
bytes, while Rust `board_vm_language_core::bluetooth_transact_wire_frame`
constructs the BLE transport with `WIRE_BYTES = 4096`. The BLE transport stores
both a wire array and a pending-byte array of that size and reports
`FrameTooLarge` at the buffer boundary. Those fixed arrays do **not** bound the
earlier CoreBluetooth notification queue: the platform callback copies each
notification into an unbounded `VecDeque<Vec<u8>>` before `read_notification`
checks its caller output. The macOS adapter uses a separate 5-second I/O timeout
and does not receive Python's `timeout_ms`. BVMS-47 does not claim the native
BLE path is bounded or covered by its deadline policy; it records this as an
explicit remaining gap for a separate design. Connection setup and frame-read
deadlines are distinct.

The audited source locations are `code/packages/python/board-vm-native/src/board_vm_native/__init__.py`
(`TcpTransport`, `BluetoothTransport`, and `Session`),
`code/packages/python/board-vm-native/src/lib.rs` (the Python Bluetooth
extension allocation), `code/packages/rust/board-vm-language-core/src/lib.rs`
(the native bridge's 4,096-byte BLE transport instantiation),
`code/packages/rust/board-vm-bluetooth/src/lib.rs` (fixed wire/pending arrays),
and `code/packages/rust/board-vm-bluetooth/src/macos_core_bluetooth.rs`
(notification queue and platform wait). These names refer to the baseline
above, not the parser agent's later BVMS46 branch head.

Relevant comparison snapshots are intentionally identified by their own
branches, not attributed to `origin/main`:

| Implementation | Snapshot | Existing receive bound/deadline |
|---|---|---|
| Rust `board-vm-stream` and RFCOMM | `origin/main` at `fadfc8af` | `StreamTransport` defaults to a 1,024-byte wire array and rejects overflow; deadline behavior belongs to the caller's stream. |
| Go Board VM client | `codex/board-vm-go-client` at `6d22c9a427cf0702f0265ceb5dc38df7440af623` | Uses a `bufio.Reader` sized from the protocol `u16` payload maximum (65,535) and sets one transport deadline before the exchange. This client is a separate branch, not the current main source. |
| TypeScript Board VM client | `codex/board-vm-typescript-client` at `535462387b5637c0d7c011554daaeeb87a0c62cd` | Session default and session maximum payload are both 4,096; its TCP transport queue defaults to 8,192 bytes. Session reads enforce the COBS-derived wire bound and a whole-request timer. This client is a separate branch. |

The Go codec and TypeScript codec can represent a payload up to 65,535 bytes,
matching the `HelloAck` field width. The TypeScript session deliberately uses a
smaller 4,096-byte local profile. These implementations show available
precedents, not an existing repository-wide receive policy. Rust's 1,024-byte
default is a wire-buffer size, not a payload limit.

## 2. Proposed Python limit

Give `Session` an explicit `max_frame_payload` local limit. The proposed default
is `4_096`, matching the TypeScript session's current default and hard session
maximum; callers may configure a smaller or larger value through `65_535`, the
largest value representable by BVM01's `HelloAck.max_frame_payload`. This is a
Python host policy, not a new BVM01-wide cap. Validate the option before the
transport sends `HELLO`; reject zero, booleans, non-integers, and values above
`65_535` with a typed configuration error. This component applies that option
only to TCP and stream-backed RFCOMM. Native BLE remains on its current fixed
buffer/queue path until separately designed. Before writing `HELLO`, also
preflight its actual encoded payload against the local limit; a syntactically
in-range limit that cannot hold that `HELLO` must fail locally without I/O.

The reader must convert a payload cap to a **wire-byte cap**, counting the final
zero delimiter. For a payload limit `p`, a conservative maximum is:

```text
raw_max = 5-byte frame header + 5-byte maximum ULEB128 length + p + 2-byte CRC
wire_max = raw_max + ceil(raw_max / 254) + 1-byte delimiter
```

For the default `p = 4_096`, `raw_max` is 4,108 bytes and `wire_max` is 4,126
bytes. For the protocol field maximum `p = 65_535`, the derived wire bound is
65,807 bytes. Use checked integer arithmetic and the same conservative COBS
bound as the existing TypeScript and Go codecs. Do not guess from the payload
length, allocate from an untrusted ULEB128 value before this bound, or assume
the delimiter alone is a limit.

The built-in TCP and stream-backed RFCOMM transports must enforce the
configured wire cap while accumulating, before appending a byte that would
exceed it. A delimiter at exactly the cap is eligible for decode. If the
accumulator reaches the cap without a delimiter, return a typed
`FrameTooLarge` transport failure immediately; a legal frame cannot consume the
entire cap without its delimiter. Do not wait for another byte after this
terminal boundary. Native BLE's arrays and response output capacity remain
documented observations only; they do not substitute for bounding its earlier
notification queue.

The raw protocol decoder remains a structural codec. The local byte bound is
enforced by receiving transports before decode; it does not change decoder
acceptance for an already-owned byte slice.

## 3. Absolute response deadline and failure lifecycle

Use the existing `timeout_ms` argument as one monotonic deadline for the entire
response-frame receive in the TCP and RFCOMM stream transports, starting after
the request write completes and before the first response read. Each read waits
only for the remaining time. A peer that sends one byte just before the old
inactivity timeout must still hit the original deadline; progress does not
restart it.

- TCP computes one `time.monotonic()` deadline and sets the socket timeout to
  the remaining duration before each read. Recheck the monotonic deadline as
  soon as each read returns, before accepting a delimiter; a terminal byte
  received at or after the deadline is still a timeout. Before the next
  transaction's `sendall`, restore its configured write timeout so a small
  leftover read timeout from the previous response cannot unexpectedly govern
  a later send.
- RFCOMM stream reads must wait for readiness using a timeout-capable stream
  path, then read available bytes in nonblocking mode. On `EAGAIN`, wait again
  using only the remaining deadline; do not allow readiness followed by a
  blocking read to exceed it. Recheck the deadline after each read and before
  accepting a terminal delimiter. If the platform stream cannot provide
  bounded reads, fail with a typed unsupported-timeout error instead of
  ignoring `timeout_ms`.
- Native CoreBluetooth notification waits are outside this component. Their
  separate 5-second I/O timeout and pre-copy unbounded queue remain open; do
  not claim that Python's request deadline reaches that path.

A framing timeout, EOF, or size overflow closes the built-in TCP/RFCOMM stream
and latches it closed so `_io` cannot silently open a new connection on the
next call. If `Session`'s bounded structural decode rejects COBS, CRC, or the
payload cap, `Session` closes and latches its built-in transport too. The
high-level `Session` becomes unusable after that failed request. Preserve the
original typed timeout/size/protocol error even if closing also fails. A direct
standalone `transact` caller still receives raw framed bytes and is responsible
for deciding how to handle a later decode error.

## 4. Post-HELLO limit

Before `HELLO_ACK`, enforce only the configured local limit. Once a valid
`HELLO_ACK` is decoded, set the session's local response policy to:

```text
effective_payload_limit = min(local_max_frame_payload, hello_ack.max_frame_payload)
```

Require the advertised limit to be nonzero. A board may advertise a larger
limit than the host accepts; clamp to the local limit rather than rejecting the
peer. Applying the `min` value to inbound response payloads is a Python local
resource policy; BVM01's flow-control text explicitly requires the host's
outbound payloads to respect the board advertisement. Use the effective value
for subsequent outbound frame encoding, bounded inbound structural decoding,
and the derived wire-byte cap. Check the decoded payload's actual declared
length against the effective limit before high-level body decoding: a
`payload_limit + 1` frame can still fit inside the conservative wire bound due
to its slack. Do not change raw decoder permissiveness or add unrelated
response-version/nonce checks in this work item. The frame limit is resource
policy and protocol negotiation, not authentication.

The existing custom transport call shape
`transact(frame, timeout_ms=...)` must remain compatible. Built-in TCP/RFCOMM
transports may receive the cap through their constructor or an optional
built-in-only setting; do not add a new required keyword to custom
`transact` implementations. `Session` checks the returned wire length and
decoded payload before high-level body decoding. Check a returned `bytes`
object's actual underlying length without calling subclass `__len__` or
indexing hooks, reject other response types before invoking their hooks, and
normalize an accepted bytes subclass to plain immutable bytes before parsing.
A custom transport's own allocation cannot be bounded by this post-return
check, so document its responsibility without claiming every injected
transport is protected.

The HELLO_ACK payload-limit policy is also limited to TCP and stream-backed
RFCOMM. Native BLE's existing decode/handshake behavior is unchanged by this
component, including how it handles a zero advertised payload limit.

## 5. Bounded fake-peer verification

Tests use loopback TCP and deterministic in-memory/stream fakes only. They do
not scan for, connect to, or mutate physical Bluetooth devices. Exercise the
public `Session`, `TcpTransport.transact`, and `BluetoothTransport.transact`
paths; do not rely only on direct calls to private `_read_frame` helpers.

Required bounded cases:

1. Validate cap configuration at zero, one, default, protocol maximum,
   maximum-plus-one, `bool`, and non-integer boundaries before a request is
   written. The value `1` is in the numeric option range but cannot hold the
   normal `HELLO`; assert its payload preflight fails before transport I/O.
2. Accept a valid frame whose complete wire length is at or below the derived
   cap, including a maximum-payload frame. A delimiter at exactly `wire_max`
   is eligible for decode. If the accumulator reaches `wire_max` without a
   delimiter, reject immediately with the named frame-size error; do not wait
   for a `wire_max + 1` byte. Assert the accumulator does not exceed the
   configured cap; do not require a valid frame to occupy every byte of the
   conservative COBS bound.
3. Preserve `TcpTransport.transact` and stream-backed
   `BluetoothTransport.transact` (`native_transport=False`) as raw framed-byte
   APIs: the transport reports timeout/EOF/size failures, while `Session`'s
   bounded structural decode reports malformed COBS and bad CRC. Assert
   `Session` closes/latches its built-in transport after those errors; a direct
   standalone transport caller still receives complete raw bytes and may
   decode them separately. Native GATT is outside this case.
4. Use a fake peer that sends bytes continuously at an interval shorter than
   the configured `timeout_ms`. Assert the whole-frame deadline fires within a
   small bounded wall-clock tolerance despite ongoing progress. Also cover a
   silent peer and a partial-frame peer. After a response completes near its
   deadline, run a second transaction and confirm the previous reduced TCP
   read timeout does not leak into its `sendall`.
5. Run the same timeout and cap boundary cases for the RFCOMM stream path using
   a fake file/stream peer. Native BLE queue bounding and deadline propagation
   are explicitly not claimed by this component and require a separate review
   covering the platform callback before allocation.
6. Test `HELLO_ACK.max_frame_payload` below, equal to, and above the configured
   local limit. Verify the effective value clamps correctly and both outgoing
   and incoming post-handshake frames over that effective limit fail. Include
   a valid `effective_payload_limit + 1` response whose encoded wire length
   remains below the conservative wire cap, proving the decoded payload check
   independently enforces the semantic limit before high-level body decode.
7. Add isolated source mutants for (a) removing the receive-size guard and
   (b) resetting the deadline after each byte. Require the corresponding
   named public-path assertion to catch each mutation. Mutate only an owned
   source/build copy and reject compile failures or generic timeouts as
   positive evidence.

Use small configured limits in boundary tests. Keep sleeper/peer loops
deterministic and time-bounded; never use an OOM-sized frame. Report statement
and branch coverage separately for changed production code, with tests and
inline test code excluded from the production denominator. Windows execution
must be reported as not run unless a native Windows runner actually ran the
tests.

## 6. Explicit non-goals and open distinctions

- No BVM01 wire format, field width, transport capability, or Board VM firmware
  behavior changes. The `4_096` default is a local Python setting based on an
  existing SDK session profile; it does not become a universal protocol rule.
- No native CoreBluetooth queue/deadline change or real-device verification.
  Its callback queue is a known gap; fixed downstream wire arrays do not bound
  that earlier copy.
- No universal receive policy for the separate Go, TypeScript, or Rust SDK
  branches. Their cited values differ by layer and by branch.
- No proof of availability, authentication, or general resistance to every
  denial-of-service condition. The scoped result is bounded frame accumulation
  and a monotonic response-frame deadline for the named Python TCP/RFCOMM
  transports only. A small bounded wire frame can still contain a hostile
  semantic field that triggers a large allocation; the Rust language-core
  `RUN_REPORT.return_count` allocation is separately open and not discharged
  by this frame-reader policy.
- The `Session` API currently performs structural decode but does not own a
  full strict response-correlation state machine; response type/ID semantics
  remain outside this issue.

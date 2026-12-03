# BVMS-47 — Bounded Python Board VM response framing

**Status:** proposal; implementation requires separate review and authorization.
**Baseline:** `origin/main` at `fadfc8af314c619f4ad6d69bb70b8b4ad199ce18`.
**Scope:** bounded receive framing and response deadlines in the Python Board VM
host SDK's built-in TCP and Bluetooth transports, including the native bridge
buffer path. This proposal adds no protocol message, device capability, or
hardware behavior.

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
`FrameTooLarge` at the buffer boundary. These buffers are finite, but their
current size is not derived from the Python session's timeout or from a
negotiated payload limit. The macOS CoreBluetooth adapter also has its own
5-second I/O timeout; it does not receive the Python call's `timeout_ms`.
Connection setup and frame read deadlines are separate concerns.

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
`65_535` with a typed configuration error.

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

The built-in TCP and stream-backed Bluetooth transports must enforce the
configured wire cap while accumulating, before appending a byte that would
exceed it. A delimiter at exactly the cap is eligible for decode; a nonzero
byte that would take the frame past the cap returns a typed `FrameTooLarge`
transport failure without growing the accumulator further. Since the
Bluetooth bridge is currently fixed at 4,096 wire bytes, the accepted
configuration must also be passed through the native bridge and its Rust
`WIRE_BYTES`/response output bounds must be derived from the same configured
payload cap. A stale fixed 4,096-byte native buffer must not silently override a
larger selected limit. The native path must return a typed size error at its
boundary too.

The raw protocol decoder remains a structural codec. The local byte bound is
enforced by receiving transports before decode; it does not change decoder
acceptance for an already-owned byte slice.

## 3. Absolute response deadline and failure lifecycle

Use the existing `timeout_ms` argument as one monotonic deadline for the entire
response-frame receive, starting after the request write completes and before
the first response read. Each read waits only for the remaining time. A peer
that sends one byte just before the old inactivity timeout must still hit the
original deadline; progress does not restart it.

- TCP computes one `time.monotonic()` deadline and sets the socket timeout to
  the remaining duration before each read.
- RFCOMM stream reads must wait for readiness using a timeout-capable stream
  path, then read available bytes without blocking past the remaining deadline.
  If the platform stream cannot provide bounded reads, fail with a typed
  unsupported-timeout error instead of ignoring `timeout_ms`.
- Native Bluetooth calls must carry the remaining deadline through the Python
  bridge to the Rust notification wait. The CoreBluetooth adapter's static
  I/O timeout remains a ceiling: each wait uses the smaller of that ceiling and
  the remaining Python request deadline. Connection discovery/connect timeouts
  remain separate and must not be described as a frame receive deadline.

A timeout, malformed frame, EOF, or over-limit partial frame leaves stream
position ambiguous. The built-in transport closes its underlying connection
and the high-level `Session` becomes unusable after that failure; later calls
must return a closed-session error, not attempt to decode a tail as a new
response. Preserve the original typed timeout/size/protocol error as the
observable failure.

## 4. Post-HELLO limit

Before `HELLO_ACK`, enforce only the configured local limit. Once a valid
`HELLO_ACK` is decoded, set the session payload limit to:

```text
effective_payload_limit = min(local_max_frame_payload, hello_ack.max_frame_payload)
```

Require the advertised limit to be nonzero. A board may advertise a larger
limit than the host accepts; clamp to the local limit rather than rejecting the
peer. Use the effective limit for subsequent outbound frame encoding, inbound
frame decoding, and the derived wire-byte cap. Do not change raw decoder
permissiveness or add unrelated response-version/nonce checks in this work
item. The frame limit is resource policy and protocol negotiation, not
authentication.

`Session` must pass its local cap into each built-in `TcpTransport` or
`BluetoothTransport` transaction so a cap selected at the session boundary is
enforced before the transport allocates a complete response. If callers supply
a custom transport, its contract must state whether it enforces a receive cap;
post-return checks alone cannot prevent that custom transport from allocating
unbounded memory internally.

## 5. Bounded fake-peer verification

Tests use loopback TCP and deterministic in-memory/stream fakes only. They do
not scan for, connect to, or mutate physical Bluetooth devices. Exercise the
public `Session`, `TcpTransport.transact`, and `BluetoothTransport.transact`
paths; do not rely only on direct calls to private `_read_frame` helpers.

Required bounded cases:

1. Validate cap configuration at zero, one, default, protocol maximum,
   maximum-plus-one, `bool`, and non-integer boundaries before a request is
   written.
2. Accept a valid frame whose complete wire length is at or below the derived
   cap, including a maximum-payload frame. For a missing delimiter, accept no
   more than `wire_max` bytes and reject the next nonzero byte with the named
   frame-size error. Assert the accumulator does not exceed the configured
   cap; do not require a valid frame to occupy every byte of the conservative
   COBS bound.
3. Reject malformed COBS and bad-CRC responses through the public transports;
   assert the transport closes and a later request cannot consume the tail.
4. Use a fake peer that sends bytes continuously at an interval shorter than
   the configured `timeout_ms`. Assert the whole-frame deadline fires within a
   small bounded wall-clock tolerance despite ongoing progress. Also cover a
   silent peer and a partial-frame peer.
5. Run the same timeout and cap boundary cases for the RFCOMM stream path and
   the Rust native Bluetooth bridge with fake links. The bridge test must show
   the configured cap reaches the native receive buffer/error path; no real
   Bluetooth adapter is needed.
6. Test `HELLO_ACK.max_frame_payload` below, equal to, and above the configured
   local limit. Verify the effective value clamps correctly and both outgoing
   and incoming post-handshake frames over that effective limit fail before
   unbounded accumulation.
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
- No real-device verification or claim that every platform Bluetooth stack
  provides the same deadline behavior. The native fake-link tests qualify the
  bridge contract only.
- No universal receive policy for the separate Go, TypeScript, or Rust SDK
  branches. Their cited values differ by layer and by branch.
- No proof of availability, authentication, or general resistance to every
  denial-of-service condition. The scoped result is bounded frame accumulation
  and a monotonic response-frame deadline for the named Python transports.
- The `Session` API currently performs structural decode but does not own a
  full strict response-correlation state machine; response type/ID semantics
  remain outside this issue.

# device-link

The pipe to one device, with deadlines and connection epochs: `ByteLink` for
streams, `PacketLink` for packets, `Connector` to make a new one, `BoundConnector` to
stay with one physical device. An unbound connector
accepts device changes: use `pin_first`, or bind after the first connect. Spec:
[`DIO00-fault-plan-and-device-link.md`](../../../specs/DIO00-fault-plan-and-device-link.md), part B.

## Where it sits

Layer L3 of the print stack, below the printer session and above real
transports (USB, serial, TCP, BLE), which are separate adapters. It knows
nothing about printers. `no_std + alloc`; depends on `mono-clock`, and on
`fault-plan` only with the `fake` feature.

## Usage

```rust
use device_link::fake::{LinkEffect, LinkOp, MemoryLink};
use device_link::*;
use fault_plan::FaultPlan;
use mono_clock::{SimClock, Wait};

let props = LinkProperties {
    direction: Direction::Bidirectional,
    duplex: Duplex::Half,
    delivery: Delivery::Acked,
    epoch: 1,
};
let mut faults = FaultPlan::new();
faults.queue(LinkOp::Write, LinkEffect::Disconnect { after: 2 });
let mut link = MemoryLink::new(SimClock::new(), props, faults);

let error = link.write(b"label", Wait::NoWait).unwrap_err();
assert_eq!(error.progress, Progress::AtLeast(2)); // maybe more arrived
assert_eq!(link.read(&mut [0; 8], Wait::NoWait), Err(LinkError::Disconnected));
```

`PacketStream::new` refuses a transport that may lose packets silently
(`Delivery::Unacked`); `PacketStream::new_lossy` is the explicit choice, for a
protocol above that checks what it receives.

## Properties

| ID | Property | Mutant it rejects | Evidence |
|---|---|---|---|
| DL-P1 | without faults, written bytes are the concatenation of writes | drops the last byte | tested (E3) |
| DL-P2 | on a write error the far end grew by a prefix at least `progress` long | reports the requested length | tested (E3, E4) |
| DL-P3 | after disconnect or close every transfer fails | reconnects silently | tested (E3, E4) |
| DL-P4 | short and empty reads lose no incoming byte | discards the unread tail | tested (E3) |
| DL-P5 | no write succeeds at or past its deadline | ignores the deadline | tested (E3, E4) |
| DL-P6 | `PacketStream` output equals input for any chunking and packet size | loses the remainder | tested (E3) |
| DL-P7 | `PacketStream` never sends a packet longer than `max_payload` | off-by-one chunk | tested (E3, E4) |
| DL-P8 | connector epochs strictly increase | reuses the epoch | tested (E3) |
| DL-P9 | a bound connector takes no other device, and says nothing to it | accepts any device | tested (examples; no mutant wrapper) |

The mutants (DL-P1 to DL-P8) are wrapper implementations in `tests/properties.rs`. Nothing here
is proved; the chunk arithmetic is a Warrant candidate, the rest is
`not-yet-provable` (stateful).

## Fault matrix

`tests/fault_matrix.rs`: each row is injected, checked for its typed result and
followed by a successful transfer, on the same link if it is alive, else on a
new one with a larger epoch.

| Operation | Injected | Handling | Recovery |
|---|---|---|---|
| write | timeout, partial, disconnect, busy, OS error, access denied, protocol, slow | typed `WriteError` with honest progress; no retry | same link, or reconnect |
| read | timeout, disconnect (with and without bytes), busy, OS, access denied, protocol, slow, zero length, short | typed error, `Ok(0)` or fewer bytes | same link, or reconnect |
| close | timeout, OS error, access denied, protocol | error returned, link closed anyway; second close `Ok` | new link |
| connect | timeout, busy, OS, access denied, identity changed, not found, slow | typed `ConnectError`, no epoch used | next connect |
| send (second packet) | timeout, partial, disconnect before and after, busy, OS, access denied, protocol, slow, drop, duplicate | `AtLeast(whole packets before)`; drop and duplicate are silent, as on real packet links | same link, or a new one |
| recv | timeout, disconnect, busy, OS, access denied, protocol, overlong length, slow, zero length, drop, duplicate | typed error or the surviving packet | same link, or a new one |
| connect, bound | another device answers without saying (`OtherDevice`), named or nameless | `IdentityChanged`, nothing read or written | only the original device, or a person rebinding (`tests/bound.rs`) |

Silent packet loss and duplication cannot be detected at this layer: the
protocol above must number or acknowledge.

## Weakness matrix

One row per class of `weakness-registry-v2.json` (VER15, VER15a), Rust.

* **excluded**: cannot happen by construction, for this crate's own code. The
  analyzer does not analyze dependencies (VER08a G-1); in-repo exclusions are
  not inherited here.
* **tested**: applies; attack-pattern tests, fuzzing and a written argument.
  This is **not** the registry's proof floor: no machine proof exists, so under
  VER15 section 4 each such row is an unapproved exemption, not `discharged`.
* **gap**: applies and is not dealt with here.

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 416 | Use After Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 787 | Out-of-bounds Write | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 125 | Out-of-bounds Read | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 415 | Double Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 476 | NULL Pointer Dereference | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 190 | Integer Overflow to Buffer Boundary | tested | chunk and capacity arithmetic subtracts from a checked bound; `max_payload` of `usize::MAX`, `accept`/`after` of `usize::MAX` and `u32::MAX` epochs in `tests/hostile.rs`. No proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | no output in any language is produced |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | fakes are capped at 32 MiB and 65,536 packets; the adapter buffers at most 64 KiB; fuzz allocation budget in `tests/fuzz_targets.rs` |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | every operation is linear in its input |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user at a time |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | a deadline is checked and then the single injected operation runs; no shared external resource |
| 502 | Deserialization of Untrusted Data | excluded | nothing is deserialized |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | oversized packets and short buffers are refused before I/O; a link that overstates a receive is `Protocol`: `tests/hostile.rs` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | the only cast is in tests; production code has none |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | slices are bounded by the lengths checked in the same function; `tests/fuzz_targets.rs` under `catch_unwind` |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` in `src/`; 100,000-case fuzz |
| 252 | Unchecked return value | tested | every inner call result is matched; clippy `-D warnings` |
| 345 | Insufficient verification of data authenticity (storage, peer) | **gap** | a link authenticates nothing: whatever is on the other end of the cable is believed. Device identity (DIO06) is a claim, not a proof |
| 835 | Loop with unreachable exit | tested | the only loop is over the chunks of a finite slice |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

## Tests

`tests/properties.rs` (E3, fixed seeds), `tests/fault_matrix.rs`,
`tests/fuzz_targets.rs` (100,000 byte-decoded sequences), `tests/hostile.rs`,
`tests/bound.rs` and `tests/surface.rs`. Measured with cargo-llvm-cov over
`src/`: 98.1% of lines, 96.0% of branches (nightly). `BUILD` does not gate on
coverage.

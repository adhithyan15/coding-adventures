# event-hub

Tell several listeners what happened without ever waiting for any of them.
Spec: [`EVT00-event-hub.md`](../../../specs/EVT00-event-hub.md).

## Where it sits

```text
 publisher ──publish──▶ Hub ──ring──▶ subscriber (polls when it likes)
     │                        └─ring─▶ subscriber
     └──set──▶ Retained ◀──get── a late or lagged subscriber
```

It knows nothing about what an event means. `no_std + alloc`, no dependencies,
no capabilities.

## Usage

```rust
use event_hub::{HubTag, Delivery, Hub, HubLimits, Overflow, SubscriptionOptions};

let mut hub: Hub<&str> = Hub::new(HubTag(1), HubLimits { max_subscribers: 4, max_capacity: 16 });
let options = SubscriptionOptions { capacity: 2, overflow: Overflow::DropOldest };
let sub = hub.subscribe(options).unwrap();

for word in ["a", "b", "c"] {
    hub.publish(word);
}
// "a" did not fit, and the hub says so before handing out what survived.
assert_eq!(hub.poll(sub).unwrap(), Some(Delivery::Lagged { missed: 1 }));
assert_eq!(hub.poll(sub).unwrap(), Some(Delivery::Event { seq: 2, event: "b" }));
assert_eq!(hub.poll(sub).unwrap(), Some(Delivery::Event { seq: 3, event: "c" }));
assert_eq!(hub.poll(sub).unwrap(), None);
```

## Using it correctly

- To catch up: subscribe first, then read `Retained`, then skip events the
  snapshot covers. Do the same again after `Lagged`.
- The publisher publishes first, then calls `Retained::set` with that number.
- A publisher that catches a panic from `publish` must compare `last_seq()`
  with its value before. If it moved, the event was published: call
  `retained.set(hub.last_seq(), state)`, with the event in `state`, before
  anyone polls or publishes again. Without it a subscriber reads the old state
  after `Lagged` and silently differs from then on.
- Unsubscribe every subscription. An abandoned one keeps its place and its
  ring until the hub is dropped (bounded by `HubLimits`).
- Publishing: the hub itself allocates nothing. `E::clone` may, and the size of
  an event is yours to bound (use `Rc` or `Arc` for large ones).
- `E::clone` and `E`'s destructor should not panic. If one does, the panic
  reaches the publisher and subscribers not yet served are told (`Lagged`);
  `DropOldest` ones also lose what was waiting.
- A hole in `seq` without `Lagged` is numbering (an injected source), not loss.
- `source_faults()` above zero means the injected source gave an answer the hub
  refused; watch it if you inject a source.
- Nothing is durable.
- Give each hub its own `HubTag`. An id carries it, and another hub answers
  `ForeignId` without touching anyone. Two hubs given the same tag cannot tell
  their ids apart.

## Properties

Evidence labels: **sampled** = seeded random cases; **measured** = observed with
the counting allocator; **not proved** = none of these is a formal proof.
The specification's Warrant candidate (ring index and `missed` accounting) is
`not-yet-provable`.

Each runs as a `check_property` test with a fixed seed
(`tests/properties.rs`) against the hub as shipped, then against a mutant: a
wrapper defined in the test that puts the bug between the hub and the observer.
`tests/no_test_hooks.rs` allows only the listed `cfg` lines in `src/` and only
the features `default` and `fake`, so no build option brings a bug back. It
cannot see a flag tested by an ordinary `if`; review covers that.

| ID | Property | Mutant | Evidence |
|---|---|---|---|
| EH-P1 | a subscriber that keeps up gets every event, once, in order | skips one | sampled |
| EH-P2 | delivered plus `missed` equals the number published since subscribe | miscounts a drop | sampled |
| EH-P3 | delivered `seq` values strictly increase | DropOldest reorders | sampled |
| EH-P4 | `Lagged` appears exactly at the gap | marker at the wrong end | sampled |
| EH-P5 | retained state plus later events equals folding all events | stamp one early, so a covered event is applied again | sampled |
| EH-P6 | a stale `SubId` reads nothing | generation not checked | sampled |
| EH-P8 | whatever the sequence source proposes, numbers strictly increase | trusts the source; believes any forward answer | sampled |
| EH-P7 | no ring outgrows its capacity; the hub itself allocates nothing when publishing | ring grows | sampled; measured over 1,000,000 publications of `u64` |

## Fault matrix

The one injected dependency is the sequence source (`SeqSource`, fake
`FaultySeqSource` behind feature `fake`); the other faults are what subscribers
do, plus running out of places or memory. `tests/fault_matrix.rs` and
`tests/hostile.rs` inject each one and then show the same hub working.

| Fault | Specified answer | Recovery checked |
|---|---|---|
| never polls (DropOldest) | others unaffected; `Lagged` then the newest | drains, then gets the next event |
| never polls (DropNewest) | others unaffected; the oldest then `Lagged` | same |
| drains only partly after a burst | keeps discarding until `Lagged` is read | same |
| unsubscribes mid-stream | stale id reads and removes nothing | slot reused, both others served |
| subscribes late | no history | gets the next event |
| another hub's id | `ForeignId`; nobody read or removed | both hubs serve their own |
| one subscriber too many | `TooManySubscribers` | succeeds after an unsubscribe |
| ring cannot be allocated | `Allocation`, no slot used | repeated calls answer the same |
| event `clone` or destructor panics | panic reaches the publisher; unserved subscribers get `Lagged` (`tests/panic_faults.rs`) | next event reaches all |
| sequence source panics | nothing published, no number used | next publication normal |
| sequence source repeats, goes back or answers 0 | the number is one above the last | next publication normal |
| sequence source jumps ahead, up to `MAX_SEQ_PROPOSAL` (`2^63`) | the hole is kept; no `Lagged`, nothing lost | counting goes on from there |
| sequence source answers above the ceiling (`u64::MAX`, a huge jump) | refused: the number is one above the last; `source_faults()` rises | next publication normal |

Fuzzing: 200,000 byte-decoded operation sequences against a `Vec` model
(release run; a tenth in debug), with a 64 KiB allocation budget per case.

## Weakness matrix

One row per class of `weakness-registry-v2.json` (VER15, VER15a), Rust.

* **excluded**: cannot happen by construction, for this crate's own code. The
  analyzer does not analyze dependencies (VER08a G-1); the in-repo ones also
  forbid `unsafe` but their exclusions are not inherited here.
* **tested**: applies; attack-pattern tests, fuzzing and the written argument.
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
| 190 | Integer Overflow to Buffer Boundary | tested | sequence numbers, `missed` and lost counts saturate (`hub.rs`, `seq.rs`); saturation tests; a source cannot move the numbering above `2^63` |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | nothing is serialized |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | subscriber count and every ring capacity are bounded at construction; the hub itself allocates nothing when publishing, but `E::clone` may and event size is for the caller to bound. `tests/hostile.rs`, `tests/fuzz_targets.rs` (allocation budget). No bounded-step proof: below the registry floor |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | publish is linear in subscribers, poll is O(1); both bounded by `HubLimits` |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads or shared state; every call takes `&mut self` |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | no check against outside state that can change between check and use |
| 502 | Deserialization of Untrusted Data | excluded | nothing is decoded |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | capacities of zero or too large and unknown subscriber ids are refused: `tests/hostile.rs`, mutants in `tests/properties.rs` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | no narrowing of caller input; no lint enforces it |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | subscriber ids are checked against the slot table and generation before use; `tests/fuzz_targets.rs` |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` outside tests; `catch_unwind` fuzzing of operation scripts. Allocation failure at construction is returned, elsewhere it aborts |
| 252 | Unchecked return value | tested | results are `#[must_use]`/`Result`; clippy `-D warnings` |
| 345 | Insufficient verification of data authenticity (storage, peer) | excluded | no data is read from storage or a peer |
| 835 | Loop with unreachable exit | tested | no unbounded loop; all loops run over the bounded slot table or ring |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

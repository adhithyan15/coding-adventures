# record-log

A crash-safe, append-only log of checksummed records over an injected storage
medium. Spec: [`DQ00-record-log.md`](../../../specs/DQ00-record-log.md).

## Where it sits

The bottom of the durable stack: `record-log` → `idempotency-store` →
`durable-queue`. It does durability and nothing else. `no_std + alloc`, no
dependencies (the fakes, feature `fake`, use `fault-plan`). Files, flash or RAM
are reached through the `LogMedium` trait.

## Usage

```rust
use record_log::{Entry, Geometry, Log, LogLimits, MemoryMedium};

let geometry = Geometry { segments: 4, segment_bytes: 256, erased: 0xFF, write_unit: 1 };
let limits = LogLimits { max_record: 64, reserve_segments: 1 };
let mut medium = MemoryMedium::new(geometry);

let (mut log, _) = Log::open(&mut medium, limits, &mut |_, _| {}).unwrap();
log.append(b"record 7").unwrap(); // durable once this returns
drop(log);

let mut seen = Vec::new();
Log::open(&mut medium, limits, &mut |_, entry| {
    if let Entry::Record(bytes) = entry {
        seen.push(bytes.to_vec());
    }
})
.unwrap();
assert_eq!(seen, [b"record 7".to_vec()]);
```

When `append` answers `Full`, call `compact` with a `SnapshotSource` that yields
the live state. Choose `reserve_segments` at least as large as the number of
segments that state needs, **plus one** if compaction must still work after a
salvage.

`Tail::Torn` is repeated by every `open` until a record has been appended after
the discard, so a user that answers it with a hold cannot lose the warning to a
second crash (`tests/torn_warning.rs`). A compaction writes records too, so such
a user appends its hold before anything else.

## Salvage

`open_salvage` throws away whatever follows the first damage, any number of
records. It first writes a segment header flagged `SALVAGED`, and
`Recovery::salvaged` stays true, through crashes, later opens and compactions,
until the caller's next `append` is durable. A user that guards an irreversible
effect appends its hold first. `tests/salvage_hold.rs` crashes salvage at every
medium call and checks that no later open succeeds unmarked.

The mark is that header plus a seal record after it, so that one damaged byte
cannot make the header pass for an interrupted segment creation
(`tests/rot_and_numbers.rs`). Every segment header also carries the highest
sequence number issued, so acknowledged numbers are not issued twice. The one
exception: numbers given to `placed` by a compaction that did not complete may
recur if the log is opened again before any segment start or append (a clean
drop and reopen is enough).

Only `append`, `compact` and salvage's mark ever start a segment, so crashes do
not use up room (`tests/recovery_room.rs` crashes a full log three deep). A
salvage that erases something costs no segment net, otherwise one; a second such
salvage before any compaction may take the reserve.

The mark needs one erased segment, or one that salvage drops anyway and may
safely erase first (the remnant of a segment creation, or an unfinished
snapshot). Without one the answer is `Full` and nothing changes; DQ00 lists the
cases. Copy the segments to a medium with more of them (the count is not
stored) and salvage there.

## The store seam

A crate built on the log takes `RecordSource` / `RecordStore`, not `Log<M>`.
`LogSource { medium, limits }` is the ordinary one; `FaultyRecordStore` wraps
any of them and injects, per call: `Fail` (nothing happens), `LostReply`
(`append` or `compact` happens, then an error), `Damage` and `Omit` (records
come back changed or missing, breaking the contract on purpose).
`tests/store_seam.rs` injects each and reopens through a clean source.

## Properties

| ID | Property | Mutant it rejects |
|---|---|---|
| RL-P1 | every record whose `append` returned `Ok` is replayed after any crash | returns before `sync` |
| RL-P2 | replay is a prefix of what was appended, plus at most the one in flight | skips a bad record and continues |
| RL-P3 | no replayed record differs from an appended one | CRC not checked |
| RL-P4 | damage followed by valid records is `Corrupt`, not truncation | every bad record is a torn tail |
| RL-P5 | LSNs strictly increase across reopen and compaction | counter restarts |
| RL-P6 | after a crash in `compact` (also a process crash followed by a power cut), replay is the old or the new state | erases before `SNAP_END` |
| RL-P7 | reopening after reopening changes nothing, and appends still work | appends into a torn segment |
| RL-P8 | a failed `sync` poisons the log | carries on |
| RL-P9 | stale bytes from another generation never validate | generation left out of the CRC |

## Fault matrix

Every fault `FaultyMedium` can inject. All tests are in `tests/fault_matrix.rs`;
"at every call" means the fault is tried at each medium call of a run with
rollover and compaction. "Recovery" always asserts that every acknowledged
record is there, none twice, and that a new append is accepted and kept.

| Fault | Handling | Recovery | Test |
|---|---|---|---|
| crash before a call | `Medium(Crashed)`, log poisoned | reboot, reopen | `crash_before_a_call` |
| crash after a call | `Medium(Crashed)`, log poisoned | reboot, reopen; the record in flight may be present once | `crash_after_a_call` |
| torn append (several lengths) | `Medium(Crashed)` | `Tail::Torn` or `AbandonedSnapshot` | `torn_append` |
| unsynced tail lost | `Medium(Crashed)` | the unacknowledged record is absent | `lost_unsynced_tail` |
| sync error | `Medium(SyncFailed)`, then `Poisoned` | reopen, whether or not the bytes landed | `sync_error` |
| device full | `Medium(Full)`, then `Poisoned` | reopen | `medium_full` |
| read error | `Medium(ReadFailed)`; outside compaction the log stays usable | retry, or reopen | `read_error` |
| crash or torn write during salvage (every call) | the log stays `Corrupt`, or opens with `salvaged` | `open_salvage` again, then `append` | `salvage_hold.rs` |
| no erased segment for the salvage mark | `Full`, medium unchanged | copy to a larger medium | `salvage_without_room_for_the_mark_changes_nothing`, `rot_in_the_only_free_segment_needs_a_larger_medium` |
| bit flip at rest (every byte) | unchanged, `Torn` (only the last record written) or `Corrupt`/`Unformatted`; never a salvaged log read as clean | `open_salvage` keeps a prefix and reports the loss; `Unformatted` is never salvaged | `bit_flip`, `rot_and_numbers.rs` |
| process crash, then power cut (every pair of calls) | every kept segment is synced before any erase | reopen keeps what was acknowledged | `double_fault.rs` |
| bit flip under an open log | `read` answers `Corrupt` | `open_salvage` | `bit_flip_under_an_open_log` |
| second crash during recovery | `Medium(Crashed)` from `open` | reopen again | `crash_during_recovery` |
| repeated torn appends | `Full`, reserve intact | `compact` | `repeated_torn_appends_end_in_full_and_compaction_recovers` |

A bit flip is the one fault that can cost acknowledged data: never silently,
except in the very last record, which cannot be told from a torn write.

## Evidence

Nothing here is proved; recovery is `not-yet-provable` and rests on testing.

- RL-P1 to P9: `src/property_tests.rs` (E3, fixed seed, each with its mutant).
- RL-P1, P2, P6, P7: also exhaustive over every crash point, effect and several
  power-cut patterns, in four geometries.
- CRC table against the bitwise definition: exhaustive up to two bytes.
- E4 (`tests/fuzz_targets.rs`): arbitrary images and crash sequences, 1,000,000
  and 200,000 cases in the release run (a tenth in the debug run), with read and
  heap budgets per case.
- `tests/hostile.rs`: hand-encoded images (an independent encoder of the
  format), impossible geometries, exhausted counters.
- `tests/salvage_hold.rs`, `tests/torn_warning.rs`: the salvage mark and the
  torn-tail warning, under a fault at every medium call.
- Coverage of `src/` (`cargo llvm-cov --branch`, all tests): lines 97.8%,
  branches 91.9% (351/382) as `llvm-cov` counts them, short of the 95% bar
  (96.3%, 368/382, counting each source branch once across instantiations). No CRC miter
  or Warrant proof (DQ00 E5) exists: a labelled exemption.
- Owner-only file modes (DQ00) belong to a file adapter, `record-log-fs`, which
  does not exist yet. This crate has no file I/O and enforces no modes.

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
| 190 | Integer Overflow to Buffer Boundary | tested | on-medium lengths are compared in `u64` before use; extents use `checked_add`; sequence numbers and generations end in `Full`; `tests/hostile.rs`, `tests/fuzz_targets.rs`. No overflow proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | tested | one length-prefixed, checksummed format; the hostile test writes and reads it by hand |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | record and geometry limits bound every buffer; an absurd stored length is not allocated. `tests/hostile.rs`, `tests/fuzz_targets.rs` (allocation budget). No bounded-step proof: below the registry floor |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | open is linear in the medium (plus a sort of the segment headers) |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user in a process |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | **gap** | assumes one owner of the medium: a second writer between `open` and `append` is not detected. The medium implementation must hold exclusivity |
| 502 | Deserialization of Untrusted Data | tested | typed decoder; arbitrary media opened and salvaged under `catch_unwind` in `tests/fuzz_targets.rs`; every byte flip in `tests/fault_matrix.rs` |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | geometry, limits, positions and record sizes are refused when out of range: `tests/hostile.rs` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | `as` casts narrow only values already bounded by the segment size; no lint enforces it |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | positions are validated against the layout before reading; `tests/hostile.rs` (`positions_are_checked`), `tests/fuzz_targets.rs` |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` outside tests and fakes; `tests/fuzz_targets.rs` under `catch_unwind`. Allocation failure aborts |
| 252 | Unchecked return value | tested | every medium call's result is propagated; clippy `-D warnings`; a failed write poisons the log |
| 345 | Insufficient verification of data authenticity (storage, peer) | **gap** | CRC-32 (IEEE) detects accidents, not forgery: whoever can write the medium can write any history. Authentication belongs above or below this crate |
| 835 | Loop with unreachable exit | tested | scans advance by at least one write unit; compaction ends in `Full` if its source never stops |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

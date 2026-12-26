# idempotency-store

Make a retried request happen once. Spec:
[`IDM00-idempotency-store.md`](../../../specs/IDM00-idempotency-store.md).

## Where it sits

`record-log` → `idempotency-store` → `durable-queue`. `Table` is a pure state
machine (usable inside another record stream, as the queue does); `Store` adds
durability. `no_std + alloc`; the only dependency is `record-log`.

## Usage

```rust
use idempotency_store::{Begin, Fingerprint, Key, Note, Outcome, Retention, Store};
use record_log::{Geometry, LogLimits, MemoryMedium};

let geometry = Geometry { segments: 5, segment_bytes: 1024, erased: 0xFF, write_unit: 1 };
let limits = LogLimits { max_record: 512, reserve_segments: 2 };
let retention = Retention { max_entries: 4, max_completed: 2, max_age: None, min_age: None };
let mut medium = MemoryMedium::new(geometry);

let key = Key::new(b"request-1").unwrap();
let fp = Fingerprint([7; 32]);
let mut store = Store::open(&mut medium, limits, retention).unwrap();
assert_eq!(store.begin(&key, &fp, Note::empty()).unwrap(), Begin::Fresh);
let done = Outcome::new(b"ok").unwrap();
store.complete(&key, &fp, done.clone(), None).unwrap();
drop(store);

let mut store = Store::open(&mut medium, limits, retention).unwrap();
assert_eq!(store.begin(&key, &fp, Note::empty()).unwrap(), Begin::Replay(done));
```

(`MemoryMedium` needs `record-log`'s `fake` feature.)

**After a completed key expires, a repeat of it is a new request and happens
again.** Retention must be longer than the longest retry window.

## Commit records

`record-log` cannot tell rot in its last record from a torn write, so a new
entry is two records, the entry and then `Commit`, and `Fresh` (or `Ok` from a
first `complete`) is returned only after both. `open` commits an entry it finds
uncommitted before answering from it (`tests/commit_records.rs`).

## Lost records: the hold

After a torn or salvaged open, an absent key proves nothing. The store's first
append is a hold that records why; `begin` answers `Begin::Held` for every
absent key until a person releases every cause. `held()` reports the worst:

| Cause | Means | Released by |
|---|---|---|
| `HoldCause::Torn` | at most one record is gone, assuming only the last write is damaged (DQ00) | `clear_torn_hold()` |
| `HoldCause::Salvaged` | any number of records may be gone | `clear_salvage_hold()` |

Before `clear_torn_hold()`, check the effects' own records for every recent
request, not just one effect: one damaged region can cover the last entry and
its `Commit`, still read as `Torn`, and that key then answers `Fresh` again
(`tests/review_fixes.rs`).

The two are separate, so releasing a torn hold never releases a salvage hold.
Never call either from a retry loop. Any interrupted write costs a human
decision. Only `begin` answering `Fresh` permits an effect: `table()` is for
inspection, and a poisoned store refuses to show it.

| Answer | May the caller run the effect? |
|---|---|
| `Fresh` | yes, once |
| `InProgress` | no: in doubt, a person or the effect's own record decides |
| `Replay` | no: answer with the outcome |
| `Conflict` | no |
| `Held` | no |

## Retention and sizing

`max_completed` alone lets a burst push out a completion made a second ago,
whose retry would then run again. Set `min_age` to the longest retry window: no
younger completion is evicted, by count or age, and with no clock or no time on
an entry none is evicted at all. The table then answers `Full` instead, so size
`max_entries` for the peak: completions per second times `min_age`, plus the
requests in progress at once, with margin.

## Space

`open` requires `max_record >= 366`, `reserve_segments >= 1` and
`segments >= 2 * reserve_segments + 1`. A new entry is refused with `Full`
unless the worst-case snapshot fits in the reserve, so an accepted entry can
always be completed. One exception: after a `record-log` salvage that used a
reserve segment, compaction may answer `Full` and the store fails closed; copy
the log to a medium with more segments.

## Properties

| ID | Property | Mutant it rejects |
|---|---|---|
| ID-P1 | at most one `Fresh` per request until abandoned or expired | entry not recorded before `Fresh` |
| ID-P2 | a different fingerprint under a live key is `Conflict` | compares keys only |
| ID-P3 | entries in progress survive any expiry | age applies to in-progress |
| ID-P4 | replaying the ops reproduces the table | `apply` consults outside state |
| ID-P5 | `decode_op(encode_op(x)) == x`; every strict prefix is rejected | missing length check |
| ID-P6 | after a crash at any medium call, acknowledged changes are there | `sync` does nothing |
| ID-P7 | the limits are never exceeded | evicts an entry to admit another |
| ID-P8 | damage to the last record never costs an acknowledged key its entry | answers before the commit record |
| ID-P9 | after a salvage or torn tail no absent key is `Fresh` until a person clears the hold | ignores `salvaged` and `Torn` |

## Fault matrix

Every fault `FaultyMedium` can inject, tried at each medium call it applies to
(`tests/fault_matrix.rs`). "Recovery" asserts that every acknowledged change is
there, the interrupted one happened wholly or not at all, and the store takes
new requests.

| Fault | Handling | Recovery | Test |
|---|---|---|---|
| crash before a call | `Log(Medium(Crashed))`, store poisoned | reboot, reopen | `crash_before_a_call` |
| crash after a call | same | reopen; the change in flight may be present | `crash_after_a_call` |
| torn append | same | reopen | `torn_append` |
| unsynced tail lost | same | the unacknowledged change is absent | `lost_unsynced_tail` |
| sync error | `Log(Medium(SyncFailed))`, poisoned | reopen | `sync_error` |
| device full | `Log(Medium(Full))`, poisoned | reopen | `medium_full` |
| read error | `open` fails, nothing changed | reopen | `read_error` |
| second crash during recovery | `open` fails | reopen again | `second_crash_during_recovery` |
| bit flip at rest (every used byte) | the state without the last record and held, or `Corrupt` / `Unformatted` | `record-log` salvage | `bit_flip` |
| repeated torn appends | compaction inside the append | continues | `repeated_torn_appends_are_absorbed` |

Combined faults (`tests/never_fresh_twice.rs`): a process crash at every call,
a restart that still sees unsynced bytes, then a power cut or crash at every
call; and every byte rotted after recovery, salvaging when refused. No key is
ever answered `Fresh` twice. `tests/salvage_hold.rs` crashes the open that
takes the hold at every call.

### Faults at the store seam

`Store::open_on` takes any `RecordSource`; `tests/store_faults.rs` gives it
`FaultyRecordStore` and injects at every store call of its script.

| Fault | Calls | Answer while running | After reopen on a clean log |
|---|---|---|---|
| refused, each of the ten `LogError`s | replay, every append, compact | that error, then `Poisoned` | all acknowledged; the interrupted change wholly or not at all |
| lost reply, each `LogError` but `Full` | every append, compact | that error, then `Poisoned` | same |
| one `Full` | every append | none: compacts and retries | all there |
| damaged or omitted record at replay | 10 records, 48 bytes | `BadRecord`/`Idem`, or a working table; no panic | (breaks the store contract: detection not promised) |

## Evidence

Nothing here is proved. The table is tested; the store is `not-yet-provable`.

- ID-P1 to P9: `src/property_tests.rs` (E3, fixed seed, each with its mutant).
- ID-P6: exhaustive over every medium call index, effect and four power-cut
  patterns, plus random scripts.
- The table against a reference model: exhaustive over all sequences of four
  ops on two keys, two fingerprints and two outcomes.
- Coverage (`cargo +nightly llvm-cov --branch -p idempotency-store`, all
  tests): lines 97.35% (with `--release`) and 98.18% (debug); branches 88.39%
  (99/112) in both as `llvm-cov` counts them, 93.8%
  (105/112) counting each source branch once across instantiations. Both are
  short of IDM00's 95%. Six of the seven uncovered arms are reached only with a
  test-only mutant switch off or cannot be reached given the check before them;
  the seventh is an arm of an or-pattern. A labelled exemption.
- E4 (`tests/fuzz_targets.rs`): `decode_op` 1,000,000 and `Store::open` 200,000
  cases in the release run (a tenth in debug), with a heap budget per case.
- `tests/hostile.rs`: maximum lengths, zero limits, `u64::MAX` times, bad
  records, impossible configurations, a store filled to refusal.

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
| 190 | Integer Overflow to Buffer Boundary | tested | encoded lengths are bounded by the `Key`, `Note` and `Outcome` types; space arithmetic saturates or is bounded by the geometry; `tests/hostile.rs`. No overflow proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | tested | canonical op encoding: `decode(encode(op))` and canonical form in `property_tests.rs` |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | entries, completed entries, key, note and outcome sizes are capped; room is checked before an entry is accepted. `tests/hostile.rs`, `tests/fuzz_targets.rs` (allocation budget). No bounded-step proof: below the registry floor |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | `BTreeMap` indexes; no hashing of caller keys |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user in a process |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | **gap** | inherits record-log's single-owner assumption for the medium |
| 502 | Deserialization of Untrusted Data | tested | typed op decoder, fuzzed; `tests/fuzz_targets.rs` opens arbitrary media |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | keys, limits and retention are refused when out of range: `tests/hostile.rs` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | `as` casts follow the type limits; no lint enforces it |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | the decoder reads through length checks; `tests/fuzz_targets.rs` |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` outside tests; `tests/fuzz_targets.rs` under `catch_unwind`, `tests/store_faults.rs`. Allocation failure aborts |
| 252 | Unchecked return value | tested | every store error is returned and poisons; `tests/store_faults.rs` injects at every call |
| 345 | Insufficient verification of data authenticity (storage, peer) | **gap** | stored records are checksummed, not authenticated |
| 835 | Loop with unreachable exit | tested | loops run over capped collections |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

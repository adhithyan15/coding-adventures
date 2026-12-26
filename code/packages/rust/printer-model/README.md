# printer-model

What every printer looks like from above. Specs:
[`PRN02-printer-model.md`](../../../specs/PRN02-printer-model.md),
[`DIO09-compact-status-bitsets.md`](../../../specs/DIO09-compact-status-bitsets.md).

## Where it sits

```text
 queue, pool, API ──▶ printer-model ◀── dialects and drivers
                           └──▶ print-media
```

`no_std + alloc`, no capabilities.

**This is the first slice.** Status, identifiers, the ticket and the compact
frame are here. Capabilities, job data and the `PrintDevice` seam wait for
`print-raster`, `device-link` and `device-identity`.

## Usage

```rust
use printer_model::compact::{printer, printer_word, Entry, Frame, Observed};
use printer_model::{DeviceState, LabelId, PrinterStatus, Reason, ReasonKind, Severity};

let mut status = PrinterStatus { state: DeviceState::Idle, ..PrinterStatus::default() };
status.reasons.insert(Reason { kind: ReasonKind::CoverOpen, severity: Severity::Error });
let word = printer_word(&Observed { connected: true, status: Some(&status), ..Observed::default() });
assert_eq!(word, printer::CONNECTED | printer::COVER_OPEN);

let mut bytes = Vec::new();
Frame::full(0, &[Entry { slot: 1, word, age: 0 }]).unwrap().encode(&mut bytes);
assert_eq!(bytes.len(), 12);

assert_eq!(LabelId(42).to_text().as_str(), "J000000000001A");
```

## Properties

Evidence labels: **sampled** = seeded random cases; **exhaustive** = every case
of the stated finite domain; **not proved** = none of these is a formal proof.
The specification's proof candidates are `not-yet-provable`.

| ID | Property | Mutant | Evidence |
|---|---|---|---|
| PM-P1 | a valid ticket survives encode and decode | `sides` and `orientation` swapped | sampled; exhaustive over one-byte changes of two tickets |
| PM-P2 | decoding any bytes allocates at most 4 KiB | trusts a count | sampled |
| PM-P3 | the worst severity per kind is kept and overflow reported | last severity wins | sampled |
| PM-P4 | replaying `diff_status` rebuilds the status | no `ReasonCleared` | sampled |
| PM-P7 | label text is one-to-one; a changed character never names the same job | accepts lower case | sampled |
| PM-P9 | a full frame plus changes reproduces the sender's words | delta drops the system word | sampled |
| PM-P10 | a delta lists exactly the changed words | an age change counts | sampled |
| PM-P11 | `READY` never beside a fault, `STALE` or `PRINTING` | stale may be ready | sampled |
| PM-P12 | an error never vanishes from the word | unmapped reasons dropped | sampled; exhaustive over kind and severity |
| PM-P13 | reserved bits are ignored on input | kept | sampled |

PM-P5 and PM-P8 belong to the part not built yet.

## Faults

This slice calls no collaborator (its one dependency, `print-media`, is plain
values and pure functions) and so has no fake; the `ScriptedDevice` of the
specification comes with the seam. What can be wrong is the input:

| Fault | Answer | Recovery |
|---|---|---|
| truncated, over-long or unknown-version ticket or frame | typed error, nothing read | decoding is stateless |
| lost delta frame | receiver keeps the old words | next full frame replaces them |
| delta for an unknown slot | ignored | next full frame |
| status never read or stale | `STALE`, never `READY` | a fresh status clears it |
| every printer reason | its bit, or `OTHER_FAULT` | bit clears when the reason does |

Fuzzing: ticket, label and frame decoders, 200,000 cases each in release.

## The device seam (slice 2)

`PrintDevice`, `DeviceJob`, outcomes, capabilities and `DriverFactory` are the
contract between whoever owns a job and a driver. Feature `testing` has
`ScriptedDevice` (every outcome, never-finishing, status and reconcile answers,
the in-doubt latch) and `ScriptedJob` (pages that fail to open, fail or end
mid-page, or change shape). `merge`, `DeviceKey` and the timed `PrintEvent`
types are not built yet.

| ID | Property | Mutant it rejects | Evidence |
|---|---|---|---|
| PM-P8 | `from_mime(f.mime()) == Some(f)` | two formats share a string | tested (E3) |

Job-source faults (`tests/seam.rs`, `job_fault_matrix`): open fails, row source
fails, ends early, spec changes; each is a typed error to the consumer, and the
next opening is whole again. The seam adds no parser of untrusted bytes, so
the matrix below is unchanged by it.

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
| 190 | Integer Overflow to Buffer Boundary | tested | label text is range-checked before shifting; lengths written as `u8` are bounded by constructors and limits; ages saturate; `tests/hostile.rs`, `tests/fuzz_targets.rs`. No overflow proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | tested | ticket and frame encoders are canonical: round-trip properties; an invalid ticket encodes to bytes `decode` refuses |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | at most 16 reasons, 16 vendor options, 8 printers per frame; counts are checked before any allocation. `tests/hostile.rs`, `tests/fuzz_targets.rs` (allocation budget). No bounded-step proof: below the registry floor |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | linear or quadratic over lists of at most 16 |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | values only; no shared state |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | values only; no outside state |
| 502 | Deserialization of Untrusted Data | tested | ticket, label-id and frame decoders are typed and canonical; every truncation and byte change in `tests/hostile.rs`; 200,000 inputs each in `tests/fuzz_targets.rs` |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | every decoder and constructor refuses out-of-range input: `tests/hostile.rs`, mutants in `property_tests.rs` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | `as u8` only on values bounded above; `JobTicket` fields are public, and an invalid one is refused on decode, not on encode. No lint enforces it |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | decoders read through length-checked readers; slot numbers are `u8` into a 256-entry table; `tests/fuzz_targets.rs` |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` outside tests; all decoders fuzzed under `catch_unwind` |
| 252 | Unchecked return value | tested | decoders and builders return `Result`; clippy `-D warnings` |
| 345 | Insufficient verification of data authenticity (storage, peer) | **gap** | a ticket or frame carries no authentication; the sealed channel (DIO08) and the signed store must supply it |
| 835 | Loop with unreachable exit | tested | every loop consumes input or walks a bounded list |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

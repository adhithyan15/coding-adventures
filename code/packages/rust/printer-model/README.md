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

It holds the status, identifiers, the job ticket, the compact frame, the
capabilities and their layering, the `PrintDevice` and `DeviceJob` seam, the
driver factory contract and the names of the published events. Feature
`testing` adds the fakes.

Not here: the DIO09 **system word** has its bits and no derivation. Its facts
(journal, disk, clock, budget, queue) belong to the application.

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
| PM-P4 | replaying `diff_status` with `PrinterStatus::apply` rebuilds the status, overflow flag included | no `ReasonCleared`; no overflow change | sampled |
| PM-P5 | `merge` never adds an input form, medium or feature; `loaded` follows the latest source | a report adds inputs; the fixed table overrides live media | sampled |
| PM-P7 | label text is one-to-one; a changed character never names the same job | accepts lower case | sampled |
| PM-P9 | a full frame plus changes reproduces the sender's words | delta drops the system word | sampled |
| PM-P10 | a delta lists exactly the changed words | an age change counts | sampled |
| PM-P11 | `READY` never beside a fault, `STALE` or `PRINTING` | stale may be ready | sampled |
| PM-P12 | an error, or a stop, never vanishes from the word | unmapped reasons dropped; a stop without a reason is silent | sampled; exhaustive over kind and severity |
| PM-P13 | reserved bits are ignored on input | kept | sampled |
| PM-P14 | `resolve` returns only valid entries, of the loaded medium's kind of length | matches the width only; skips `validate` | sampled |
| PM-P15 | only a valid medium that is supported, or inside the custom range, is printable | skips `validate` | sampled |

PM-P8 is in `tests/seam.rs` with the other seam properties (below). The
defects are in `src/flaws.rs`, compiled for unit tests only;
`tests/no_test_hooks.rs` fails on any way to switch one on in another build.

## Capabilities

```text
 fixed (model table) ─▶ narrowed by discovered ─▶ narrowed by live
```

Reports only take away (inputs, media, features); a report listing its
supported media also ends the custom range. The loaded medium follows the
latest source that says anything, and one that breaks a media rule reads as
unknown. A driver whose table knows nothing puts what it discovered into the
`fixed` argument itself.

Device events carry no link epoch: a consumer cannot tell from the event
alone which connection it came from. Ordering and replay across connections
belong to the sealed channel (DIO08).

## The device seam

`PrintDevice`, `DeviceJob`, outcomes, capabilities and `DriverFactory` are the
contract between whoever owns a job and a driver.

| ID | Property | Mutant it rejects | Evidence |
|---|---|---|---|
| PM-P8 | `from_mime(f.mime()) == Some(f)` for every format `from_mime` returns | two formats share a string | sampled |

`Other` holding one of the seven named MIME strings can be built by hand; its
string reads back as the named format.

## Faults

The crate calls collaborators only through the seam. The fakes are
`ScriptedDevice` (every outcome, never finishing, status, reconcile and cancel
answers, the in-doubt latch, pages pulled from the job) and `ScriptedJob`.

| Fault | Answer | Recovery |
|---|---|---|
| truncated, over-long or unknown-version ticket or frame | typed error, nothing read | decoding is stateless |
| lost delta frame | receiver keeps the old words | next full frame replaces them |
| delta for an unknown slot | ignored | next full frame |
| status never read, stale or query failed | `STALE`, never `READY` | a fresh status clears it |
| every printer reason | its bit, or `OTHER_FAULT` | bit clears when the reason does |
| every job outcome | reported once, then `Idle` | next job starts |
| in-doubt outcome | `start` refuses | after `acknowledge_in_doubt` |
| status, reconcile or cancel error | the typed error | the next call |
| page will not open | `JobSource` failure in a first step with no page done, else in doubt | acknowledge, then the next job |
| cancel after a step | `Failed(Cancelled)` with `effect_started`, device latched | after `acknowledge_in_doubt` |
| `reconcile` answers in doubt | device latched | after `acknowledge_in_doubt` |
| printer stopped, no reason | `OTHER_FAULT` | clears with the state |
| page row source fails, ends early or changes shape | typed error to the consumer | next opening is whole |
| hostile capability report | things are only taken away | the next report is read against the fixed table |

Fuzzing: ticket, label, frame and seam text constructors, 200,000 cases each
in release (20,000 in debug).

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
| 362 | Concurrent Execution Race Condition | excluded | values only; no shared state (the fakes are single-owner) |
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

# print-session

Drives one job through a printer dialect and a device link and says only what
is known: `Printed`, `Sent`, `Failed` or `InDoubt`. Spec:
[`PRN05`](../../../specs/PRN05-print-session.md) (see "As built").

## Where it sits

Layer L4: `StreamDialect` + `ByteLink` + validator = `PrintDevice`
(`printer-model`). Link, clock, pacer, dialect and validator are injected.
`no_std + alloc`.

The logic does no I/O (spec PRN32 section 6). Two forms of one machine:

| Form | For | Effects |
|---|---|---|
| `Session` | a host that may block | performed on a `ByteLink` |
| `SessionMachine` | a host that may not, or one using `host-ports` | `PortRequest` `Write` and `Read`, timers, `Command`s in, `Event`s out |

## Usage

```rust,ignore
let mut session = Session::new(
    Ql800::new(ModelLimits::QL_800), link, identity, clock, pacer,
    QlGate { model: ModelLimits::QL_800 }, SessionConfig::default(),
)?;
session.start(&mut job, &JobTicket::default(), Wait::NoWait)?; // no job byte yet
let outcome = loop {
    if let Step::Finished(outcome) = session.step(&mut job, Wait::NoWait) {
        break outcome;
    }
};
```

(The example needs a link and a job; `tests/protocol.rs` runs the real thing
against a scripted QL-800.)

The engine is driven by two languages in tests: the QL and `ToyDialect`
(PRN03). Two of its rules come from the QL and apply to all: a printer heard
printing and not heard to stop is not written to, and `Hold` ends the job in
doubt because waiting for it to clear is not built (PRN05, "Divergence").

## Rules it keeps

No job byte before preflight passes; each byte written at most once; after the
first write an unreported failure is `InDoubt`; after `InDoubt`, or a failure
the printer reported after a byte had gone, neither `start` nor `status` does
any I/O until `acknowledge_in_doubt`; a printer heard printing and not heard to
stop is only listened to; a disconnect is never resumed. A caller treats
`Failed` with `effect_started` as in doubt.

## When an effect lapses

Every `PortRequest` has a deadline, and a driver reports one that passed, or
whose result was lost, to the machine. Nothing is asked for again. While a job
runs, any such report ends it `InDoubt` and latched; a step that unwound or was
cancelled, or a command that was lost, latches even with no job. The one thing
that is not a lapse is a read that came back at its deadline empty: a waiting
link does that. A host should give a link less time than the effect's
deadline, or a reply arriving at the last moment costs a person's look.

A `SessionMachine` host that runs `host_ports::effect::run_blocking` against a
clock that has stopped may see `OutOfSteps` after the answer was delivered: the
answer, not that return value, says the command is done.

## Not built, and fail closed

Waiting out a `Hold`, inferring completion from idleness, polling a busy
printer and streaming pages are not built (PRN05, "Divergence"). A held job is
`InDoubt` at once; idleness is at best `Sent`; no query is written during a
job; each reported page is awaited.

## Keep the latch across restarts

The latch is held in memory. A caller saves that a job is running before the
first `step`, clears it on `Printed`, `Sent` or a clean failure, and after a
restart with it still set opens the printer with `Session::new_in_doubt` (or
`SessionCore::assume_in_doubt`): nothing is sent until a person has looked.

## Behaviour decisions

The timing and tolerance rules below are chosen and each has a test (spec
PRN32 section 11.1). "Preset" is `SessionConfig::brother_ql()`; the default
keeps one 5 s status query and cooling extensions.

| Behaviour | Kept | Test |
|---|---|---|
| Drain before status | until 100 ms quiet, at most 1 s | `kept::drain_hears_a_printing_printer_and_writes_nothing` |
| Status query | preset: 3 attempts of 1 s | `kept::brother_ql_asks_three_times_and_the_default_once` |
| Stale "completed" | counts only after "printing"; dialect says so | `kept::the_ql_dialect_wants_printing_before_completed` |
| Job time limit | 30 s + 10 s per further page from the first byte; a caller's earlier limit wins | `kept::the_whole_job_has_a_limit_and_an_earlier_one_of_the_callers_wins`, `kept::each_further_page_adds_to_the_job_limit` |
| Cooling extension | kept; off in the preset | `kept::cooling_extensions_are_on_by_default_and_off_for_brother_ql` |
| Tail after the last page | 500 ms, forgiving | `kept::a_missing_ready_after_the_last_page_costs_only_the_tail` |
| Read errors | the 5th failed read in a row ends the wait; a disconnect at once | `kept::four_failed_reads_in_a_row_are_tolerated_and_five_are_not` |
| Damaged replies | a cut-off reply is dropped and junk skipped; junk and no report is `BadStatus` | `tests/protocol.rs` |
| Bytes accepted, no report possible | `Sent` | `protocol::a_write_only_link_can_only_say_sent` |
| Dry run and per-chunk validator | kept | `protocol::encoder_faults_are_caught` |
| May still be printing | one rule: listen only until heard to stop | `kept::may_be_printing_carries_over` |
| Printer identity | `device-link`'s `BoundConnector` | `device-link` `tests/bound.rs` |
| Dialect | generic | `protocol::encoder_faults_are_caught` (a wrapping dialect) |

Deliberately strict: a duplicated "completed" is `InDoubt`; each page waits for
its report before the next is sent; a reported error mid-job latches.

## Properties

PS-P1 to PS-P31 are listed in PRN05. Each is checked by random cases in
`src/property_tests.rs` and each is falsified by switching on one `cfg(test)`
defect (`src/flaws.rs`) that no feature or dependent build can reach
(`tests/no_test_hooks.rs`). Nothing is proved.

## Fault matrix

Each fault is injected, ends in the stated outcome, and is followed by a
successful print on a new link and session.

| Where | Injected | Outcome | Test |
|---|---|---|---|
| every write and read call of a 2-page job | timeout, partial, disconnect (0 and 5000 bytes), busy, OS error, slow (past and within deadline), zero length, 1-byte reads | `Printed`, `InDoubt`, clean `Failed` or refused start; never a byte twice | `tests/faults.rs` |
| status query | silent, garbage, power off | `Unreachable`, no job byte | `tests/protocol.rs` |
| status query | cover open, no media, wrong tape | `NotReady` / `WrongMedia`, then ready | `tests/protocol.rs` |
| status query | another model's reply | `WrongModel`, no job byte | `tests/device_faults.rs`, `tests/model.rs` |
| either printer language | cover open, media out, cable pulled mid-job, no reply, garbage | typed outcome, nothing reprinted without a new `start` | `tests/device_faults.rs` |
| page report | cooling; lost "receiving" after the last page | `Printed` | `tests/protocol.rs` |
| page report | lost or no completion | `InDoubt(NoCompletion)` | `tests/protocol.rs` |
| page report | duplicate completion, garbage and no report | `InDoubt(BadStatus)` | `tests/protocol.rs` |
| the machine's host | stray or wrong-kind results, early timers, a command while busy | ignored, refused, or in doubt | `tests/machine.rs` |
| page report | error bits | `Failed(ReportedByDevice)` | `tests/protocol.rs` |
| page report | turned off, silent disconnect | `InDoubt` | `tests/protocol.rs` |
| connection | disconnect mid-job, re-enumeration with a new epoch | `InDoubt`, latch, new session prints | `tests/protocol.rs` |
| job source, at each opening | open fails, row fails, ends early, shape changes | `JobSource` before the line, `InDoubt` after | `tests/protocol.rs` |
| encoder, at each call | error, changed page, flipped bit, dropped byte | refused at the dry run; else stopped at the gate | `tests/protocol.rs` |
| the writing pass only | encoder empty, overlong or source failure; gate refuses a chunk, the end, or a validator; miscounts | stopped before the byte, or `InDoubt(Encoder)` at the end | `tests/edges.rs` |
| the dialect | oversized query, replies never consumed, an error only in the status | refused at preflight, or `Failed` | `tests/edges.rs` |
| the driver | each lapse of each job effect, a torn or unwound step | `InDoubt`, latched | `src/property_tests.rs` |
| everything at once | 2,000 seeded runs, random link and printer faults | invariants SIM-1..7 | `tests/sim.rs` |

Not injected: `close` and connect faults (covered in `device-link`).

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
| 190 | Integer Overflow to Buffer Boundary | tested | reply buffer, chunk count and page count are bounded before arithmetic; counters saturate. No proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | no output in any language is produced |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | one chunk and at most 4 KiB of reply held; 256 signals; polls, extensions, chunks and pages bounded; fuzz allocation budget |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | every operation is linear in its input |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user at a time |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | **gap** | the printer is asked how it is and then written to: a cover opened or a roll swapped in between is only seen if the printer reports it |
| 502 | Deserialization of Untrusted Data | tested | reply bytes go to the dialect parser; 10,000 cases of arbitrary replies each for the QL and five status models in `tests/fuzz_targets.rs` |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | ticket, media, page count and every page shape are checked before the first byte |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | `as` casts only widen |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | lengths from the link and encoder are clamped or checked with `get`; fuzz |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` in `src/`; fuzz and 2,000-run simulation. Slice indexing is used and is not proved in bounds |
| 252 | Unchecked return value | tested | every link, encoder, validator and job result is matched; clippy `-D warnings` |
| 345 | Insufficient verification of data authenticity (storage, peer) | **gap** | replies are believed: a hostile or swapped printer can report `Printed` without printing, or print and report an error to provoke a manual reprint |
| 835 | Loop with unreachable exit | tested | every wait is bounded by polls and a deadline (PS-P6) |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

## Tests

`tests/protocol.rs`, `tests/faults.rs`, `tests/device_faults.rs`,
`tests/hostile.rs`, `tests/edges.rs`, `tests/model.rs` (against a reference
model over the toy printer), `tests/differential.rs` (beside a second
implementation of the protocol), `tests/sim.rs`, `tests/fuzz_targets.rs`,
`tests/kept.rs`, `tests/machine.rs`, `tests/review.rs`, `tests/sweep.rs`, `tests/no_test_hooks.rs` and
`src/property_tests.rs`. Never yet run against a real printer.

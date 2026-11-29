# HOS05 — GM-NAA I/O batch monitor model

## Status and provenance

This contract defines a small, source-grounded teaching model named
`gm-naa-io-batch-monitor-v1`. It is not an emulator or a recovered
implementation. Robert L. Patrick's retrospective identifies GM-NAA I/O as a
tape-based IBM 704 system with Input Translation, Compute, and Output
Translation phases. Card decks carried job identification, accounting,
control cards, programs, and data. Patrick describes the GM variant's
core-map-based selective dump after a failed program, followed by continuing
to the next job. The published account does not specify a complete card
grammar, the binary formats, or a portable transition-level trace; the
fixture therefore makes its own model choices explicit.

Sources:

- Robert L. Patrick, “General Motors/North American Monitor for the IBM 704
  Computer,” RAND Paper P-7316 (1987), especially the description of the
  three phases and GM monitor in the body of the paper:
  <https://www.rand.org/pubs/papers/P7316.html> and its public PDF:
  <https://www.rand.org/content/dam/rand/pubs/papers/2008/P7316.pdf>.
- Robert L. Patrick, “Operating Systems at Conception,” Computer History
  Museum Software Preservation Group, “Concept” and “Features” sections:
  <https://softwarepreservation.computerhistory.org/os/gm.html>.

Patrick's accounts are first-person recollections published in 1987 and 2008,
not a contemporaneous programming manual. The sources support the broad batch
phases, deck contents, accounting, and GM-variant failure-dump/continue
behavior. They do not establish the exact event names, card columns, per-card
parsing, machine timing, or the order of every accounting and diagnostic
operation below. Those details are normative only for this portable teaching
model.

## Boundary

The profile runs inside the HOS03 deterministic event machine. The generic
machine owns logical ticks, stimulus queues, bounded JSON, history, snapshots,
and replay. This profile owns one finite batch's phase and ordered job
outcomes. It does not run IBM 704 instructions, read real card images, emulate
tape or printer hardware, model the historical time-of-day accounting clock,
or access the host. A result stimulus supplies a job's outcome; it is not
computed by a guest program. “Serial” here means ordered batch processing,
not a serial-terminal interface: Patrick's account says the 704 had no
attached terminal hardware.

The model uses `clock.tick` as a logical transition. It does not map ticks to
historical time, throughput, or CPU cycles. `memory.dump-marked` is a marker
that a selective core-map dump is represented in this model; it contains no
memory bytes and performs no I/O.

HOS03's initial batch profile is explicitly synthetic: it accepts jobs into a
FIFO and services one job over configured ticks. HOS05 models batch-wide
translation phases and an ordered compute pass, so its state and vocabulary
are separate. HOS03's second profile is a modern protected message-passing
scheduler; it is not a historical batch monitor.

## Input and state

The profile identifier is `gm-naa-io-batch-monitor-v1`. Its initial state is:

```json
{
  "phase": "idle",
  "batchId": null,
  "jobs": [],
  "nextJobIndex": 0,
  "binaryRecords": [],
  "decimalRecords": []
}
```

There is at most one batch. A `batch.submit` stimulus carries a nonempty
`batchId` and an ordered, nonempty `jobs` array (at most 16 jobs). Each job has
a unique nonempty `jobId`, an opaque `accountingTag`, `coreMapDeclared: true`,
and a nonempty ordered `deckItems` array of `{ "kind": ... }` records. Item
kinds are `accounting`, `control`, `program`, or `data`. These are labels for
the source-described deck categories, not an asserted physical card format or
column layout. The declared core map is a fixture precondition for representing
the documented GM failure-dump path; the model does not represent its layout.

The profile copies the ordered job descriptions into state, adding
`"result": null` to each. It accepts a submission only in `idle`; otherwise
it emits `batch.rejected` with reason `batch-already-started` and leaves the
profile state unchanged. In `idle`, malformed input is rejected in this
order: invalid batch/job envelope (`malformed-batch`), empty or over-limit job
list (`invalid-job-count`), duplicate job ID (`duplicate-job-id`), missing or
false core-map declaration (`core-map-required`), then invalid deck-item
shape/kind (`invalid-deck-items`). A rejection has data `{ "reason": ... }`.
`accountingTag` is an opaque model label; it is neither a source-defined
accounting record format nor a computed amount.

## Transitions

Each stimulus, including a rejected one, is one HOS03 transition. A profile
rejection leaves the profile state unchanged, but the machine still consumes
the stimulus, advances its logical tick, and records the rejection effect.
State and effects are bounded by HOS03's JSON limits, and the machine commits
the candidate together with the tick and history only after validation.

1. `batch.submit` in `idle` stores the ordered jobs and enters
   `input-translation`. It emits `batch.accepted` with the batch ID and job
   count.
2. `clock.tick` in `input-translation` represents translating the whole batch
   before compute. It enters `compute` and emits `batch.input-translated`.
3. In `compute`, `job.result` must name the job at `nextJobIndex` and have
   outcome `success` or `failure`. It records that result and one binary output
   marker in job order: success appends `program-output-marker`, failure
   appends `selective-core-map-dump-marker`. A successful result emits
   `job.completed` then `job.accounted`. A failure emits `job.failed`, then
   `memory.dump-marked` with marker kind `selective-core-map`, then
   `job.accounted`. If another job remains, it then emits
   `monitor.continued` naming that next job. This fixed effect order is a
   fixture convention; the historical account does not document that precise
   ordering. The result is supplied as a stimulus rather than executed.
4. After the final result, the phase becomes `output-translation`. A
   `clock.tick` converts all binary markers into decimal-output markers in
   original job order, enters `complete`, and emits one
   `batch.output-translated` effect containing those markers. Each output
   marker retains its job and marker kind and adds `format: "decimal"`; it is
   not converted card contents or printed text.

A `job.result` outside `compute` is rejected first with reason
`phase-not-compute`. In `compute`, malformed shape is rejected as
`malformed-result`, a job ID other than the next ordered job as
`job-id-not-next`, and an outcome outside `success|failure` as
`invalid-outcome`. Each emits `job.result.rejected` with
`{ "jobId": ..., "reason": ... }` and changes no profile state. A `clock.tick` outside
`input-translation` or `output-translation` emits `stimulus.ignored` with
reason `phase-does-not-advance`. Other stimulus kinds emit
`stimulus.ignored` with reason `unsupported-by-profile`. These are successful
profile transitions that record rejection/ignore effects; they are distinct
from a machine-level failure. The specific rejection reasons and event names
are this model's contract, not historical monitor messages.

The batch cannot be resubmitted after leaving `idle`; `complete` is terminal
for this profile instance. No pause, restart, priority, time estimate, device
assignment, or operator command is modeled.

## Fixture contract

`fixtures/gmnaa-batch-monitor-v1/batches.json` is the canonical, data-only
trace for this contract. It contains one two-job deck: the first job fails
after declaring a core map, producing a dump marker before continuation; the
second succeeds; output translation occurs after both compute results. A
rejection case proves that an out-of-phase result leaves profile state
unchanged. The fixture captures the HOS03 machine snapshot after the failure
and resumes the queued suffix from that real snapshot, then compares it with a
direct run. Expected state and effects are hand-derived from this document,
not captured from an implementation.

The fixture is a small semantic model of documented GM-NAA concepts. It is
not a historical job deck, source program, binary card image, or exact trace
from an IBM 704 installation.

For the `failure-dump-continue` case, an external consumer must inject all six
declared stimuli into the HOS03 machine, in fixture order, before executing
step 1. The checkpoint is taken immediately after step 4. At that point the
machine snapshot must still contain the two already-queued stimuli for steps 5
and 6. Restore that snapshot and continue by consuming those pending stimuli;
do not inject them again. Compare this continuation with the direct run that
also consumes the original queue. This makes the checkpoint test cover queue
preservation as well as profile state restoration.

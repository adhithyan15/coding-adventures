# GM-NAA I/O batch-monitor model fixture v1

This fixture is the portable trace for
[HOS05](../../HOS05-gmnaa-batch-monitor.md), profile
`gm-naa-io-batch-monitor-v1`.

## Provenance and limits

The fixture encodes a teaching model derived from Robert L. Patrick's
first-person accounts, not a recovered IBM 704 deck or historical execution
trace. Patrick describes a tape-based Input Translation, Compute, and Output
Translation flow; card decks carrying job identifiers, accounting, control
cards, programs, and data; and the GM variant's selective core-map dump after
a failure followed by continuation to the next job. See Patrick, [RAND
P-7316](https://www.rand.org/pubs/papers/P7316.html), and the [Computer
History Museum Software Preservation Group account](https://softwarepreservation.computerhistory.org/os/gm.html).

The fixture's `job.result` stimuli are declared outcomes supplied to the
model. They do not represent executed instructions. `memory.dump-marked` is a
marker only: it does not contain memory or perform host output. Event names,
logical ticks, effect order, and the compact `deckItems` labels are fixture
contract choices; they are not historical card syntax or measured timing.

`batches.json` is 16,044 bytes and has SHA-256
`8d4609502d28706f6476d9bfb3dc9942d55d7e57bfe9fd6dd67867f19e7f92b4`.
The digest includes its final newline.

## Contents

- One ordered two-job batch: first job failure and selective-dump marker,
  then continuation to a successful second job, followed by output translation.
- One out-of-phase result rejection with unchanged profile state.
- Complete expected profile state and ordered effects after each transition.
- A genuine machine snapshot checkpoint after the first job fails, followed
  by restore-and-continue of the queued suffix and comparison with direct run.

External consumers must enqueue all six stimuli for the case before step 1.
Capture the machine snapshot immediately after step 4; it must retain exactly
the two stimuli for steps 5 and 6. Restore and continue by consuming that
pending queue without reinjecting either stimulus, then compare with the
direct run over the same queue.

The schema permits only the fixture envelope and its bounded event/state
shapes. Schema validation alone is not conformance; expected state and effects,
tick indexes, checkpoint, and final output order must also be checked.

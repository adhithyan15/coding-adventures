# Medical reader training loop

Publish the complete bounded update/checkpoint/DEV-selection control flow used
to integrate standalone and pooled reader experiments. Numerical computation,
checkpoint persistence and DEV scoring are supplied narrow application services;
there is no native/backend discovery, installation, process launch or TEST API.

- An immutable bounded batch plan proves each row is covered, retains repeat
  draws, filters explicit trailing -1 padding before the numerical update and
  binds exact order, declared input hashes and evaluation configuration.
- A single session initializes or restores complete model, optimizer and RNG
  payloads. Resume verifies binding, payload hashes, update position and DEV
  history before touching numerical state. A malformed latest checkpoint fails;
  it never silently falls back. Numeric adapters independently verify tree/shape,
  optimizer count, runtime and data/source files.
- Every update checks a finite real loss. Checkpoints include full opaque state
  and all bounded DEV observations. Application persistence must durably publish
  only complete checkpoints; failure propagates with no automatic retry.
- Only complete-coverage checkpoints may be selected. DEV thresholds and named
  gates are frozen; every expected threshold and gate must be present exactly.
  Rank eligible candidates deterministically on DEV only, preserving earlier
  winner on ties. No eligible winner is an explicit rejection.
- In-memory application services prove uninterrupted and crash/resume parity,
  hostile/corrupt checkpoint rejection, missing-gate failure, padding exclusion
  and numeric failure propagation under site-free CI. A separate opt-in local
  JAX/AdamW qualification must verify actual numerical serialization/resume;
  fakes alone cannot establish neural correctness.

The library itself has no OS authority. A supplied journal/backend is an
explicit trusted application boundary, not a generated capability cage or proof
of disk confinement. File transactions, locks, hash-checked corpus adapters and
PoE per-note DEV metrics are integrated in a separate module: overall and
positive-only F1 plus four independent negative populations are mandatory;
final TEST, corpus and application persistence are separate integration slices. Active frozen
U1/BERT source epochs and models remain unchanged. No experiment launch or
promotion follows merely from passing these library tests.

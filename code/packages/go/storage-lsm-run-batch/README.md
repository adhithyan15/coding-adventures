# LSM Run Batch

`Execute` merges one caller-ordered contiguous batch of sealed immutable runs
into a fresh sealed run. It uses one detached head per input and the bounded
entry-source merge cursor; exact key ties keep the earliest input's bytes and
all distinct versions and tombstones survive. The caller owns pass scheduling,
RunStore serialization, and every input run.

The batch opens and primes every input before creating output. It requires
verified EOF from every source before sealing the output. If any source or
output step fails, it closes readers in input order, aborts the unsealed output
without a footer, and removes its exact ID only when RunStore reports a
`CreateCreated` attempt. A no-effect attempt consumes an ID without unlinking;
an unknown create outcome never authorizes unlink. Cleanup errors stay in the
receipt and do not replace the first operation error. Inputs are never removed.
If an input's `Store.OpenWithReceipt` fails after acquiring a handle and its
one close attempt is refused, the batch preserves that reader-close evidence
before sweeping readers opened earlier in the batch. It never retries the
failed admission handle's close.

A singleton input is materialized as a fresh run, including when that source is
empty. This keeps the batch result aligned with contiguous multi-pass schedules.
An empty input list is refused before I/O. Temporary memory is bounded by the
configured merge-head budget, one emitted entry, and the RunStore's configured
writer bounds.

The receipt distinguishes refusal before `Store.Begin`, a Begin refusal that
issued no ID, an issued create attempt, and a sealed output. Cleanup diagnostics
are emitted only for attempted cleanup; a `CleanupRemoveOutput` entry identifies
the exact authorized ID whose removal failed and can be retried by the caller.

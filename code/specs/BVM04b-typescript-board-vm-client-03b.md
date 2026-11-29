# BVM04b — TypeScript Board VM Client, Slice 03b

## Status

Planned follow-up; it defines no current implementation or public API. Begin
only after BVM04a's protocol/session slice and a Board VM server are integrated
and independently reviewed.

## Intended boundary

The next review may add protocol-level capability reporting, BVM02 module
validation and construction, bounded program upload, RUN/STOP/RESET requests,
and a small TypeScript facade. All new payloads must consume the shared BVM07
corpus. The client must reject modules or operations the board descriptor does
not support before transmitting them.

The follow-up design must specify upload chunk limits, retries and idempotency,
program-ID lifetime, run deadlines, response/status handling, cancellation,
and close cleanup. It must not introduce Rust subprocesses, shell execution,
implicit board discovery, unbounded buffers, or hidden retries. Any retry must
be safe for the named request and constrained by a caller-visible limit.

## Verification gate

03b requires its own specs-first review, deterministic vectors and malformed
payload matrices, localhost or in-memory server integration, source mutation
controls, source-scoped coverage above 80% with a 95% target, capability audit,
security review, and package build/test metadata. It is not part of BVM04a's
completion or evidence claims.

# mosaic-text-ingest

Turns run-time bytes into a bounded, tagged value (UI97 brick 6).

Contract: [`mosaic-text-ingest.warrant`](mosaic-text-ingest.warrant).
Implementation: [`code/packages/rust/mosaic-text-ingest`](../../../packages/rust/mosaic-text-ingest/README.md).

**Checked today:** the `v1` part of the file parses and type-checks (the
repository's Warrant sweep).
**Not checked:** the `--|` interface lines, which are proposed syntax (VER38
section 3), and the examples and claim against the crate. No evidence harness
is bound; the crate's own tests carry the evidence.

The `op` stand-in fixes the input cap at its default in its `rejects` row; the
crate takes it from the caller.

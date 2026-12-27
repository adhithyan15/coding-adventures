# NN Compact Probe Ring

## Purpose

Provide a small, host-independent Python library for tracking binary probe
outcomes over a fixed-size training window. Storage must remain bounded by a
caller-selected total byte budget regardless of model size or number of steps.
The ring records whether each probe succeeded and the step and identity of the
run/probe set; it never stores model weights, gradients, per-weight outcomes,
or a growing event history.

## Wire format and accounting

The format is versioned and canonical. A fixed-width header carries the format
version, total budget, run identity, probe-set identity, capacity, head, and
valid count. Outcomes occupy a packed bitmap. Step identifiers occupy fixed
width slots. Unused bitmap bits and padding are zero. Every owned byte of the
retained representation, including header, identities, bitmap, step slots, and
reserved serialization space, is charged against the hard total budget `B`.
Construction validates widths and computes capacity before allocating; it
rejects budgets too small for the header and one entry. Serialized length is
at most `B`, and the ring's retained byte payload is exactly `B` after
construction. Python object/interpreter overhead is reported separately and
must not be described as fitting within `B`. Export uses a caller-provided
buffer of at most `B`; callers own and account for that buffer separately.

Appending overwrites the oldest entry at capacity. Step IDs are unsigned,
fixed-width, strictly increasing within a run, and cannot wrap. A run or probe
set identity change requires an explicit reset; an entry with a mismatched
identity is rejected. Decode validates the version, exact length, budget and
capacity consistency, count/head bounds, identities, step ordering, and
canonical unused bits before accepting data. Truncated, overlong, malformed,
unsupported-version, and overflow inputs fail without partial state changes.

## Public API

The `coding-adventures-neural-probe-trace` distribution exposes
`ProbeRing`, an immutable snapshot/value type, and `decode` from
`neural_probe_trace`. `ProbeRing(budget_bytes, run_id, probe_set_id, *,
step_width=8)` creates the bounded ring. `append(step_id, success)` records one
outcome. `snapshot()` returns entries oldest-to-newest. `encode_into(buffer)`
writes the canonical representation into a writable caller buffer and returns
the number of bytes written. `decode(data)` returns a validated ring. Public
types document byte ownership, identity constraints, capacity, and memory
accounting.

## Boundaries and verification

The core is in-memory only and has no filesystem, environment, process, clock,
randomness, network, or stream dependency. `required_capabilities.json` is an
empty manifest. Normal model, optimizer, and checkpoint memory are separate
costs; the ring does not copy them. The Python package includes BUILD,
`pyproject.toml`, README, MIT license, and sharded changelog.

Tests compare an independent reference encoder/decoder, exercise seeded
round-trip properties and malformed-input controls, and cover empty/full,
multiple wraps, restart and identity handling, versioning, truncation, and
integer boundaries. Long-stream checks at 1,000, 100,000, and 1,000,000
appends verify fixed retained payload and bounded peak allocation while step
count grows. Coverage target is at least 95% lines and arcs, with no exclusions.
This package is not a VM observer; that belongs to a separate feature. It does
not change the NN59 bundle.

Warehouse-Branch: `codex/nn-probe-ring-2732b3c9-94e6928d-fbcb-430a-b02b-8751becfefaa`. Warehouse-Parent: `main@e389e2b79514d4fb9f850d19f7451648d900a7d3`.

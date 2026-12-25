# CI-S18: Mosaic crates run the Rust capability analyzer

Status: phase 1 (T3a, #22274). Mechanism: `code/scripts/mosaic_capability_policy.py`.
Data: `code/specs/data/mosaic-capability/allowlist.json`.

## Why

`ca-capability-analyzer-rs` (VER08a) failed on many Mosaic crates and no
workflow ran it, so nothing noticed. A manifest that could not even be loaded
(exit `2`) survived a whole pull request (#22274).

## The set of crates

1. **Seeds.** Every tracked `Cargo.toml` whose directory name or package name
   starts with `mos`. The broad prefix is deliberate: a new `mos…` crate is in
   the gate unless somebody writes it into `excluded`, with a reason. Today the
   exclusions are the MOS-transistor and MOS 6502 hardware crates, which share
   the letters and nothing else.
2. **Closure.** Every in-repository `path` dependency of a seed, transitively:
   normal, build and per-target tables, optional ones included. Dev-dependencies
   are left out, because they are not shipped. A crate reached this way cannot
   be excluded.
3. **Listed.** The data file's `crates` list must equal the computed set, in
   both directions, so the set is reviewed and cannot drift.

**Harness crates** under `code/packages/mosaic/` and `code/programs/mosaic/`
are component sources with a `Cargo.toml` that only hosts tests. They are not
listed. The analyzer still runs on each and must report no finding.

## Rules

A check fails when:

- a listed crate has no `required_capabilities.json`, or the analyzer cannot
  load it or analyse the crate (exit `2`);
- the analyzer cannot be built, crashes, times out, or prints anything this
  script does not fully understand;
- a crate has more findings of a kind than its entry records, including a kind
  or a crate with no entry;
- an entry is higher than the measured count, so fixing a finding lowers the
  entry in the same change;
- with `--base-ref`, a crate that already existed at that ref gains a kind, a
  higher count or an exclusion.

A finding's **kind** is its code plus what was found: `CAP001:fs:read:*`,
`CAP002:unsafe_code`, `CAP003:$..::..`. Counting by kind, not by crate, means
a `net:connect` cannot be swapped in for a removed `fs:read`.

## Wiring

`code/scripts/portfolio_checks.d/mosaic-capability.json`, run by the
`contracts` job. That job has no `if:` and no path filter and is listed in
`ci-gate.needs`, so every pull request runs the gate and no filter can miss a
crate.

## Limits

- The baseline records findings; it does not judge them.
- The analyzer does not look at `tests/`, `benches/`, `examples/` or
  third-party dependencies (VER08a G-1, G-5).
- Declaring a capability or a banned-construct exception in a manifest lowers
  a count. That is a manifest change and is reviewed as one.
- Two findings of one kind in one crate are interchangeable.
- An analyzer change that detects more fails under `--base-ref`; the same
  change has to fix what it found.

## Later phases

T3b and T3c separate test-only findings from production ones and drive the
baseline to zero.

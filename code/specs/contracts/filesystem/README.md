# `filesystem` — Language-Neutral Interface Contract (`VER37` §9 / `VER39`)

This directory holds the canonical Warrant contract [`filesystem.warrant`](filesystem.warrant) for
the portable file-system pilot specified in
[`VER37`](../../VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md) (§9) and
extended with capability-projected partial views, automated CWE closure, `constraint-vm` obligation
discharge, and sub-millisecond `warrant.cert` compositional verification in
[`VER39`](../../VER39-capability-projected-views-certificates-and-cvm-pilot.md).

## Packages bound to this contract

| Package | Role | Purpose |
|---|---|---|
| `code/packages/typescript/filesystem-contracts` | `*-contracts` | Full `FileSystem` and `FileSystemFactory` ports, refinements (`EntryName`, `PortablePath`, `QuotaBytes`, `QuotaEntries`), CWE-209-safe `FileSystemError` (`1..10`), and capability-projected partial views (`FileSystemReadView`, `FileSystemWriteSeedView`, `FileSystemSeedView`) with frozen null-prototype runtime attenuators. |
| `code/packages/typescript/filesystem-test-kit` | `*-test-kit` | Upward Hyrum-shattering doubles (`readDir` permutation schedules, out-of-order `linearizable` async settlement, witness diversity), composer shatter shim, downward conformance + PBT + fuzz + 5-class CWE closure suite, `constraint-vm` obligation runner, and `< 1 ms` `warrant.cert` verifier. |
| `code/packages/typescript/filesystem-memory-implementation` | `*-implementation` | In-memory `Map`-backed implementation exporting `createMemoryFileSystemFactory()` only and sealing `filesystem-memory-implementation.warrant.cert`. |
| `code/packages/typescript/note-index` | consumer | Consumes **only** `FileSystemReadView` (`readDir`, `readFile`) as declared in its `warrant.capabilities` manifest; never imports `filesystem-memory-implementation`. |
| `code/packages/typescript/note-index-composition` | `*-composition` | Verifies `filesystem-memory-implementation.warrant.cert` in `< 1 ms`, seeds notes via `FileSystemWriteSeedView`, and delegates an attenuated `FileSystemReadView` to `note-index`. |

## Dual checking discipline

Following [`VER38`](../../VER38-host-capabilities-as-warrant-contracts.md)'s convention in
[`host-text-read.warrant`](../host-text-read/host-text-read.warrant):
1. The executable `warrant filesystem v1` body parses, type-checks, and evaluates directly under
   `code/packages/rust/warrant-grammar`.
2. The `--|` `warrant filesystem v2 profile interface` block declares the ports, promises,
   refinement guards, required CWE classes (`CWE-22`, `CWE-176`, `CWE-209`, `CWE-400`, `CWE-1321`),
   and required `constraint-vm` + `drat-check` proof obligations (`qfbv_overwrite_quota_conservation`,
   `qfbv_rollback_atomicity`, `qfbool_error_code_exclusivity`).

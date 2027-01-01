# `@coding-adventures/filesystem-contracts`

Contract package for the `filesystem` Warrant specification (`code/specs/contracts/filesystem/filesystem.warrant`, specified by `VER37` §9 and `VER39`).

## What lives here

- **Refinements (`src/refinements.ts`):** Branded `EntryName`, `PortablePath`, `QuotaBytes`, `QuotaEntries`, and `Limits` validators enforcing path canonicalization (CWE-22), NUL/separator exclusion (CWE-176), resource ceilings (CWE-400), and JavaScript object-protocol poison-key exclusion (`__proto__`, `constructor`, `prototype`, `toString`, `valueOf`, `then` — CWE-1321 / `W3705`).
- **Numbered Errors (`src/errors.ts`):** Append-only `FileSystemError` (`1..10`) carrying fixed static descriptions with zero caller-input echoing (CWE-209).
- **Full Ports & Capability-Projected Partial Views (`src/ports.ts`):** `FileSystem`, `FileSystemFactory`, narrowed views (`FileSystemReadView`, `FileSystemWriteSeedView`, `FileSystemSeedView`), and frozen null-prototype runtime attenuators (`attenuateToReadView`, `attenuateToWriteSeedView`, `attenuateToSeedView`).
- **Non-JSON Capability & Certificate Verifiers (`src/capabilities_and_cert.ts`, `src/sha256.ts`):** Pure FIPS 180-4 SHA-256, `warrant.capabilities` parser/delegation checker (`W3901`–`W3904`), and `< 1 ms` `warrant-cert v1` compositional certificate verifier (`VER39` §3).

Repeated calls with identical certificate text reuse one immutable parse whose body digest has
already been checked. Each call validates the certificate against its own verification policy.

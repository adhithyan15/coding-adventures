# Changelog

## Unreleased

- Clarify that the per-value aggregate text cap is implementation-specific;
  HOS03 defines per-string/key and whole-envelope structural limits.

- Enforce JSON node and depth bounds over the complete machine snapshot envelope
  before accepting constructor state, queued input, transitions, or restored
  snapshots.
- Validate and retain a bounded profile ID so every emitted snapshot remains
  restorable even if a caller later mutates the profile object.
- Add a resumable RV32I board adapter with detached per-instruction snapshots;
  retain the existing bounded whole-run helper and fixture output.
- Expose one-transition stepping and support bounded recursive finite JSON data
  in stimuli, state, and effects. Shared fixture conformance runs from the build
  driver outside the pure package boundary.
- Align the declared Node.js minimum with the repository CI runner.

## 0.1.0

- Add a pure reusable deterministic semantic engine with budgeted stepping,
  portable snapshots, replay, and separate batch and protected scheduler
  profiles; no command-line or host-output adapter is included.
- Add a synthetic CPU stepper, checked 16-bit bus, RAM, configuration ROM,
  simulated console, two board maps, and portable machine replay fixtures.
- Add a bounded adapter to the repository RV32I simulator and a portable
  instruction fixture that runs the same guest on both board maps.

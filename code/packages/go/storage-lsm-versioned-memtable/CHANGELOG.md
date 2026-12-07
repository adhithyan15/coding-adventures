# Changelog

## Unreleased

- Separate detached `PrepareBatch` admission from `InstallPrepared`, allowing
  callers to validate and own a write set before deciding when to publish it.
- Add a single-owner versioned memtable that composes the standalone ordered
  skip list with the canonical internal-key codec.
- Add snapshot point reads, deletion markers, owned input/output bytes, and a
  portable trace plus an independent version-map model.
- Add immutable ordered run capture with indexed reads that detach both byte
  slices and remain stable across source mutations.
- Add allocation-bounded snapshot lookup directly over immutable run records,
  with the same value, deletion, and snapshot semantics as the mutable table.
- Store sequence and snapshot fixture fields as decimal strings to preserve
  exact values across language runtimes.

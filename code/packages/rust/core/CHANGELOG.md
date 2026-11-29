# Changelog

## Unreleased

### Added

- `MemoryController::read_word_checked` and `write_word_checked` provide
  typed, aligned, bounds-checked little-endian word access while leaving the
  legacy word accessors unchanged.
- Checked atomic byte-range RAM initialization and copied byte observation for
  `MemoryController` and individual `Core` instances. Existing loading and
  memory access APIs are unchanged.
- `Core::new_with_operand_forwarding` and the default-compatible decoder hook
  for per-source EX/MEM values; `Core::new` keeps the existing scalar path.
- Opt-in `Core::enable_precise_load_faults` preflights checked word loads at
  EX, drains older work, and exposes the terminal `LoadFaultOutcome`; default
  Core execution and store timing remain unchanged.
- Opt-in `Core::enable_precise_memory_accesses` validates word `lw`/`sw` at
  EX, forwards from an older pending store, and commits RAM plus a store
  receipt only when that store reaches WB; the existing constructor and
  load-only opt-in remain unchanged.
- Opt-in fixed-latency precise D-MEM service adds ready/wait requests for the
  precise word-memory path, with checked cycle arithmetic and request/wait
  observations; the existing precise-memory entry point remains latency one.

### Fixed

- The opt-in operand-indexed forwarding constructor now rejects split,
  reordered, or non-scalar pipeline topologies whose producer-age semantics
  are not defined by the current resolver. The default constructor is
  unaffected.
- Rust 1.100 clippy (`-D warnings`) drift in `src/register_file.rs`: `needless_range_loop`: the `Display` impl iterates the register values with `iter().enumerate().take(count)`; behaviour unchanged.

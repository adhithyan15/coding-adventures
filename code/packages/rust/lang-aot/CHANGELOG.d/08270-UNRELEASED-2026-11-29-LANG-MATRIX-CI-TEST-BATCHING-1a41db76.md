## Unreleased - 2026-11-29 - `lang_matrix` CI test batching

### Changed

- The filtered `lang_matrix` CI suite now batches 75 safe exact-name tests and
  an inventory guard in one process, retains MacroOct's uncaptured diagnostics
  in its own invocation, and isolates the two process-global environment/matrix
  tests. The guard preserves historical substring-selector coverage and checks
  the compiled test inventory against BUILD. The roster restores the renamed
  JavaScript JIT test and removes the repeated trap-kind execution while
  preserving all 79 distinct behavioral assertions.

## Unreleased - 2026-12-15 (nib-conformance follows NIB00 0.3.0, #21487 / #21520 / #21512)

* Corpus adapted to NIB00 0.3.0 (N17): the five mixed-precedence run rows
  (`audit-prec-add-and`, `audit-prec-shr-add`, `spec-n6-precedence-01/02/03`) and
  `audit-prec-nibble-extract-noparen` now run with the parentheses the grammar
  implied, and each keeps its original unparenthesised source as a refusal row
  `<name>-mixed` expecting `nib.E28-mixed-precedence`. The production frontend
  does not refuse E28 (#21520), so the six `-mixed` frontend cells are mapped to #21520.
* User functions named `hi` / `lo` collided with the new built-ins; renamed
  `hi_nib` / `lo_nib` (`audit-prec-low-nibble`, `audit-prec-nibble-extract`).
  `catalogue-E10-05` called `lo`, now a built-in, so it calls `nothere` and tests E10 again.
* Ledger regenerated against main after the narrow-wrap fix (#21538): the eight
  #21512 JIT cells pass and their mapping is removed.
* The BUILD line no longer starts with `JAVA_TOOL_OPTIONS= _JAVA_OPTIONS=`: the
  build-tool validator rejects an empty inline assignment because Windows
  `cmd /C` cannot run it. The harness already removed both variables from its
  only JVM launch (`runners.rs` `java_cmd`); it now removes `JDK_JAVA_OPTIONS`
  too, as `lang_matrix` does, so no caller option reaches the JVM under test.
* The BUILD line no longer names `native` in `NIB_CONFORMANCE_REQUIRE_TOOLS`. The
  harness already requires `native` on linux and macOS (`parse_required`). On a
  Windows host the column cannot run (no native linker there), so naming it
  failed the Windows build every time ("column native: 404 cell(s) not run").
  The other columns are unchanged.
* A `void main` cell where the backend still reports a value (#21480) now records
  `r: want 0 (void main), got a nonzero value` instead of the number. That number is
  whatever was left in the return register. It differed between the Linux and
  Windows runners (48 vs -912213120 on the same LLVM cell), so the committed
  ledger could not be reproduced on Windows. Cells of a value-returning `main` keep
  their exact `got` value. The ledger was regenerated, and only the #21480 cells'
  detail text changed.
- The `native` column now runs only on an x86-64 Linux or macOS host. The
  committed ledger is generated on Linux x86-64. The macOS arm64 runner's native
  backend refuses 21 programs that x86-64 compiles (comparisons and wide calls,
  #21688), so the ratchet failed on the architecture rather than on a regression.
  On other architectures the cells report `not-run (native x86-64 host ...)`, and
  `native` is no longer an always-required column there.

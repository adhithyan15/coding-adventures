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

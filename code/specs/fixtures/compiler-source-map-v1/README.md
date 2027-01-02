# Compiler Source Map Conformance Corpus (`compiler-source-map-v1`)

Language-neutral conformance corpus for the four-stage compiler source-map
chain (`SourceToAst`, `AstToIr`, `IrToIr`, `IrToMachineCode`) and composite
forward/reverse queries (`sourceToMc`, `mcToSource`).

This package is a neutral position table and is **not** Route A under LANG106.

## Frozen Semantics

1. **`SourcePosition`**: `file` (non-empty UTF-8/UTF-16-valid string `<= 1024`
   chars, no NUL `0x00`), 1-based `line >= 1`, 1-based `column >= 1`, span
   `length >= 0`, all bounded by `0x7FFFFFFF`. Formatted as
   `"$file:$line:$column (len=$length)"`.
2. **`SourceToAst`**: `add(pos, astNodeId)`, `lookupByNodeId(astNodeId)`
   (first-row match wins; `null` on miss).
3. **`AstToIr`**: `add(astNodeId, irIds)`, `lookupByAstNodeId(astNodeId)`
   (distinguishes found-empty `[]` from miss `null`), `lookupByIrId(irId)`
   (first-row match wins; `null` on miss).
4. **`IrToIr(passName)`**: `addMapping(originalId, newIds)`,
   `addDeletion(originalId)`, `lookupByOriginalId(originalId)` (`null` if
   deleted or absent, `[]` if mapped empty without deletion),
   `lookupByNewId(newId)` (first non-deleted match wins; `null` on miss).
   Mixing deletion and mapping on the same `originalId` within one pass throws
   `conflictingMapping`. Repeated `addDeletion(originalId)` is idempotent.
5. **`IrToMachineCode`**: `add(irId, mcOffset, mcLength)` with checked
   32-bit half-open interval `[mcOffset, mcOffset + mcLength)` (`mcLength == 0`
   contains no byte offset; first-row match wins on overlaps).
6. **`SourceMapChain`**:
   - `sourceToMc(pos)`: matches Step 1 by `(file, line, column)` (first match
     wins), composes through `AstToIr` -> `0..N` `IrToIr` passes ->
     `IrToMachineCode`. Returns `null` when `irToMachineCode` is unset, any
     stage misses/deletes all IDs, or Step 4 resolves to zero MC entries.
   - `mcToSource(mcOffset)`: reverses `IrToMachineCode` -> `IrToIr` passes in
     reverse order -> `AstToIr` -> `SourceToAst`.
7. **Resource Ceilings & Errors**: `maxSafeInt32 = 0x7FFFFFFF`,
   `maxFileLength = 1024`, `maxPassNameLength = 256`,
   `maxEntriesPerSegment = 65536`, `maxIrIdsPerEntry = 4096`,
   `maxOptimizerPasses = 128`, `maxCompositeFanOut = 65536`. Closed
   payload-blind errors: `invalidPosition`, `invalidIdentifier`, `invalidSpan`,
   `invalidPassName`, `conflictingMapping`, `budgetExceeded`.

## Files

- `schema.json` — JSON Schema for `cases.json`.
- `cases.json` — 34 literal conformance vectors.
- `CHANGELOG.d/` — Sharded CI-S20 changelog entries.

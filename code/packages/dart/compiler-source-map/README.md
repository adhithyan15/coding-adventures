# `coding_adventures_compiler_source_map`

Zero-dependency four-stage compiler source-map sidecar for Dart (VM and web
safe checked 32-bit integer ranges). This package is a neutral position table
and is **not** Route A under LANG106.

## Model

- `SourcePosition(file, line, column, length)` — validated 1-based position and
  span formatted as `"$file:$line:$column (len=$length)"`.
- `SourceToAst` — source position -> AST node ID.
- `AstToIr` — AST node ID -> IR instruction IDs (distinguishing `[]` vs `null`).
- `IrToIr(passName)` — per-pass optimizer mapping and deletion table with
  symmetric conflict rejection.
- `IrToMachineCode` — IR ID -> half-open machine-code byte interval
  `[mcOffset, mcOffset + mcLength)`.
- `SourceMapChain` — composite `sourceToMc` (forward) and `mcToSource`
  (reverse).

## 5-Class Security Showcase

1. **Checked Integer & Span Validation**: Enforces `1 <= line, column <= 0x7FFFFFFF`,
   `0 <= length, id, mcOffset <= 0x7FFFFFFF`, and overflow-safe
   `mcOffset <= 0x7FFFFFFF - mcLength` so VM and web integers never wrap or
   overflow.
2. **UTF-16 & NUL-Byte Validation**: Rejects empty, oversized, NUL-containing,
   and lone-surrogate `file` paths and `passName` strings.
3. **Resource Exhaustion / Fan-Out Defense (CWE-400)**: Enforces
   `maxEntriesPerSegment = 65536`, `maxIrIdsPerEntry = 4096`,
   `maxOptimizerPasses = 128`, and `maxCompositeFanOut = 65536` across
   multi-pass `sourceToMc` 1-to-many expansions.
4. **Zero Payload Reflection (Standing Rule #20)**: Closed
   `sealed class CompilerSourceMapException` emits static diagnostics only —
   never reflecting caller file paths, pass names, IDs, or offsets.
5. **Immutable Ownership**: Defensively copies every caller `List<int>` on
   ingestion and exposes unmodifiable views on `entries`, `deleted`, `irToIr`,
   and all lookup results.

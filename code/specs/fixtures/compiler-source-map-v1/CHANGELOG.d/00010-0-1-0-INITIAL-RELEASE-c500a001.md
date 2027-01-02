## 0.1.0

- Initial neutral conformance corpus `compiler-source-map-v1` (34 literal
  vectors): `SourcePosition` formatting and checked 32-bit bounds,
  `SourceToAst`, `AstToIr` (distinguishing found-empty `[]` from miss `null`),
  `IrToIr` (mapping, deletion, contraction, split, symmetric conflict error),
  `IrToMachineCode` half-open intervals `[mcOffset, mcOffset + mcLength)` and
  overlap precedence, `SourceMapChain` forward/reverse composition (including
  Step 4 empty -> `null`), and closed validation error rejections.

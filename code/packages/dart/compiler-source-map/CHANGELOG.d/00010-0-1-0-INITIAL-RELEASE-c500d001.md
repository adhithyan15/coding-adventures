## 0.1.0

- Initial Dart lane of `compiler-source-map`
  (`coding_adventures_compiler_source_map`, zero runtime dependencies):
  `SourcePosition`, `SourceToAst`, `AstToIr`, `IrToIr` (with symmetric
  `conflictingMapping` rejection on deletion+mapping conflict),
  `IrToMachineCode` (half-open `[mcOffset, mcOffset + mcLength)`), and
  `SourceMapChain` (`sourceToMc` returning `null` on empty Step 4 results and
  `mcToSource` reversing `IrToIr` passes).
- Standing Rule #20 compliance: centralized `constants.dart` and
  `messages.dart`, closed `sealed class CompilerSourceMapException` with zero
  caller payload reflection, checked 32-bit VM/web-safe bounds, UTF-16 scalar
  validation, CWE-400 composite fan-out cap (`maxCompositeFanOut = 65536`), and
  defensive immutable collection copies on all inputs and outputs.
- Verified against all 34 `compiler-source-map-v1` conformance vectors,
  5-Class Security Showcase, 200-case PRNG property tests, and
  10,000-iteration fuzz loop.

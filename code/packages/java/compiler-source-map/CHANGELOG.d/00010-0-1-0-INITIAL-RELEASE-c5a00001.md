## 0.1.0

- Initial Java lane of `compiler-source-map` conforming to
  `compiler-source-map-v1` (34 vectors), zero runtime dependencies,
  `capabilities: []`.
- Standing Rule #20 compliance: centralized `Constants` and `Messages`, closed
  `sealed` `CompilerSourceMapException` hierarchy with 6 final subclasses, null
  and UTF-16 scalar/NUL validation, overflow-safe span arithmetic, defensive
  immutability (`List.copyOf`/`Set.copyOf`), idempotent `IrToIr` deletion, and
  `SourceMapChain` budget ceilings.
- Verified with 5-Class Security Showcase, 200-case `SplitMix64` property tests,
  10,000-iteration fuzz loop, and >= 95% JaCoCo line coverage.

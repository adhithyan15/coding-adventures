# compiler-source-map (Kotlin)

Pure, bounded, immutable-view Kotlin (JVM 21) implementation of
`compiler-source-map` conforming to
`code/specs/fixtures/compiler-source-map-v1/cases.json` (34 vectors), zero
runtime dependencies, `capabilities: []`.

## 5-Class Security Showcase

1. **CWE-20 (UTF-16 Surrogate & NUL Injection)**: `file` and `passName` reject
   `null`, empty strings, lengths above `MAX_FILE_LENGTH` (`1024`) /
   `MAX_PASS_NAME_LENGTH` (`256`), embedded `\u0000`, and unpaired high/low
   UTF-16 surrogates.
2. **CWE-190 (Signed Int32 Overflow)**: Span ranges check
   `mcOffset <= MAX_SAFE_INT32 - mcLength`, and `lookupByMcOffset` uses
   `offset - mcOffset < mcLength` to avoid `Int` wraparound near `0x7FFFFFFF`.
3. **CWE-374 / Defensive Immutability**: Incoming ID lists are copied and
   validated on insert (`toList()` / `Collections.unmodifiableList`); returned
   collections from `entries`, `deleted`, `irToIr`, `lookupByAstNodeId`,
   `lookupByOriginalId`, and `sourceToMc` are unmodifiable copies.
4. **CWE-400 (Resource Exhaustion)**: Explicit budgets enforce
   `MAX_ENTRIES_PER_SEGMENT` (`65,536`), `MAX_IR_IDS_PER_ENTRY` (`4,096`),
   `MAX_OPTIMIZER_PASSES` (`128`), and `MAX_COMPOSITE_FAN_OUT` (`65,536`).
   Repeated `addDeletion(id)` calls are idempotent and do not consume budget.
5. **CWE-209 (Information Disclosure)**: Closed `sealed`
   `CompilerSourceMapException` hierarchy with 6 subclasses emitting
   centralized static messages and zero caller payload reflection.

## Verification

- All 34 `compiler-source-map-v1` conformance vectors via `StrictJson`
- 5-Class Security Showcase unit tests
- 200-case `SplitMix64` property tests + 10,000-iteration fuzz loop
- `gradle test check` with `allWarningsAsErrors = true` and JaCoCo line coverage >= 95%

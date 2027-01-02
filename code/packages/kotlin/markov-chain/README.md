# markov-chain (Kotlin — DT28)

Pure, deterministic Kotlin (JVM 21) implementation of DT28 order-k Markov
chains conforming to all 37 vectors in
`code/specs/fixtures/markov-chain-v1/cases.json`, zero runtime dependencies,
`capabilities: []`.

## 5-Class Security Showcase

1. **CWE-20 (Unicode Scalar Safety & Null Rejection)**: `trainString` and
   `generateStringWithDraws` segment by Unicode code points (`codePointAt` +
   `Character.toString(cp)`), so astral symbols (`"😀"`) are single states.
   `compareUnicodeScalars` orders `U+FF00` before `U+1F600` (unlike UTF-16
   `String.compareTo`). Contexts are immutable `List<String>` (never
   `\u0000`-delimited strings). Null inputs throw typed `MarkovChainException`
   (never raw `NullPointerException`).
2. **CWE-400 (Atomic Resource Ceilings)**: Validates `order` (`1..32`),
   `smoothing` (`0..1e6`, finite), `MAX_STATES` (`4096`), `MAX_CONTEXTS`
   (`65,536`), `MAX_SEQUENCE_LENGTH` (`100,000`), `MAX_GENERATE_LENGTH`
   (`100,000`), and `MAX_POWER_ITERATIONS` (`10,000`). Overflow checks in
   `train` run atomically before mutating internal maps.
3. **CWE-338 (No Ambient RNG)**: Sampling uses caller-injected draws
   (`0.0 <= draw < 1.0`) in ascending Unicode scalar target order.
4. **CWE-682 (Exact Ergodicity Checks)**: `stationaryContextDistribution` and
   `stationaryDistribution` enforce non-empty active contexts, stochastic row
   closure (`abs(sum - 1.0) <= 1e-9`), forward + reverse BFS strong
   connectivity, and `gcd == 1` aperiodicity before power iteration.
5. **CWE-209 (Information Disclosure)**: Closed `sealed`
   `MarkovChainException` hierarchy with 8 subclasses emitting static
   payload-blind diagnostic messages.

## Verification

- All 37 `markov-chain-v1` conformance vectors via `StrictJson`
- 5-Class Security Showcase unit tests
- 200-case `SplitMix64` property tests + 10,000-iteration fuzz loop
- `gradle test check` with `allWarningsAsErrors = true` and JaCoCo line coverage >= 95%

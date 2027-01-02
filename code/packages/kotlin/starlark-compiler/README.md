# starlark-compiler (Kotlin — STP01 Opcode Provider)

Pure, inert, deterministic Kotlin (JVM 21) Starlark bytecode opcode and
operator provider conforming to
`code/specs/fixtures/starlark-opcode-provider-v1/cases.json` (61 opcodes
across 12 `OpCategory` families, 256-byte decode matrix with 195 unassigned
holes, 34 operator mappings, 8 unknown-operator probes), zero runtime
dependencies, `capabilities: []`.

## 5-Class Security Showcase

1. **CWE-20 (Range & Null Input Validation)**: Byte decoders check
   `MIN_BYTE_VALUE..MAX_BYTE_VALUE` (`0x00..0xFF`). Null arguments to symbol,
   operator, or enum accessors never throw raw `NullPointerException`; strict
   `*Checked` lookups throw typed `StarlarkOpcodeException`.
2. **CWE-374 (Fresh-Map & List Ownership)**: `allOps()`, `binaryOpMap()`,
   `compareOpMap()`, `augmentedAssignMap()`, and `unaryOpMap()` return fresh
   mutable copies so caller mutations never corrupt shared provider tables.
3. **CWE-125 (Total 256-Byte Decode Matrix)**: Direct array lookup over all
   `256` byte slots handles all `195` unassigned holes cleanly without
   out-of-bounds indexing or aliasing.
4. **CWE-400 (Bounded Corpus Loading)**: Tests read
   `starlark-opcode-provider-v1/cases.json` via `StrictJson` enforcing strict
   depth, node, and byte limits (no external JSON dependency).
5. **CWE-209 (Information Disclosure)**: Closed `sealed`
   `StarlarkOpcodeException` hierarchy with 4 subclasses emitting static
   payload-blind diagnostic strings (zero caller symbol/operator reflection).

## Verification

- All `starlark-opcode-provider-v1` opcodes (61), decode matrix (256),
  operator mappings (34), and unknown probes (8) verified via `StrictJson`
- 5-Class Security Showcase unit tests
- 200-case `SplitMix64` property tests + 10,000-iteration fuzz loop
- `gradle test check` with `allWarningsAsErrors = true` and JaCoCo line coverage >= 95%

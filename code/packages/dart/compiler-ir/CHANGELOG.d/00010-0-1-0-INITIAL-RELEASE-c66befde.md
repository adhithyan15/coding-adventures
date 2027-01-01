## 0.1.0

- Initial Dart lane of `compiler-ir` (`coding_adventures_compiler_ir`) adopting
  the frozen BF03 `core-text-v1` profile (`code/specs/BF03-core-profile.md`).
- Zero-dependency pure Dart implementation: closed 25-opcode `IrOp` /
  `IrOpCategory` table, immutable `IrOperand` / `IrDataDecl` / `IrInstruction`
  / `IrProgram` model, atomic `IdGenerator` and `coreIdSequence`,
  `isValidCoreName` (excluding `v[0-9]+` while keeping opcodes legal as labels),
  `isValidCoreText`, `validateCoreProfile`, `printCoreProfile`, strict
  canonical-byte `parseCoreProfile`, and closed-key `decodeCoreProgramJson`.
- Standing Rule #20 compliance: centralized `constants.dart` and
  `messages.dart`, closed `sealed class CompilerIrException`, zero magic
  constants, and zero caller payload reflection.
- Verified against the full 50-case `compiler-ir-v1/cases.json` neutral corpus
  using an independent literal 25-opcode oracle, defensive immutability checks,
  5-Class Security Showcase, 200-case PRNG round-trip property test, and
  10,000-iteration adversarial mutation fuzz loop.

# Compiler IR (Dart)

`coding_adventures_compiler_ir` is a zero-dependency pure Dart implementation of the BF03 `core-text-v1` compiler intermediate representation profile.

## Features
- **Closed 25-Opcode Domain**: Exact BF03 `core-text-v1` opcode table (`constants`, `memory`, `arithmetic`, `comparison`, `control_flow`, `system`, `meta`) with strict operand role and integer range validation.
- **Immutable Data Model**: `IrProgram`, `IrDataDecl`, `IrInstruction`, and closed `sealed class IrOperand` (`IrRegister`, `IrImmediate`, `IrLabel`, `IrText`) with defensive unmodifiable lists.
- **Canonical Round-Trip Text**: Exact LF-only `printCoreProfile` (no padding on zero-operand instructions) and strict canonical-byte `parseCoreProfile` (`canonical == text`).
- **Atomic ID Allocation**: `IdGenerator` and `coreIdSequence` enforce `0..2147483647` atomically, exposing exhausted `next == 2147483648` cleanly without partial state.
- **Standing Rule #20 Compliance**: 100% centralized diagnostics in `lib/src/messages.dart`, named constants in `lib/src/constants.dart`, closed `sealed class CompilerIrException`, and zero caller payload reflection.

## 5-Class Security Resilience Showcase
1. **Class 1 (CWE-400 Budget & Allocation DoS Defense)**: Pre-validates byte size (`65,536`), line count (`1,024`), data declarations (`32`), instructions (`256`), and operands per instruction (`3`) before materializing or rendering.
2. **Class 2 (CWE-190 Integer & ID Exhaustion Defense)**: Rejects booleans, floats, non-canonical decimals (`+1`, `-0`, `00`), out-of-range registers/immediates/sizes/inits, and overflows atomically before narrowing.
3. **Class 3 (CWE-116 Injection & Alias Confusion)**: Restricts identifiers to ASCII `[A-Za-z_][A-Za-z0-9_]{0,63}` excluding `v[0-9]+`, restricts comment text to printable ASCII excluding `;`, `:`, leading `#`, CR/LF/tabs, and enforces exact canonical byte equality.
4. **Class 4 (CWE-209 Payload-Blind Diagnostics)**: Every exception carries a static message and enum code with zero reflection of caller labels, opcodes, comments, or numeric payloads.
5. **Class 5 (State Tampering & Ownership Defense)**: Closed sealed operand/exception hierarchies and unmodifiable snapshot lists ensure caller mutations cannot corrupt validated `IrProgram` instances.

# iir-to-cil-bytecode

Lowers an `IIRModule` (from `interpreter-ir`) directly to a `CILProgramArtifact`
(from `ir-to-cil-bytecode`) **without going through the deprecated `compiler-ir`
layer**.

Encoded integer immediates currently must fit signed 32-bit values. Validation
refuses wider values before artifact creation; it never silently truncates them.
The separate textual `emit_il` path supports `int64` literals on CoreCLR.
The opt-in `lower_typed_scalars_to_cil(&module, &config)` API preserves i32/i64
scalar widths in encoded literals, locals, parameters, returns and direct calls.
It accepts single-assignment forward-only functions using const, mov, arithmetic,
bitwise operations, negation, comparisons and typed returns. All hints and call signatures
must agree; unsupported operations and mixed widths return errors. Parameters
and locals are each limited to 256, matching executable short-slot opcodes.
For example, typed i64 `2147483647 + 1` returns `Int64(2147483648)` in the
simulator; the i32 version still wraps. Resolve the artifact's `entry_label`
when selecting the entry method, since `entry_method()` returns the first method.

This API is separate from default `lower_iir_to_cil` and source compilation.
Default source routing still narrows scalar hints; its full-width migration,
general loops, heap/closure ABI and source-routed host input remain future work.
The CLR01 immediate range restriction also remains in the strict API.

The strict API also accepts `cmp_eq/ne/lt/le/gt/ge` on matched i32 or i64
variables. Results have logical `bool` type and normalized int32 zero/one
representation. Bool constants use `Operand::Bool`; moves, parameters, calls
and returns retain the logical type even though metadata uses int32. Bool
arithmetic and implicit bool/integer conversions are refused. Signed i32 -1
uses the canonical compact `ldc.i4.m1` encoding supported by the simulator.

CLR12 accepts `label`, `jmp`, `jmp_if_true` and `jmp_if_false` with void hints
and no destination. Conditional values must be logical Bool. Every instruction
must be reachable, targets must be forward, and each value read must be assigned
on every incoming path. Multiple exact typed returns are supported. Backward
edges, malformed controls, skipped definitions at joins and falloff are refused.

CLR13 accepts zero-argument `call_builtin input_i64` and `input_more`
instructions with i64 destinations. CLR15 adds `input_str` with a string
destination and permits that type only for moves, direct calls and returns.
They lower to reserved MemberRef rows 6 through 8 for execution by
`clr-simulator`; numeric reads preserve the full signed i64 domain, peeks return
normalized i64 zero/one, and string reads preserve exact content bytes. These
remain opt-in strict artifact features. The default encoded APIs still refuse
every input builtin.

## What is CIL?

Common Intermediate Language (CIL) is the stack-based bytecode format of the
Common Language Runtime (CLR), the virtual machine powering .NET, Mono, and
Xamarin.  Unlike the JVM — which encodes types in the opcode (`iadd` for
integers, `fadd` for floats) — CIL infers operand types from the evaluation
stack at JIT time:

```text
JVM:  iadd          ← "i" means int32, encoded in the opcode
CIL:  add           ← type is inferred at JIT time from the stack
```

## Pipeline

```text
IIRModule
  → validate_iir_for_clr()      — pre-flight validation
  → lower_iir_to_cil()          — emit CIL body bytes per function
  → CILProgramArtifact          — structured multi-method artifact
       ↓ CLR simulator          — run directly (fast, zero-dep)
  → emit_il()                   — emit TEXTUAL CIL (.il)
       ↓ real ilasm → PE → real dotnet   — run on REAL CoreCLR
```

Two outputs from the same lowered program: binary method bodies for the in-repo
`clr-simulator` (fast unit checks), and **textual `.il`** (`emit_il`) for the
**real CoreCLR** path — assembled by real `ilasm`, run on real `dotnet`. This is
the exact analog of how `iir-to-llvm` emits textual `.ll` for real `clang`; `ilasm`
owns the PE/metadata so we don't hand-roll ECMA-335. (The full McCarthy F1–F7 set
runs today — scalar, cons/car/cdr, **predicates + `COND`**, **symbols**, and
**lambda / LABEL / recursion**. A cons is a 2-element `System.Object[]`, atoms
`box`ed `System.Int32`; `pair?` is `isinst object[]`, `not` is `xor 1`, `equal?` is
`unbox.any int32` ×2 + `ceq`, `COND` lowers to `label`/`br`/`brfalse`. Symbols need
no new ops — `intern_symbols_structural` makes each `(QUOTE S)` a tagged-int boxed
atom. Lambda/LABEL make the module **multi-method**: each hoisted function is its
own static `.method`, application is a by-name `call`, params live in `ldarg`, and a
`field_*` on an `object`-typed param is preceded by `castclass object[]` so real
CoreCLR's `ldelem.ref` sees an array.)

## Quick start

```rust
use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};
use iir_to_cil_bytecode::{IIRClrConfig, lower_iir_to_cil, validate_iir_for_clr};

// Build: add(a: i32, b: i32) -> i32  { ret a + b }
let fn_ = IIRFunction::new(
    "add",
    vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
    "i32",
    vec![
        IIRInstr::new("add", Some("v0".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
        IIRInstr::new("ret", None,
            vec![Operand::Var("v0".into())], "i32"),
    ],
);
let mut module = IIRModule::new("example", "tetrad");
module.entry_point = Some("add".into());
module.add_or_replace(fn_);

let errors = validate_iir_for_clr(&module);
assert!(errors.is_empty());

let config = IIRClrConfig::default();
let artifact = lower_iir_to_cil(&module, &config).unwrap();
assert!(!artifact.methods[0].body.is_empty());
assert!(artifact.methods[0].body.contains(&0x2A)); // ret
```

## Closure lowering (LANG37)

Since LANG37 the CLR backend supports first-class closures via an `int32[]`
dispatch table.

```rust
// alloc_closure: build a closure over captured i32 values
// call_closure: call a closure at runtime via __callClosure dispatch
```

| Closure type | Support |
|---|---|
| `i32` / `bool` captures | ✅ LANG37 |
| `i64` / `u64` / `f32` / `f64` captures | ❌ LANG38 (ClosureOpcode error) |

A closure is an `int32[]` array:
- `[0]` = function dispatch index (alphabetical order, deterministic)
- `[1..n]` = captured values as `int32`

A synthetic `__callClosure(int32[], int32[]) → int32` method is appended to
the program artifact whenever any `alloc_closure` instruction appears.

## Validation errors

| Error | Condition |
|-------|-----------|
| `EmptyModule` | Module has no functions |
| `EmptyFunction` | A function has no instructions |
| `ClosureOpcode` | `alloc_closure` with i64/u64/f32/f64 capture — deferred to LANG38 |
| `UntypedInstruction` | `type_hint` is `"any"` or `"polymorphic"` (except `call_closure` which is exempt) |
| `UnsupportedType` | `type_hint` is unsupported (`"str"` except `str_const`, or unsupported `ref<...>`) |
| `UnsupportedOp` | Any unsupported opcode (see below) |

## Supported IIR opcodes

| Category | Opcodes |
|----------|---------|
| Constants | `const` (Int, Bool; Float **unsupported** in v1) |
| Arithmetic | `add`, `sub`, `mul`, `div`, `mod`, `neg` |
| Bitwise | `and`, `or`, `xor`, `not`, `shl`, `shr` |
| Comparison | `cmp_eq`, `cmp_ne`, `cmp_lt`, `cmp_le`, `cmp_gt`, `cmp_ge` |
| Control flow | `label`, `jmp`, `jmp_if_true`, `jmp_if_false` |
| Return | `ret`, `ret_void` |
| Calls | `call`, `call_closure` (LANG37) |
| Closures | `alloc_closure` (LANG37, i32/bool captures only) |
| Heap | `alloc` (`ref<LispyPair>` only), `field_load`, `field_store`, `is_null` |
| Register | `load_reg`, `store_reg` |
| Coercion | `type_assert` (becomes `nop`) |
| Strings | `str_const`, `str_concat`, `str_slice`, `str_len`, `str_index`, `str_eq`, `str_cmp`, `print_str` on the textual `.il` path: one char per byte (LANG83 PR5b) — any literal (`ldstr bytearray` when not printable ASCII), and `print_str` / `putchar` through the synthetic `__iir_write_bytes` |

As of 0.16.0 the **textual `.il`** emitter (`emit_il`, the `ilasm`/`dotnet` path) also
covers the integer **arithmetic** (`add`/`sub`/`mul`/`div`/`mod` → `add`/`sub`/`mul`/`div`/`rem`)
and **comparison** (`cmp_*` → `ceq`/`clt`/`cgt`, negating the other three with `ldc.i4.0; ceq`)
rows above — previously only the binary codegen path emitted them, which is why running
the LANG-MATRIX expression languages (Nib/Oct/ALGOL) on the real CLR first surfaced the gap.
As of 0.19.0 the textual path likewise covers the **binary bitwise/shift** row
(`and`/`or`/`xor`/`shl`/`shr` → the identically named CIL opcodes) — the same kind of
bytecode-path-only gap, surfaced by running Nib `& | ^` on the real CLR (LANG-FULL N3).
As of **0.21.0** it also covers the **unary `not`** op (Nib `~`) → the CIL `not` opcode
(one's complement) + the E2 narrow mask, so `~0u8 = 255` / `~15u4 = 0` assemble on real
CoreCLR — the last `not`-shaped gap (the bytecode path had it since the E2 work; the
textual `.il` path had no `not` arm at all, only the lispy `call_builtin "not"`).

As of 0.17.0 it also emits the **`print_i64`** I/O primitive (Dartmouth BASIC's `PRINT`)
as decimal text plus `\n` on the raw stdout stream; for a program that
prints, the `Run()` launcher discards the entry method's result (`pop`) instead of
printing it again, so the program prints exactly once.

As of 0.29.0 the textual `.il` path emits the **E4 literal string** foothold:
`str_const` lowers to `ldstr` into a `string` local, `print_str` lowers to
`__iir_write_bytes(string)`, and direct-literal `str_len` calls
`String::get_Length()` while direct-literal `str_index` calls
`String::get_Chars(int32)`, direct-literal `str_eq` calls
`String::Equals(string,string)`, direct-literal `str_cmp` calls
`String::CompareOrdinal(string,string)` plus `Math::Sign(int32)`, and direct-literal `str_concat` calls
`String::Concat(string,string)`. Since LANG83 PR5a every bound is checked on
the full `int64` before the narrowing to `int32` (`str_index`: one `blt.un`
against `get_Length`; `str_slice`: `end >u len`, then `start >u end`), a
failure raises `Trap.Bounds` through the flush-then-throw trap sequence, and
`str_concat` raises `Trap.Overflow` past the module's string ceiling. A
`str_const` longer than the ceiling (or a ceiling above `STR_MAX_BYTES`) is
refused as `ValidationFailed` on all three entry points — `lower_iir_to_cil`,
`emit_il` and `lower_typed_scalars_to_cil` (#18800). This proves Dartmouth BASIC `PRINT "HELLO"` plus
Twig `(string-length "HELLO")`, `(string-ref "ABC" 1)`,
`(string=? "HELLO" "HELLO")`, `(string<? "ALPHA" "BETA")`, and
`(string-length (string-append "AB" "CDE"))`
on real CoreCLR while non-literal string values remain rejected until the CLR
representation owns the shared UTF-8 byte semantics.

As of 0.18.0 it emits the **Brainfuck byte-tape ops** (LANG-MATRIX LM-C Brainfuck — the
last code-gen cell): `alloc_bytes` → `newarr [System.Runtime]System.Byte` into an
`unsigned int8[]` local (the tape), `load_byte` → `ldelem.u1` (unsigned cell), `store_byte`
→ `stelem.i1` (8-bit wrap-around), and `putchar`/`getchar` → one raw byte of
stdout / stdin (see "Standard input and output are bytes" below). `putchar` joins `print_i64` as a "this program prints" signal, so a
Brainfuck program's launcher discards the entry result rather than re-printing it. CIL
`brfalse`/`brtrue` test any integer width against zero, so the loop guard needs no
special i64 handling (unlike the JVM's `lcmp` / wasm's `i64.eqz`).

As of 0.23.0 the **textual `.il` emitter** lowers the **E5 array ops** (LANG-FULL
enabler E5 — ALGOL 1-D arrays) to native single-dimensional CIL arrays:
`alloc_array` → `newarr [System.Runtime]System.Int32` (or `…Double`/`…Single`) into
an `int32[]`/`float64[]` handle local; `array_get` → `ldelem.i4`/`.r8`; `array_set` →
`stelem.i4`/`.r8`; `array_len` → `ldlen; conv.i4`. CoreCLR bounds-checks every
`ldelem`/`stelem` natively, so an out-of-range index throws
`System.IndexOutOfRangeException` (E5's trap) with no explicit guard. `i64` elements
collapse to `int32[]` (CIL stack ints are 32-bit here, like scalar `i64`). A **`str`
element** (E4d-BA-arr, BASIC `DIM A$(n)`) is a `System.String[]` reference array —
`newarr [System.Runtime]System.String` + `ldelem.ref`/`stelem.ref` — reusing the same
reference element machinery the McCarthy `object[]` cons cells use. The binary
`CILProgramArtifact` (`clr-simulator`) emitter doesn't lower the array ops yet.

**Narrow-width register arithmetic wraps mod-2ⁿ** (LANG-FULL E2, backend 5/6, v0.20.0).
A CIL arithmetic/bitwise op runs on a full 32-bit `int32` slot, so a narrow unsigned
value overflows its width unless masked. After a `u4`/`u8`/`u16` `add`/`sub`/`mul`/
`div`/`mod`/`neg`/`and`/`or`/`xor`/`shl`/`shr`/`not`, **both** emitters append a
`ldc.i4 <mask>; and` (`0xF`/`0xFF`/`0xFFFF`) so `200u8+100u8=44` and `~0u8=255`:

```text
  add ; ldc.i4 0xFF ; and      ←  (200 + 100) & 0xFF = 44
```

`u32`/`i32` already wrap mod-2³² via the 32-bit op (no mask). A positive mask + `and`
is used — not `conv.u1`/`conv.i1`, which sign-extend — to keep the unsigned widths
unsigned, exactly like the JVM `iand` and wasm `i32.and` masks. The narrow `type_hint`s
that trigger the mask are wired into the Nib/Oct frontends in the E2 integration PR (6/6).

As of v0.20.1 this is **verified to work for the i64 frontend value model**. A real
frontend (Nib) materialises every `const`/`let` as `i64` and carries the narrow width
only on the op. The wasm and jvm backends had to grow an i64/long register model so a
narrow op wouldn't trap over those `i64` operands — but the CIL backend needs no such
rework, because it is **uniformly int32**: `cil_local_type` maps every scalar (incl.
`i64`) to `int32`, and `const` emits `ldc.i4`. So the `i64` consts collapse to `int32`
and the mask stays int32-consistent. The `e2_u8_op_over_i64_operands_stays_int32`
regression test asserts the emitted IL has no `int64`/`ldc.i8` and still masks.

## How CIL synthesis works for derived operations

CIL lacks native opcodes for some logical operations, so we synthesize them
from primitives:

| IIR op | CIL synthesis |
|--------|---------------|
| `mod` | `rem` opcode (0x5D — not in the `CILOpcode` enum, emitted as raw byte) |
| `neg` | `neg` opcode (0x65 — raw byte) |
| `not` | `not` opcode (0x66 — bitwise complement, raw byte) |
| `cmp_ne r1, r2` | `ceq; ldc.i4.0; ceq` (NOT of equal) |
| `cmp_le r1, r2` | `cgt; ldc.i4.0; ceq` (NOT of greater-than) |
| `cmp_ge r1, r2` | `clt; ldc.i4.0; ceq` (NOT of less-than) |

## Register model

IIR uses named SSA variables.  This backend maps them to CIL locals and
method arguments:

- **Parameters** → `ldarg`/`starg` (indices 0..N-1).
- **Locals** → `ldloc`/`stloc` (indices 0..M-1 where M = unique vars − params).

A two-pass scan assigns each distinct variable name a stable slot index.

## Module structure

| Module | Contents |
|--------|----------|
| `validate` | `validate_iir_for_clr` — pre-flight checks |
| `lower` | `IIRClrConfig`, `IIRClrError`, `lower_iir_to_cil` — main lowering pass |
| `codegen` | `IIRClrCodeGenerator` — `CodeGenerator` protocol adapter |

## How it fits in the stack

```text
Language Frontend
     │  IIRModule
     ▼
iir-to-cil-bytecode   ← this crate
     │  CILProgramArtifact
     ▼
CLR simulator / PE packager
```

### Portable input EOF on real CoreCLR

The textual CIL emitter supports `input_more` using the same raw stdin stream
as numeric and string input. Peeks do not consume data; EOF returns zero.
Numeric reads return zero at EOF or for malformed/out-of-range input, using
Int32 or Int64 according to the destination. I/O exceptions propagate.
Four FLOW-MATIC input/EOF cases execute through ilasm and dotnet in the LANG
matrix. The encoded strict API separately supports integer reads and peeks.

### Standard input and output are bytes

Nothing goes through `Console.In` or `Console.Out`, which decode and encode
text with the console's encoding (UTF-8 on Linux). Input builtins read
`Console.OpenStandardInput()` with `ReadByte`; output ops write
`Console.OpenStandardOutput()`. So all 256 byte values pass through unchanged,
as on the VM.

| op | behaviour |
| --- | --- |
| `getchar` | the next byte, `0..=255`; `-1` at EOF |
| `input_more` | `1` if a byte remains (it is held, not lost); `0` at EOF |
| `input_str` | the bytes up to LF, one char each; CR is content; `""` at EOF |
| `input_i64` | the same line, parsed; `0` at EOF or if malformed |
| `print_i64`, `write_i64` | invariant-culture decimal (`print_i64` adds `\n`) |
| `print_str`, `putchar` | one byte per char |

Numbers never depend on the host's culture. `input_i64` parses with
`NumberStyles.Integer` and the invariant culture, and the launcher formats the
entry result on stderr the same way.

`lang-aot/tests/clr_raw_stdio.rs` runs these on real `dotnet` and compares the
exact bytes with the VM.

### Default encoded input refusal (VM-059)

`IIRClrCodeGenerator::validate` and `lower_iir_to_cil` explicitly refuse
`input_i64`, `input_str`, and `input_more` before returning an encoded artifact.
The diagnostic directs callers to `emit_il` with real CoreCLR. A regression
checks all three refusals through both public APIs and confirms that textual
emission still accepts the same programs. The opt-in strict scalar API is
separate: it can lower typed `input_i64`, `input_more` and `input_str` to the
simulator's reserved host MemberRefs.

## LANG83 operation support

`iir_to_cil_bytecode::op_support::op_support(name)` (and `OP_SUPPORT`) is this backend's answer,
`Lowered` or `Refused(reason)`, for every operation in the
[LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) standard registry
(`interpreter_ir::op_registry::STANDARD_OPS`). "Lowered" describes the textual `emit_il` path (real `ilasm` + CoreCLR); the binary simulator path is narrower. `lang-aot` refuses a
module that uses a refused op at compile time, with a typed error. Since LANG83 PR1b the textual path also lowers `write_i64`
(decimal, no newline), `i64_div_floor`/`i64_mod_floor` (explicit zero and
`MIN / -1` branches before `div`/`rem`, then a floor fix-up) and `trap`
(`Console.Out.Flush()` then `throw new Exception(kind)`); the binary
simulator path refuses them with a typed error. LANG83 PR4 adds `i64_add_ovf`/`i64_sub_ovf`/
`i64_mul_ovf`/`i64_neg_ovf` on the textual path: the overflow condition is
branched around before the plain `add`/`sub`/`mul`/`neg` (sign tests for add/sub,
`MIN` for negation, a `-1 × MIN` guard then `(a*b)/a == b` for multiplication),
and a failing test runs the same flush-then-throw sequence with `Trap.Overflow`.
`add.ovf` & co. are not used: their `OverflowException` has no kind and does not
flush. The binary path refuses these too.

LANG83 PR6a added an IL helper that takes the shortest round-trip digits from `double.ToString("R", InvariantCulture)`, first inside the float writers `write_f64_py` / `write_f64_js` (the module's `__iir_write_f64(float64, int32)`), which printed Python's `repr` or JavaScript's `toString` layout. LANG83 PR7e removed the writers, because a backend may not carry a language's layout; a `call_builtin` of either is now refused, and each compiler lays a float out in its own module.

LANG83 PR6c adds the non-trapping IEEE `f64_add`/`f64_sub`/`f64_mul`/`f64_div`/`f64_neg` → `add` … `neg` on `float64`, and `f64_signbit` → `BitConverter::DoubleToInt64Bits(float64); ldc.i4.s 63; shr.un`.

LANG83 PR7b moves the `"R"` digit parse into its own IL method, `string __iir_f64_shortest(float64, int32&)`, behind the new `int64 __iir_f64_digits(float64)` / `__iir_f64_exp10(float64)` (`f64_digits` / `f64_exp10`). `f64_class` is inline: three `cgt.un`s on the masked raw bits, summed.
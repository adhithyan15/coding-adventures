# interpreter-ir

**InterpreterIR (IIR)** — the bytecode representation for the LANG JIT/AOT pipeline.

Language frontends (Tetrad, Nib, Python, Ruby, …) compile to `IIRModule`; the
`vm-core` crate interprets it; `jit-core` specialises hot functions into `CIRInstr`
sequences for native code generation.

---

## Position in the stack

```
Source
  → Frontend (lexer → parser → type-checker → compiler)
  → IIRModule  ← this crate
  → vm-core (interpreter tier)
  → jit-core  (JIT specialiser)
  → CIRInstr → Backend (WASM / JVM / CIL / Intel 4004 / …)
```

---

## Core types

| Type | Description |
|------|-------------|
| `IIRModule` | Top-level container: functions + entry point + language tag + the source release it was compiled against (`release`, LANG84; `None` for languages without a release inventory) |
| `IIRFunction` | Named, parameterised sequence of `IIRInstr` |
| `IIRInstr` | One instruction: `op`, `dest`, `srcs`, `type_hint`, profiling fields |
| `Operand` | Instruction operand: `Var(name)`, `Int`, `Float`, `Bool`, or `Str` |
| `SlotState` | Per-instruction type-feedback slot (V8 Ignition–style) |
| `FunctionTypeStatus` | `FullyTyped` / `PartiallyTyped` / `Untyped` |

---

## Opcodes

Standard opcodes (handled by `vm-core`):

| Category | Opcodes |
|----------|---------|
| Constant load | `const` |
| Integer arithmetic | `add sub mul div mod neg` |
| Bitwise | `and or xor not shl shr` |
| Integer comparison | `cmp_eq cmp_ne cmp_lt cmp_le cmp_gt cmp_ge` |
| Control flow | `label jmp jmp_if_true jmp_if_false ret ret_void` |
| Register memory | `load_reg store_reg` |
| Flat memory / I/O | `load_mem store_mem io_in io_out` |
| Calls | `call call_builtin` |
| Type system | `cast type_assert` |
| Strings | `str_const str_len str_index str_concat str_slice str_eq str_cmp print_str` (LANG83 PR5a: `str_index`/`str_slice` trap `Trap.Bounds`, `str_concat` traps `Trap.Overflow` past the string ceiling; all three are side-effecting) |
| Exceptions (AOT00 T2, inert — no backend lowers these yet) | `throw catch landingpad` |
| Float math (ALGOL AL8) | `f64_sqrt f64_sin f64_cos f64_ln f64_exp f64_atan f64_tan f64_pow` |
| Conversions (LANG-FULL E8) | `int_to_real real_to_int_trunc real_to_int_floor` |
| LANG83 PR1b (lowered by every backend) | `i64_div_floor i64_mod_floor trap` |
| LANG83 PR4 overflow-checked arithmetic (lowered by every backend; trap `Trap.Overflow`) | `i64_add_ovf i64_sub_ovf i64_mul_ovf i64_neg_ovf` |

Type strings: `u8 u16 u32 u64 i8 i16 i32 i64 bool f32 f64 str void any`

Exception kind names (`exception_kind` module) are dotted paths, e.g. `"Trap.Bounds"`;
`catch "Trap"` catches any `Trap.*`, and `"*"` catches anything. The closed table a
LANG83 `trap` may name is the seven built-in leaves (`Trap.Bounds`, `Trap.Null`,
`Trap.DivZero`, `Trap.ConvRange`, `Trap.Overflow`, `Trap.User`,
`Trap.Unbound`), and nothing else; `trap_kind_id` gives each a stable, append-only
integer id (1–7). Every kind names a condition, not a language's exception class:
a compiler maps JavaScript's `ReferenceError` or Python's `NameError` onto
`Trap.Unbound` (id 7, called `Trap.ReferenceError` before LANG83 PR7d, which also
retired the never-used `LANGUAGE_TRAP_KINDS` table).


## The string ceiling (LANG83 PR5a)

A string is at most `STR_MAX_BYTES` = 2³⁰ − 64 bytes, the largest round value
below .NET's `System.String` limit. A module may lower it:

```rust
use interpreter_ir::{IIRModule, STR_MAX_BYTES};
let mut module = IIRModule::new("m", "iir");
assert_eq!(module.str_ceiling(), STR_MAX_BYTES); // `str_max_bytes: None`
module.str_max_bytes = Some(16);                  // e.g. a frontend budget, or a test
assert_eq!(module.str_ceiling(), 16);
```

Every backend reads `str_ceiling()` and makes `str_concat` raise
`Trap.Overflow` rather than build a longer string. `str_ceiling_errors()`
reports a `str_max_bytes` above `STR_MAX_BYTES` (`StrMaxBytes`) and a
`str_const` longer than the ceiling (`StrTooLong`); `validate()` includes
those errors, and every column calls `str_ceiling_errors()` itself before it
compiles or runs a module (#18800), so an over-long literal is refused
everywhere, never run. Unlike `release`, the field is part of the binary
wire format (format 1.2, written only when it is `Some`, #18800).

A string is bytes with no encoding (LANG83 PR5b). A `str_const` literal is an
`Operand::Str` (its UTF-8) or an `Operand::Bytes(Vec<u8>)` (any bytes, such as
Perl's `"\xff"`); `Operand::as_lit_bytes()` reads either, and the ceiling
measures either. `validate()` reports a `Bytes` operand anywhere but
`str_const`'s literal (`BytesOperand`).

## The standard operation registry (LANG83)

`op_registry::STANDARD_OPS` names every operation a frontend may emit and every
backend must lower or refuse — output builtins (`print_i64`, `putchar`,
`write_i64`), `print_str` and the string ops, arithmetic and comparison (since PR6c also the
non-trapping IEEE `f64_add` / `f64_sub` / `f64_mul` / `f64_div` / `f64_neg` and
the sign test `f64_signbit`; since PR7b the language-neutral float primitives
`f64_class`, `f64_digits` and `f64_exp10`, which give a float's class and its
shortest round-trip digits as integers), `f64` math,
conversions and `trap`. Each backend crate publishes an `OP_SUPPORT` table of
`OpSupport::{Lowered, Refused(reason)}` and checks it with
`op_registry::check_op_support_table`, so adding a registry op fails CI in every
backend until each one decides. `lang_aot::check_module_for` uses those tables to
refuse an unsupported op at compile time instead of miscompiling it.

```rust
use interpreter_ir::op_registry::{lookup, name_rule_violation, OpKind};

assert_eq!(lookup("write_i64").unwrap().kind, OpKind::Builtin);
// New names are type-first: a `div_` prefix would be captured by the native
// backends' prefix dispatch and silently compiled as truncating division.
assert!(name_rule_violation("div_floor").is_some());
```

There is no float writer. PR6a's `write_f64_py` / `write_f64_js` printed an `f64`
in Python's or JavaScript's layout; LANG83 PR7e removed them, because the IIR
names no source language. A compiler prints a float with a module-local helper
built from `f64_class`, `f64_digits`, `f64_exp10`, integer ops and `putchar`.
`op_registry::language_name_violation` keeps it that way: it splits a name on `_`,
`.`, `-` and camelCase boundaries and refuses a word that is a language token
(`py`, `js`, `ts`, `ruby`, `node`, …, ignoring trailing digits) or reads as an
exception class (`ReferenceError`). A test runs it over every registry
name and trap kind; vm-core and `lang-aot` run it over their builtins.

```rust
use interpreter_ir::op_registry::{language_name_violation, lookup};

assert!(lookup("write_f64_py").is_none());
assert!(language_name_violation("write_f64_py").is_some());
assert!(language_name_violation("Trap.ReferenceError").is_some());
assert!(language_name_violation("f64_digits").is_none());
```

### Dynamic values (LANG83 PR7f)

The `Dynamic` family is the representation a dynamically typed language's
values share: one tagged 64-bit word whose low three bits say what it is.

| Builtin | Meaning |
|---------|---------|
| `dyn_box_int n` / `dyn_unbox_int x` | an integer ⇄ its dynamic value (`n << 3`) |
| `dyn_tag x` | the tag number: 0 integer, 1 nil, 2 symbol, 3 false, 5 true, 7 pair |
| `dyn_pair_new a b` | a fresh, garbage-collected two-field pair |
| `dyn_pair_first p` / `dyn_pair_rest p` | a pair's fields (`p` must be a pair) |
| `dyn_is_pair x` / `dyn_is_nil x` | the pair and nil tests, as dynamic booleans |
| `dyn_nil` | nil |
| `dyn_symbol "name"` | the symbol a literal names |

They were the unregistered Lisp-vocabulary builtins `dyn_cons`, `dyn_car`,
`dyn_cdr`, `dyn_pair_p`, `dyn_null_p`, `make_nil` and `make_symbol`. The
names start with the `dyn_` dispatch prefix on purpose: the native backends'
`dyn_` arm, which calls the runtime's `__dyn_<name>`, is exactly their lowering
(`GRANDFATHERED_PREFIXED_NAMES`). Only the backends that link the tagged-word
runtime lower them (native x86-64 and AArch64, LLVM). The others hold dynamic
values structurally and refuse them with the shared
`op_registry::NO_TAGGED_WORD_RUNTIME` reason; `dyn_symbol` is refused
everywhere (`SYMBOLS_ARE_INTERNED_CONSTANTS`), since a symbol reaches the
tagged-word backends as an interned `const … : symbol`.

```rust
use interpreter_ir::op_registry::{lookup, OpFamily, OpKind};

let pair = lookup("dyn_pair_new").unwrap();
assert_eq!((pair.kind, pair.family, pair.arity), (OpKind::Builtin, OpFamily::Dynamic, 2));
assert!(lookup("dyn_cons").is_none()); // the pre-PR7f name
```

`opcodes::may_trap`, `opcodes::trap_kinds` and `opcodes::is_terminator` answer the
analysis questions the new ops raise; `trap`, `i64_div_floor`, `i64_mod_floor` and
the four `i64_*_ovf` ops count as side-effecting so dead-code elimination keeps
them. See
`code/specs/LANG83-iir-standard-operation-registry.md`.

---

## The verifier (LANG107 §2)

`verify(&module)` checks a module against every rule of LANG107 and returns typed
errors (`VerifyError`, one variant per failure, with a stable code such as
`IIR-V022`). It never panics and never repairs. `verify_portable(module)` is the
only way to make a `VerifiedModule<Portable>`, so a consumer that takes one
cannot be handed an unchecked module.

```rust
use interpreter_ir::{verify, verify_portable, IIRFunction, IIRInstr, IIRModule};

let mut module = IIRModule::new("m", "iir");
module.functions.push(IIRFunction::new("main", vec![], "void", vec![
    IIRInstr::new("ret_void", None, vec![], "void"),
]));
assert!(verify(&module).is_ok());
let proof = verify_portable(module).unwrap();
assert_eq!(proof.module().functions.len(), 1);
```

Among other things it refuses: duplicate labels, branches and calls to nothing,
wrong call arity, a variable that some path never assigns, a function that can
run off its end, unknown ops, and (for portable modules) back-end-only ops,
unregistered builtins and the `any` hint.

A string literal (`Operand::Str`) is never a value. `vm-core` would read it as a
string and compiled code as a register of that name, so it is accepted only as a
literal or a name: `str_const`, the `dyn_symbol` name, `trap`/`catch` kinds,
global names and closure or spawn function names. Make a string value with
`str_const` and pass the register.

The flow analysis has a budget per function and one for the whole module, so a
hostile module is refused (`LimitExceeded`) instead of running for long.

No consumer calls it yet (#22813 wires them in). To see which front ends emit
modules it would refuse, run `python3 code/scripts/iir_verify_corpus.py`.

`validate()` is older, returns strings and checks far less. It remains while its
callers migrate.

---

## Type-feedback profiling

`IIRInstr` carries a `SlotState` that `vm-core` updates at runtime:

```
Uninitialized → Monomorphic(T) → Polymorphic{T,U,…} → Megamorphic
```

Caps at 4 distinct types.  On the 5th new type the slot goes `Megamorphic` and
stops recording.  `jit-core` reads the slot to decide what specialised code to
emit.

---

## Binary serialisation

```rust
use interpreter_ir::serialise::{serialise, deserialise};

let bytes = serialise(&module);
let module2 = deserialise(&bytes).unwrap();
```

Format: `b"IIR\0"` magic, then a major and a minor version byte, little-endian.
The writer uses the oldest version that can hold the module: **1.1** (functions,
exports, imports) unless the module lowers its string ceiling, and **1.2** (1.1
plus a `0x12` section holding `str_max_bytes`) when it does (#18800), and **1.3**
when some `str_const` carries a raw-byte `Operand::Bytes` literal (operand kind
`5`: a `u32` length and the raw bytes; the ceiling section is then always
written, with a presence byte, and ends the stream; LANG83 PR5b). So a module without a ceiling or a raw-byte
literal serialises byte for byte as before. The reader accepts 1.0 to 1.3. Profiling fields and `release` are **not** serialised (they are
runtime-only state and provenance).

---

## Quick start

```rust
use interpreter_ir::module::IIRModule;
use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};

let fn_ = IIRFunction::new(
    "add",
    vec![("a".into(), "u8".into()), ("b".into(), "u8".into())],
    "u8",
    vec![
        IIRInstr::new("add", Some("r".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())], "u8"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u8"),
    ],
);
let mut module = IIRModule::new("calc.src", "tetrad");
module.add_or_replace(fn_);
assert!(module.validate().is_empty());
```

---

## Crate layout

```
src/
├── lib.rs          — crate root, re-exports
├── module.rs       — IIRModule (container)
├── function.rs     — IIRFunction + FunctionTypeStatus
├── instr.rs        — IIRInstr + Operand
├── opcodes.rs      — opcode category predicates + type helpers
├── op_registry.rs  — LANG83 standard operation registry + OpSupport
├── exception_kind.rs — exception kind names, trap-kind ids + kind_matches() (AOT00 T2, LANG83)
├── slot_state.rs   — SlotState (type-feedback)
└── serialise.rs    — binary encode / decode
```

---

## Tests

```
cargo test -p interpreter-ir
```

119 unit tests + 52 doctests, all green.

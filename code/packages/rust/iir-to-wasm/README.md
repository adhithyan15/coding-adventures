# iir-to-wasm

String variables written more than once use runtime handles even within one
basic block, so a later literal cannot replace an earlier read. Single-write
literals retain their folding path.

Computed substring bounds mark the result and downstream copies as runtime strings, preventing stale receiver literals from replacing live MOVE output.

Lowers an [`IIRModule`](../interpreter-ir/) directly to a
[`WasmModule`](../wasm-types/) **without going through the deprecated
`compiler-ir` layer**.

```text
IIRModule  (interpreter-ir)
    │
    ▼  validate_for_wasm()      — pre-flight check, returns Vec<String>
    │
    ▼  lower_iir_to_wasm()      — two-pass lowering, returns WasmModule
    │
    ▼  encode_module()          — binary encoding, returns Vec<u8>
                                  (via wasm-module-encoder)
```

## Why IIR → WASM directly?

The existing `ir-to-wasm-compiler` crate lowered `compiler_ir::IrProgram` — a
flat, single-function IR with no type information.  `IIRModule` is richer: it
has multiple functions, named variables, static type hints, and a full
arithmetic/comparison/bitwise operator set that maps cleanly to WASM's typed
numeric opcodes.  This crate exploits that richness without retrofitting it
through a deprecated intermediate.


## LANG83 PR5a — strings fail closed

Every string failure is a registered LANG83 trap, raised through the
`env.__trap` import before the module's `unreachable`:

| failure | sequence |
|---------|----------|
| `str_index` / `str_slice` out of range (literal or runtime path) | `i32.const 1; call $env.__trap; unreachable` (`Trap.Bounds`) |
| `str_concat` whose result would exceed the module's string ceiling (`IIRModule::str_ceiling`) | `i32.const 5; call $env.__trap; unreachable` (`Trap.Overflow`), checked as `u64(len a) + u64(len b) >u ceiling` before anything is allocated; a literal join past the ceiling is not folded, so the same run-time check raises it (#18800). `validate_for_wasm` refuses a `str_const` longer than the ceiling (`StrTooLong`) |

So a module that uses any of the three ops imports `env.__trap`, and every
host that runs one must provide it (this crate's string tests share one in
`tests/common/mod.rs`). `tests/lang83_pr5a.rs` covers every edge, including
`2³²` and `2³² + 1`, in a literal and an opaque form.

## Array allocation fails closed

`alloc_array` checks the element count before it sizes the block (#23007):

| count | sequence | host reports |
|-------|----------|--------------|
| negative | `i32.const 1; call $env.__trap; unreachable` | `trap: Trap.Bounds` |
| above `(i64::MAX - 8) / elem_size`, or memory cannot grow that far | `call $env.__heap_limit_exceeded; unreachable` | `ending: HeapLimitExceeded` |

A WASM module has no stderr, so the host prints the line. The second case is a
budget ending, not a trap (LANG107 E7a): it has no trap kind id. A module that
uses `alloc_array` imports both functions, and a host that runs it must provide
them (see `runtime_with_reports` in `tests/common/mod.rs`).

A module with runtime strings but no `alloc_array` or `alloc_bytes` does not
import `env.__heap_limit_exceeded`; running out of memory there is still a bare
`unreachable`.

## Byte buffers

`alloc_bytes size` returns the handle of an `[i64 length][byte 0][byte 1]…`
block taken from the same bump pointer as arrays and runtime strings, so no two
of them overlap (#23049). The size is checked like an `alloc_array` count with a
1-byte element: negative traps `Trap.Bounds`; above `i64::MAX - 8`, or more than
memory can grow to, ends `HeapLimitExceeded`. A module that uses `alloc_bytes`
imports `env.__trap` and `env.__heap_limit_exceeded`.

`load_byte` / `store_byte` check the whole 64-bit index against the buffer's
length before narrowing it to an address: outside `0 <= idx < length` (so also
`2^32 + k`) traps `Trap.Bounds`. The raw `load_mem` /
`store_mem` ops take absolute addresses and are not allocated or checked here.

## Features

- **Full numeric type support**: `u4/i8/i16/i32/u8/u16/u32/bool → i32`,
  `i64/u64 → i64`, `f32 → f32`, `f64 → f64`.
- **Float constants supported** (unlike the BEAM backend): `f64.const` is
  emitted for `Operand::Float` and `f32.const` for narrower floats.
- **All arithmetic and bitwise ops**: add, sub, mul, div, rem, and, or, xor,
  shl, shr, for all numeric types. **Narrow-width results wrap mod-2ⁿ**
  (LANG-FULL E2): narrow **unsigned** integers (`u4`/`u8`/`u16`/`u32`) ride the
  **i64 register model** — i64 locals and `i64.*` ops over their i64-slot
  operands — and the result is masked with `i64.const <mask>; i64.and`, so
  `200u8+100u8=44` and `~0u8=255`. Computing wide and masking the *value* (not
  typing the op narrow) is operand-width-agnostic: it works whatever width the
  operands arrive at — crucial because real frontends (Nib, …) carry every
  `const`/`let` as `i64` and put the narrow width only on the op. This matches
  the vm-core/jit-core/LLVM/native backends. *(v0.15.0 replaced the earlier
  i32-op-plus-`i32.and` approach, which trapped over i64 operands.)*
- **All comparison ops**: eq, ne, lt, le, gt, ge (signed and unsigned variants
  where applicable).
- **Function calls**: `call` instructions are lowered to WASM `call`
  opcodes with the correct function index.
- **Control flow**: dispatch-loop pattern for functions with labels and jumps;
  plain linear emission for straight-line functions. Branch conditions are
  width-correct: an `i32` guard tests directly / via `i32.eqz`, an `i64` guard
  (a widened Brainfuck cell) via `i64.eqz` (v0.13.0).
- **Byte-tape memory (v0.13.0 — Brainfuck)**: `alloc_bytes` (a length-prefixed
  buffer off the shared bump pointer), `load_byte` (`i32.load8_u` + `i64.extend_i32_u`), `store_byte`
  (`i32.wrap_i64` + `i32.store8`), plus the `env.putchar`/`env.getchar` host
  imports for `.`/`,`. Byte width lives only at the tape boundary; registers in
  between are uniform `i64`. This is the wasm sibling of the LLVM byte-tape
  lowering, so **Brainfuck runs on wasm** (LANG-MATRIX LM-W Brainfuck).
- **Bounds-checked arrays (v0.16.0 — LANG-FULL E5)**: the *static* array model in
  linear memory. A synthetic mutable `i64` global `__array_bump` hands each
  `alloc_array` a fresh `[i64 length][elem 0][elem 1]…` region (the handle is the
  block's byte offset); `array_get`/`array_set` emit an **explicit** unsigned
  bounds check `idx >=u len` (`i64.ge_u`) → `if … unreachable` (the wasm trap, since
  there is no managed runtime to bounds-check for it) then an `i64.load`/`i64.store`
  (or `f64`) at `wrap(handle)+idx*elemsize` offset 8; `array_len` reads the header.
  The wasm sibling of the LLVM `@calloc` + `icmp uge` + `llvm.trap` lowering. `i64`
  and `f64` elements (the ALGOL `integer`/`real` arrays), plus **`str` elements**
  (v0.36.0 — E4d-BA-arr, BASIC `DIM A$(n)`): a 4-byte `i32` handle per element
  (`i32.load`/`i32.store`, 4-byte stride), each an E4-dyn runtime string block
  offset. A folded str literal stored via `array_set` is promoted to a runtime
  block handle so the element holds a real offset rather than an uninitialised `0`.
- **String literal foothold (v0.23.0 — LANG-FULL E4 / BA4)**: `str_const` writes
  the literal's bytes (any bytes, from a `Str` or a raw-byte `Operand::Bytes`,
  since LANG83 PR5b) into a linear-memory data segment and stores the
  byte pointer in an `i32` local; `print_str` calls the host import
  `env.__print_str(ptr,len)`. `str_len` over a direct literal materialises that
  literal's byte count as an integer constant, `str_eq` over two direct literals
  materialises byte equality as `1`/`0`, `str_cmp` materialises `-1`/`0`/`1`
  from byte ordering, and literal `str_concat` creates another
  data entry for the combined bytes. Literal `str_slice` derives another data
  entry for a constant byte range. `str_index` over a direct literal emits a
  guarded `i32.load8_u` from the same data segment. This covers BASIC
  `PRINT "HELLO"` plus Twig `(string-length "HELLO")` and
  `(string-ref "ABC" 1)`, `(string=? "HELLO" "HELLO")`,
  `(string<? "ALPHA" "BETA")`, and
  `(string-length (string-append "AB" "CDE"))`, plus
  `(string-ref (substring "ABCDE" 1 4) 1)`; non-literal string values still fail
  closed until the full byte-string runtime lands.
- **Runtime (branch-selected) strings (v0.29.0 — LANG-FULL E4-dyn E4d-3)**: a
  string variable assigned by `str_const` in **more than one basic block** is
  chosen by control flow, so it cannot fold to one literal. Such a variable is
  promoted to carry an i32 **handle** = the byte offset of a length-prefixed
  block `[i32 len (little-endian)][bytes]` in linear memory. `str_const` of a
  promoted var stores its block offset; `print_str` reads the length back with
  `i32.load` at the handle and passes `handle + 4` + that length to
  `env.__print_str(ptr, len)`. This is the wasm sibling of the LLVM `inttoptr` +
  `load` + `getelementptr … i64 8` runtime path (E4d-2), and lets
  `10 INPUT N … 30 LET A$="LO" … 50 LET A$="HI" … 60 PRINT A$` print the branch's
  string at run time. Single-assignment (and straight-line-reassigned) strings
  keep the folded literal fast path unchanged. **Over runtime (non-folded)
  operands** (E4d-3b): `str_len` reads the header length with `i32.load`;
  `print_str` reads it to pass `(handle + 4, len)`; `str_concat` bump-allocates a
  fresh `[i32 len][bytes]` block and `memory.copy`s both runs into it; `str_eq`
  calls the self-contained in-module `$__str_eq(i32,i32)->i32` helper (a length
  check + byte-compare loop); and **`str_cmp` (v0.39.0)** calls the sibling
  `$__str_cmp(i32,i32)->i32` helper — a shared-prefix scan (`i32.load8_u`, unsigned)
  with a length tiebreak returning `-1`/`0`/`1`, byte-identical to the folded
  `left.bytes.cmp(&right.bytes)` path — sign-extended to `i64` when the result slot
  is 64-bit; and **`str_slice` (v0.40.0)** bump-allocates a fresh `[i32 len]
  [bytes]` block and `memory.copy`s the source's `[start, end)` run into it (the
  same shape as runtime `str_concat`), with a bounds trap unless
  `0 ≤ start ≤ end ≤ len` (unsigned compares; each `i64` offset is checked
  against the length *before* it is `i32.wrap`ped), and
  **`str_index` (v0.41.0)** reads the source's header length for the bounds
  trap (`idx >=u len`) and loads the byte with `i32.load8_u(handle
  + 4 + idx)` (skipping the header; the literal path loads `offset + idx` with no
  header) — read-only, so no bump-alloc. This **closes the E4d-3b runtime string
  surface**: every `str_*` op now has a runtime path over promoted operands.
- **One representation per string variable (v0.47.0)**: the compile-time literal
  table is keyed by *destination variable*, last-writer-wins — exact only while
  every write to a variable folds. A variable that ever holds a **runtime**
  string (a `call` result, a parameter, `input_str`, a `global_load`, an
  `array_get`, or anything derived from one) therefore gets **no** literal entry
  at all, not even from a `str_const` that writes it earlier: it carries a
  `[i32 len][bytes]` handle everywhere and every reader takes the runtime path.
  Before this, ALGOL's `string s; … s := pick(1)` left the declaration's empty
  initialiser in the table, so `str_eq`/`str_len`/`print_str` silently answered
  from the dead `""` and the non-foldable `str_concat` never even ran.
- **Growable linear memory (v0.45.0 — Twig GC completion, Part 3 stage 1)**:
  every bump-allocation site (`alloc_array`, runtime `str_concat`, runtime
  `str_slice`, `call_builtin "input_str"`) calls a shared, in-module
  `$__ensure_capacity(needed_end: i64)` helper before writing, which emits a
  real `memory.grow` when the requested offset would exceed the module's
  current page count. The declared memory's `max` comes from
  `IIRWasmConfig::max_memory_pages` (default `1024` pages = 64 MiB, clamped
  to the WASM spec's `65536`-page ceiling), not the old hardcoded single
  page — so a program whose string/array data crosses 64 KiB now grows
  memory and keeps running instead of trapping on the first out-of-page
  write. The cap stays configurable rather than jumping straight to the
  full 4 GiB ceiling because this allocator never frees (reclamation — a
  free-list allocator + a conservative collector over this same linear
  memory — is a separate, larger follow-up); see
  `AOT00-T1x-wasm-linear-memory-growth.md`.
- **All functions exported**: every function in the IIR module is exported by
  name so host runtimes can invoke them.

## Quick start

```rust
use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};
use iir_to_wasm::{validate_for_wasm, lower_iir_to_wasm, IIRWasmConfig};
use wasm_module_encoder::encode_module;

// Build a simple add(a: i32, b: i32) -> i32 function.
let fn_ = IIRFunction::new(
    "add",
    vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
    "i32",
    vec![
        IIRInstr::new("add", Some("v0".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
        IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "i32"),
    ],
);
let module = IIRModule {
    name: "calc".into(),
    functions: vec![fn_],
    entry_point: Some("add".into()),
    language: "test".into(),
};

// Validate first.
let errors = validate_for_wasm(&module);
assert!(errors.is_empty());

// Lower to WasmModule.
let config = IIRWasmConfig::new("calc");
let wasm_module = lower_iir_to_wasm(&module, &config).unwrap();

// Encode to bytes.
let bytes = encode_module(&wasm_module).unwrap();
assert!(bytes.starts_with(b"\x00asm"));
```

## File structure

```
iir-to-wasm/
├── Cargo.toml
├── BUILD                 # cargo test -p iir-to-wasm
├── CHANGELOG.md
├── README.md
└── src/
    ├── lib.rs            # Public API + module doc
    ├── validate.rs       # Pre-flight validation
    ├── lower.rs          # IIRWasmConfig, IIRWasmError, lower_iir_to_wasm
    └── codegen.rs        # WASM binary encoding helpers
tests/
└── test_backend.rs       # 40+ integration tests
```

## Validation errors

| Error | Condition |
|-------|-----------|
| `EmptyModule` | Module has no functions |
| `EmptyFunction` | A function has no instructions |
| `ClosureOpcode` | op is `alloc_closure` or `call_closure` — closures require the BEAM backend |
| `UntypedInstruction` | `type_hint` is `"any"` or `"polymorphic"` |
| `UnsupportedType` | `type_hint` is `"str"` or starts with `"ref<"` |
| `UnsupportedOp` | op is `io_in`, `cast`, or `safepoint` (and `call_builtin` with a non-whitelisted name). Note: `alloc`/`field_load`/`field_store`/`is_null` are accepted for `ref<LispyPair>`; `box`/`unbox` are accepted and lower to WasmGC `ref.i31`/`i31.get_s` (LANG77 L3b-3a); `io_out`/`global_*`/`load_mem`/`store_mem` and the byte-tape ops `alloc_bytes`/`load_byte`/`store_byte` (v0.13.0) are supported |

Mutable globals preserve their IIR scalar representation: strings use `i32`
linear-memory handles, floating-point globals use `f32` or `f64`, and integer
and array-handle globals use `i64`.

> **LANG35 note**: `alloc_closure` and `call_closure` (LANG34/LANG35 first-class
> closure opcodes) are BEAM-only.  Using them in a WASM module returns a clear
> `ClosureOpcode` error rather than the generic `UntypedInstruction` message.

## Relationship to other crates

| Crate | Role |
|-------|------|
| `interpreter-ir` | Provides `IIRModule`, `IIRFunction`, `IIRInstr`, `Operand` |
| `wasm-types` | Provides `WasmModule`, `FuncType`, `FunctionBody`, `ValueType`, `Export`, `ExternalKind` |
| `wasm-module-encoder` | Serialises `WasmModule` to raw `.wasm` bytes |
| `wasm-leb128` | Unsigned LEB128 encoding for WASM integer immediates |
| `codegen-core` | Shared code-generation infrastructure (optional in v1) |


## Runtime concatenation operand aliasing (VM-056)

Runtime string concatenation preserves both source handles until all lengths
and bytes have been read, then assigns the destination. This supports a
result local that is also the left operand, right operand or both. Executable
regressions compare complete output for all three cases; COBOL INSPECT
replacement adds five seven-backend conformance programs.

## Runtime substring operand aliasing (VM-057)

The same hazard existed in runtime `str_slice`: the destination local was
assigned the fresh block's handle before the header write and the
`memory.copy` that reads the source's bytes, so a destination that aliases
the source (the wasm local for a variable name is shared by every write to
that name) copied from its own new, uninitialized block instead of the
original bytes. Fixed the same way as VM-056 — address the fresh block
through the not-yet-advanced bump global while both writes still need the
source local, and assign the destination only after the last read. COBOL's
`STRING <item> DELIMITED BY SIZE INTO <same item>` reaches this exact shape
(a lone sending field is used as its own concatenation with no intermediate
temporary), and is now a direct regression alongside the destination-aliases-
source unit test.

FLOW-MATIC WASM EOF (VM-039b): modules using `input_more` import
`env.__input_more() -> i64`. Hosts must return 1 when input remains and 0
at EOF without consuming the next field. The peek and `env.__input_i64`
reader must share the same input stream; repeated peeks must be stable.
The matrix exercises the four native/LLVM input programs on WASM as well.

## LANG83 operation support

`iir_to_wasm::op_support::op_support(name)` (and `OP_SUPPORT`) is this backend's answer,
`Lowered` or `Refused(reason)`, for every operation in the
[LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) standard registry
(`interpreter_ir::op_registry::STANDARD_OPS`). "Lowered" means `lower_iir_to_wasm` emits WebAssembly for the op. `lang-aot` refuses a
module that uses a refused op at compile time, with a typed error. Since LANG83 PR1b this backend also lowers `write_i64` (`env.__write_i64`),
`i64_div_floor`/`i64_mod_floor` (explicit zero / `MIN / -1` checks, then a
floor fix-up) and `trap` (`env.__trap(kind_id)` then `unreachable`). LANG83 PR4 adds
`i64_add_ovf`/`i64_sub_ovf`/`i64_mul_ovf`/`i64_neg_ovf`. WASM has no overflow flag
and no wide multiply, so overflow is computed from the operands: a sign test for
add/sub, `a == MIN` for negation, and for multiply a `-1 × MIN` guard followed by
`a != 0 && (a * b) / a != b`. Each failing test calls `env.__trap(5)`
(`Trap.Overflow`) then `unreachable`.

LANG83 PR6a added in-module functions that compute the shortest round-trip digits of a double (Burger–Dybvig over big integers in a scratch region reserved after the static data; see `src/lang83_f64.rs`), first behind the float writers `write_f64_py` / `write_f64_js` (`$__iir_write_f64`), which printed Python's `repr` or JavaScript's `toString` layout through `env.putchar`. LANG83 PR7e removed the writers and their three printing helpers, because a backend may not carry a language's layout; a `call_builtin` of either is now refused. The digit core stays, behind the PR7b ops below.

LANG83 PR6c adds the non-trapping IEEE `f64_add`/`f64_sub`/`f64_mul`/`f64_div`/`f64_neg` → `f64.add` … `f64.neg`, and `f64_signbit` → `i64.reinterpret_f64; i64.const 63; i64.shr_u`.

LANG83 PR7b adds `f64_class` (inline: reinterpret, mask, three `i64` compares summed) and `f64_digits` / `f64_exp10` → calls of two in-module `(f64) -> i64` wrappers around that digit core. The ten helpers write nothing, so a module that only asks for digits imports nothing for them.
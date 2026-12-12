# iir-to-beam

**IIR → BEAM bytecode backend** — lowers an `IIRModule` (from the
`interpreter-ir` crate) directly to a `BEAMModule` (from the `ir-to-beam`
encoder) **without going through the deprecated `compiler-ir` layer**.

Character output saves live values in Y slots and reserves its list cell with
only the character in x0 visible to garbage collection. Future or clobbered
X registers are excluded from that root set.

BEAM13 also uses one initialized Y slot for a value needed between imported
calls inside a single lowered instruction: the ETS table in `array_set`, the
function atom in `call_closure`, or the declared length in ETS `alloc_array`.
Those paths share the slot because their lifetimes do not overlap.

## Overview

```
IIRModule                              ← interpreter-ir crate
   │
   ▼  validate_for_beam()
   │  Returns Vec<String> of errors; empty = safe to lower.
   │
   ▼  lower_iir_to_beam()
BEAMModule                             ← ir-to-beam encoder types
   │
   ▼  encode_beam()
Vec<u8>   (.beam file ready to load into Erlang/OTP)
```

The `compiler-ir` crate represents a flat, low-level machine IR (registers are
plain integers, there is only one function, types are not tracked).
`interpreter-ir` (IIR) is richer: it carries named variables, static type hints,
multiple functions with parameters, labels, and comparison operators.  This crate
bridges that richer world to BEAM without any loss of information through a
deprecated intermediate.

## Why IIR → BEAM directly?

BEAM is a **register machine** like IIR, not a stack machine like JVM or WASM.
The mapping is natural:

| IIR concept | BEAM concept |
|-------------|-------------|
| Named variable | x-register (allocated by a simple scan) |
| `const` instruction | `move {i,val} {x,reg}` |
| `add`/`sub`/etc. | `gc_bif2 erlang:+/2 …` |
| `cmp_eq` | synthesized via `is_eq_exact` + two `move` + label |
| `label` | `{label, {u,N}}` |
| `jmp_if_true` | `is_eq_exact` (branch if false) + `jump` |
| `call fn` | move args to x0…xN, `call`, move x0 to dest |

## Quick start

```rust
use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};
use iir_to_beam::{validate_for_beam, lower_iir_to_beam, IIRBeamConfig, encode_beam};

// Build a module with one function: add(a: i32, b: i32) -> i32
let fn_ = IIRFunction::new(
    "add",
    vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
    "i32",
    vec![
        IIRInstr::new("add", Some("result".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
        IIRInstr::new("ret", None,
            vec![Operand::Var("result".into())], "i32"),
    ],
);
let module = IIRModule {
    name: "mymod".into(),
    functions: vec![fn_],
    entry_point: Some("add".into()),
    language: "tetrad".into(),
};

// Step 1 — validate
let errors = validate_for_beam(&module);
assert!(errors.is_empty(), "validation errors: {:?}", errors);

// Step 2 — lower
let config = IIRBeamConfig::new("mymod");
let beam_module = lower_iir_to_beam(&module, &config).unwrap();

// Step 3 — encode to bytes
let bytes = encode_beam(&beam_module);
assert_eq!(&bytes[0..4], b"FOR1");
```

## Supported opcodes

| IIR op | BEAM emission |
|--------|---------------|
| `const` (Int) | `move {i,val} {x,rd}` |
| `const` (Bool) | `move {i,0or1} {x,rd}` |
| `const` (Float, `f64`) | `move {literal,idx} {x,rd}` — module `LiteralPool` (BEAM03) |
| `add` | `gc_bif2 erlang:+/2` (int or float — already polymorphic) |
| `sub` | `gc_bif2 erlang:-/2` (int or float — already polymorphic) |
| `mul` | `gc_bif2 erlang:*/2` (int or float — already polymorphic) |
| `div` (i64) | `gc_bif2 erlang:div/2` |
| `div` (f64) | `gc_bif2 erlang:'/'/2` (BEAM03/VM-D034 — `erlang:div/2` traps on a float operand) |
| `mod` | Runtime `is_integer` checks; integer zero raises `Trap.DivZero`, otherwise `gc_bif2 erlang:rem/2` (non-integers retain `badarith`; no f64 source case) |
| `int_to_real` | `gc_bif1 erlang:float/1` (BEAM03) |
| `real_to_int_trunc` | `gc_bif1 erlang:trunc/1` (BEAM03) |
| `neg` | `gc_bif1 erlang:-/1` (int or float — already polymorphic; proven for f64 in the BEAM03 continuation slice) |
| `f64_pow` | `call_ext math:pow/2` (BEAM03 continuation — NOT a guard BIF, so not `gc_bif2`) |
| `f64_sqrt` | `call_ext math:sqrt/1` (VM-LOOP-24 — NOT a guard BIF, so not `gc_bif1`) |
| `f64_sin` | `call_ext math:sin/1` (VM-LOOP-24) |
| `f64_cos` | `call_ext math:cos/1` (VM-LOOP-24) |
| `f64_ln` | `call_ext math:log/1` (VM-LOOP-24 — natural log; BASIC's `LOG`) |
| `f64_exp` | `call_ext math:exp/1` (VM-LOOP-24) |
| `f64_atan` | `call_ext math:atan/1` (VM-LOOP-24) |
| `f64_tan` | `call_ext math:tan/1` (VM-LOOP-24) |
| `real_to_int_floor` | `gc_bif1 erlang:floor/1` (VM-LOOP-24 — UNLIKE the `f64_*` row above, `erlang:floor/1` IS a guard BIF) |
| `and` | `gc_bif2 erlang:band/2` |
| `or`  | `gc_bif2 erlang:bor/2` |
| `xor` | `gc_bif2 erlang:bxor/2` |
| `not` | `gc_bif1 erlang:bnot/1` |
| `shl` | `gc_bif2 erlang:bsl/2` |
| `shr` | `gc_bif2 erlang:bsr/2` |
| `cmp_eq` | `move 0 rd; is_eq_exact → synth; move 1 rd; label synth` |
| `cmp_ne` | `move 0 rd; is_ne_exact → synth; move 1 rd; label synth` |
| `cmp_lt` | `move 0 rd; is_lt(r1,r2) → synth; move 1 rd; label synth` |
| `cmp_le` | `move 0 rd; is_ge(r2,r1) → synth; move 1 rd; label synth` |
| `cmp_gt` | `move 0 rd; is_lt(r2,r1) → synth; move 1 rd; label synth` |
| `cmp_ge` | `move 0 rd; is_ge(r1,r2) → synth; move 1 rd; label synth` |
| `label` | `{label {u,N}}` |
| `jmp` | `{jump {f,N}}` |
| `jmp_if_true` | `is_eq_exact(cond,0) → fall; jump target; label fall` |
| `jmp_if_false`| `is_ne_exact(cond,0) → fall; jump target; label fall` |
| `ret` | `move {x,r} {x,0}; return` |
| `ret_void` | `return` |
| `call` | move args to x0…; `call {u,arity} {f,entry}`; move x0 → dest |
| `load_reg` | `move {x,v} {x,rd}` |
| `store_reg` | `move {x,src} {x,v}` |
| `type_assert` | nop (erased at lowering time) |
| `alloc_bytes` / `alloc_array` (not `array<f64>`/`array<str>`) | `call_ext atomics:new/2` — fixed-size, 64-bit-integer-only mutable array |
| `alloc_array` (`array<f64>` or `array<str>`) | Save `N` in a Y stack slot across `call_ext ets:new/2` (BEAM04/BEAM06 — `:atomics` cannot hold floats or strings; no size argument, `:ets` grows dynamically), then reload it for `test_heap`/`put_list` pairing the table with its declared length as `[Tab \| N]` (BEAM10/11) |
| `store_byte` / `array_set` (not f64/str) | `idx+1` (`gc_bif2 erlang:+/2`), `call_ext atomics:put/3` (`store_byte` additionally masks the value `band 255`) |
| `array_set` (f64 or str) | `get_list` recovering table and declared length; guard that `idx` is an integer with `0 <= idx < N`, then `put_list [Idx,Val]`, root the table in Y across `call_ext erlang:list_to_tuple/1`, reload it for `call_ext ets:insert/2` (BEAM12/13 — no `+1`, `:ets` is not 1-indexed; identical for both element types) |
| `load_byte` / `array_get` (not f64/str) | `idx+1` (`gc_bif2 erlang:+/2`), `call_ext atomics:get/2` |
| `array_get` (f64 or str) | `get_list` recovering table and declared length; guard `0 <= idx < N`, then `call_ext ets:lookup_element/4` with `0.0` or `[]` as the default for an unwritten cell (BEAM11) |
| `array_len` (`array<i64>`) | `call_ext atomics:info/1`, `call_ext maps:get/2` (BEAM10 — `atomics:new/2` is fixed-size so `info` reports the *declared* extent; there is no `atomics:size/1` and this backend emits no map opcodes, so the `size` key is projected with an ordinary `call_ext`) |
| `array_len` (`array<f64>` or `array<str>`) | `get_list` taking the handle's tail — no call at all (BEAM10 — and **never** `ets:info/2`, which counts *inserted entries*: a ten-element array with three cells written would report `3`) |

| `global_store` | `call_ext erlang:put/2` (process dictionary; BEAM08/#15332 — was `gc_bif2`, wrong: `put/2` is not a guard-safe BIF) |
| `global_load` | `gc_bif1 erlang:get/1` |
| `io_out` | `gc_bif1 erlang:display/1` |
| `alloc_closure` | `put_list` chain: `[fn_atom \| cap0, cap1, …]` |
| `call_closure` | `get_list` + `erlang:'++'`/2 + `erlang:apply/3`, with the function atom rooted in Y between calls |
| `str_len` | `gc_bif1 erlang:length/1` |
| `str_index` | `idx+1` (`gc_bif2 erlang:+/2`), then `call_ext lists:nth/2` |
| `call_builtin "putchar"` | `put_list` one char, `call_ext io:put_chars/1` |
| `call_builtin "print_i64"` | `gc_bif1 erlang:display/1` |
| `call_builtin "pair?"/"equal?"/"not"` | McCarthy predicates — `is_nonempty_list`/`is_eq_exact` 0/1 synthesis |
| `call_builtin "input_i64"` (BASIC `INPUT X`) | `call_ext io:get_line/1`, then `call_ext string:to_integer/1` — `0` on EOF or parse failure (BEAM07) |
| `call_builtin "input_str"` (BASIC `INPUT A$`) | `call_ext io:get_line/1`, then `call_ext string:trim/3` (strip one trailing `"\n"`) — `""` on EOF (BEAM07) |
| `call_builtin "input_more"` (FlowMatic `READ-ITEM` EOF peek) | one-line lookahead cached in the process dictionary (`erlang:get/1`/`erlang:put/2` via `call_ext`); `0`/`1` (BEAM07) |

## Closure encoding (LANG35)

Closures are represented as BEAM cons-cell lists:

```
Handle = [FnAtom | [Cap0, Cap1, …]]
```

- **`alloc_closure(Str("__lambda_0"), cap0, cap1)`** → builds the list via
  right-fold `put_list` instructions.  Zero captures → `[fn_atom | []]`.
- **`call_closure(handle, arg0, arg1)`** →
  1. `get_list` splits handle into `fn_atom` and `caps`.
  2. `erlang:'++'(caps, [arg0, arg1])` builds the full argument list.
  3. `erlang:apply(Module, fn_atom, combined_args)` performs the dynamic call.

Both `erlang:'++'`/2 and `erlang:apply/3` are registered as BIF imports.

## Unsupported (validation rejects)

`io_in`, `cast`, `load_mem`, `store_mem`, `alloc`,
`box`, `unbox`, `field_load`, `field_store`, `is_null`, `safepoint`, and any
instruction with `type_hint` of `"any"`, `"polymorphic"`, or unsupported
`"str"`/`"ref<…>"` shapes. `call_builtin` is supported ONLY for the exact
name set in the table above (`putchar`/`print_i64`/`pair?`/`equal?`/`not`/
`input_more`/`input_i64`/`input_str`) — any other builtin name is rejected.
The supported string subset is `str_const` (any literal bytes, `Str` or
raw-byte `Operand::Bytes`, since LANG83 PR5b), `str_concat`, `str_slice`, `str_len`, `str_index`, `str_eq`,
`str_cmp`, `print_str`, `array_set`/`array_get` (BEAM06 — a `str`-typed
array element read/write), and ordinary call/return/move transport,
represented as proper Erlang character lists. `str_slice`'s `[start, end)` bounds lower to
`lists:sublist(List, start+1, end-start)` (BEAM's `lists:sublist/3` is
1-indexed and takes a count, not an end offset). `sublist` alone is more
lenient than `str_slice`'s documented contract (trap when
`start < 0 || end < start || end > length(source)`, matching every other
backend's `str_slice` — see `vm-core::dispatch::handle_str_slice`): an
in-range `start` with an `end` past the source length silently returns a
SHORT result instead of raising. The lowering therefore checks all three
predicates explicitly (`erlang:length/1` via `gc_bif1`, then `is_ge` branches
reusing the same label-synthesis pattern as `cmp_*`), after an
`is_integer` test on both offsets, and calls `erlang:error('Trap.Bounds')`
(LANG83 PR5a; it was `badarg`) on any violation, before `sublist` ever runs.
`str_index` lowers `idx` to `lists:nth(idx+1, source)`, behind the same
guards: `is_integer`, `idx >= 0`, `idx < length(source)`, failing to
`erlang:error('Trap.Bounds')`. (`lists:nth` would fail on its own, but with
`function_clause`, which names no kind.) `str_concat` checks
`length(A) + length(B)` against the module's string ceiling before `++` and
raises `'Trap.Overflow'` past it. `validate_for_beam` refuses a `str_const`
longer than the ceiling, and a ceiling above `STR_MAX_BYTES` (#18800).

A float `const` is now accepted **only** with `type_hint == "f64"` (BEAM03 —
see the opcode table above and `code/specs/BEAM03-float-lowering.md`); any
other type_hint on a float const (e.g. a stray `"f32"`, which no current
frontend emits) is still rejected, since BEAM integer/immediate arithmetic
cannot hold an IEEE-754 double without boxing and this backend only
implements the one float width every frontend actually uses. General f64
division by zero is a known, deliberately out-of-scope gap: real Erlang
floats cannot represent IEEE-754 Inf/NaN at all (confirmed: `X/0.0` traps
`badarith`, and the ETF decoder itself refuses a non-finite float bit
pattern), so `div`(f64) traps on a zero divisor rather than returning
`±inf`/`NaN` like every other backend's `fdiv` — not reachable by the rows
promoted with BEAM03 (every divisor there is a nonzero compile-time
constant), but real for a future program with a runtime-zero divisor. See
`BEAM03-float-lowering.md` §6 for the two directions a future slice could
take (accept the divergence vs. emulate IEEE-754 with a sentinel
representation) — left open, not guessed at.

`array_set`/`array_get`/`alloc_array` with `type_hint == "f64"`/
`"array<f64>"` use `:ets` instead of the `:atomics` module every other
array/tape op uses (BEAM04 — see the opcode table above and
`code/specs/BEAM04-float-array-representation.md`): `:atomics` is a
fixed-size array of 64-bit INTEGERS ONLY, so it cannot hold a float value at
all (confirmed: `atomics:put(Ref, I, 40.0)` traps `badarg` on real `erl`).
`:ets` stores arbitrary terms natively and needs zero new BEAM opcodes — a
bit-reinterpretation approach that kept `:atomics` was researched and
rejected because it needs three entirely new opcode families
(`bs_create_bin`, `bs_start_match4`/`bs_match`, `test bs_get_float2`) this
backend has never implemented, versus `:ets`'s `call_ext`/`put_list`-only
shape. BEAM11 closes the old unset-read limitation without populating N
table entries: `array_get` supplies a typed default and checks the declared
extent before the lookup.

**BEAM10 update — this is now reachable.** It was previously described here
as unreachable because every BEAM04-promoted row writes every cell it later
reads. That remains true of promoted rows, but it was never the whole story:
ALGOL's `emit_array_value_copy` reads every element of the *source* array
when one is passed by value, and an ALGOL source array may be sparsely
written. Implementing `array_len` let those programs get far enough to hit
it — six ALGOL corpus programs trapped this way, each passing a sparse
multi-dimensional `real`/`string` array by value, where previously they
refused to compile at all. BEAM11 adds an O(1) defaulted read with explicit
bounds checks. The older O(n) pre-population proposal was not needed.

BEAM10 makes an ets-backed array handle the **pair `[Tab | N]`** rather than a
bare table identifier, and that shape was arrived at the hard way. Storing the
length inside the table under a reserved key needed `erlang:list_to_tuple/1` —
a second `call_ext` — with the table parked in a scratch register above `live`,
which is not a GC root. An ets tid is a heap-allocated magic reference, so a
collection inside that call left the parked copy dangling: `size_object: bad
tag`, intermittently, on macOS CI only, after passing Linux CI and the full
local suite. The same reserved key was also forgeable from crafted IIR.

A `put_list` needs no call, so nothing is parked across anything, and there is
no in-table key to forge. `array_len` then costs one `get_list` instead of a
`call_ext`.

The `$lang_vm_` atom prefix is **reserved**, and `validate_for_beam` rejects
any source-supplied name that uses it (module name, function names, and the
leading `Operand::Str` of `global_load`/`global_store`/`alloc_closure`/`call`;
`str_const` is exempt, since its operand is a string literal that lowers to a
character list, never an atom). Two pieces of compiler-maintained state live
under that prefix — BEAM07's stdin lookahead cache and BEAM10's array-length
key — and without the check a crafted module could name either and overwrite
it. `alloc_closure` interns its function name as an atom and `field_load` lifts
it back out as an ordinary value, so an atom can become program data; the
`global_store` case needs no indirection at all.

BEAM10 adds `array_len`, which is harder than it looks because the two
substrates above answer "how long are you?" differently and only one can
answer at all. It also cannot dispatch the way `array_get`/`array_set` do:
their `type_hint` is the *element* type, while `array_len`'s is `"i64"`, the
type of the length it produces. Runtime dispatch is impossible too — both
`atomics:new/2` and `ets:new/2` return references, so `is_reference/1` cannot
separate them (confirmed on real `erl`). The substrate therefore comes from a
per-function map built from each handle's *defining* instruction and from
`IIRFunction::params`; a handle the map cannot resolve is refused rather than
guessed, because guessing either raises `badarg` on the other substrate or
returns a plausible wrong number. Measured across the ALGOL corpus, that rule
resolves 202 of 202 `array_len` instructions with no holes, and 79 of them are
on `:ets` — so an atomics-only implementation would have unblocked nothing.
See `code/specs/BEAM10-array-length.md`.

BEAM06 extends this SAME `:ets` substrate, completely unchanged, to
`type_hint == "array<str>"`/`"str"` (see
`code/specs/BEAM06-string-array-representation.md`): a `str` value is
already an ordinary Erlang character list (the `str_const` scalar
representation above), and `:ets` stores that exactly as natively as a
float — confirmed on real `erl` with zero new BEAM opcodes and zero new
representation work needed. A hypothetical heterogeneous array (mixing
`f64` and `str` elements in one array) never actually arises: BASIC's
mixed numeric/string `DATA` pool uses three separate parallel typed
arrays (kind/numeric/string), so no tagged/variant element wrapper is
needed anywhere in this backend. BEAM11 gives unwritten string elements the
empty Erlang character list as their default.

## OTP compatibility

Generated `.beam` files are compatible with **OTP 25+** (including OTP 28).
Compatibility requires several constraints that are enforced automatically:

- **Opcode numbers**: all opcodes match OTP 28 `beam_opcodes:opcode/2`
  (`jump`=61, `is_lt`=39, `is_ge`=40, `call_ext`=7, etc.).
- **Import-index operand type**: `gc_bif2` / `gc_bif1` import indices are
  U-type compact terms (tag=0), not A-type atom references.
- **BEAM nil**: empty-list `[]` is encoded as `{a,0}` (the reserved index),
  not as `{a, atom_table_index_for_'[]'}`.
- **`max_opcode`**: the Code chunk header declares `max_opcode = 177`; OTP 28
  requires ≥ 169.
- The `ir-to-beam` encoder produces the classic positive-count `AtU8` atom
  table (a single raw length byte per atom) plus the mandatory `Attr`, `CInf`,
  and `Meta` chunks. The classic atom format loads on every OTP release from 20
  through 28; the nibble-packed "OTP 25+" form is rejected by the OTP 27 loader
  (`corrupt atom table`), so we no longer emit it.

## Module structure

```
{label, L_fi}.
{func_info, {a,ModAtom}, {a,FnAtom}, {u,Arity}}.
{label, L_entry}.          ← referenced by ExpT
  … translated IIR instructions …
{label, L_fi2}.            ← next function starts here
{func_info, …}
…
{int_code_end}.
```

## Register allocation

Variables are allocated to x-registers via a deterministic two-pass scan:

1. Function parameters → x0, x1, x2, … (in order)
2. All `dest` names and `Var` src operands → next available register,
   or the existing register if the name was already seen.

The same variable name always maps to the same register within one function.
This is a simple linear scan — no liveness analysis, no spilling.

## BEAM label numbering

A global counter (starting at 1) increments across all functions.  Each
function consumes two labels for its preamble (func_info label + entry label),
then one per `label` IIR instruction, plus extra synthetic labels for
comparison synthesis and conditional-branch synthesis.

## Crate layout

| Module | Responsibility |
|--------|----------------|
| `validate` | Pre-flight checks on `IIRModule` |
| `lower` | Two-pass IIR → BEAM lowering; error types; config |
| `codegen` | `IIRBeamCodeGenerator` — thin adapter (`name` / `validate` / `generate`) |
| `lib` | Re-exports; crate entry point |

### Oct on BEAM (VM-040)

All twelve portable Oct matrix programs now execute on real BEAM, bringing
Oct to 96 declared cells across eight backends. Integer output lowers
print_i64 to erlang:display/1; u8 arithmetic, unary and bitwise results are
masked to eight bits. Wider integer behavior is unchanged. The matrix BEAM
runner now preserves program stdout separately from the return marker, using
the same outer-whitespace convention as the other text process runners.
Coverage includes complement, wrapping, short circuit, globals and loops/calls.
This does not implement Intel-8008 input, carry arithmetic or rotations.

### Nib on BEAM (VM-040)

All 26 existing portable Nib matrix programs now include real BEAM (208 declared
cells across eight backends). Four-bit arithmetic, unary and bitwise results
now use mask 15; u8 keeps 255 and wider integer lowering is unchanged. The
executed corpus covers calls/loops, checked arithmetic, u4/u8 complement,
globals and BCD storage. This does not establish full Intel-4004 fidelity.

### FLOW-MATIC output on BEAM (VM-040)

The four FLOW-MATIC output/control-flow matrix cases now run on real BEAM.
Character output uses a one-character list and io:put_chars/1, with heap space
reserved and live registers preserved across the imported call. A 200-character
loop regression verifies output and the surviving return value. These proofs
cover the ASCII characters used by FLOW-MATIC's integer printer; broader byte
I/O and the four input/EOF cases remain separate work. FLOW-MATIC has 60
declared cells: four rows on eight backends and four input rows on seven.


### Initial COBOL output on BEAM (VM-040)

Four COBOL programs now execute on BEAM: literal DISPLAY, numeric MOVE,
integer arithmetic and scaled-decimal ADD. Binary integer arithmetic accepts
IIR integer literals directly as BEAM operands, preserving register operands
and existing u4/u8 result narrowing. A real-Erlang regression covers all five
arithmetic operations with immediate/immediate and mixed register/immediate
sources, including negative values (15 executions). Remaining COBOL programs
have not been promoted. The matrix declares 410 COBOL cells across 58 rows.


### COBOL control and rounding on BEAM (VM-040)

Four more COBOL programs execute on real BEAM: IF/ELSE, rounded division,
PERFORM TIMES and COMPUTE precedence. Integer comparisons and mov accept
literal operands through the same checked conversion as arithmetic. A runtime
regression exercises all six comparisons with less/equal/greater values and
three literal/register combinations, including positive and negative literal
moves (54 executions). Eight of 58 COBOL rows now declare BEAM, for 414 cells.
Remaining COBOL features still require individual execution proofs.

### COBOL reference-modification MOVE and out-of-range trap on BEAM (VM-040)

Four more COBOL programs execute on real BEAM: a constant reference-
modification MOVE that pads and truncates, a runtime MOVE that refits using a
computed slice length, and two computed reference modifications that must
fail closed (`end` past the item's width; `start` at zero after the 1-based
→ 0-based conversion). Probing these last two exposed a real gap: `str_slice`
lowered straight to `lists:sublist/3`, which does not itself implement
`str_slice`'s documented bounds-check contract — an in-range start with an
out-of-range end silently truncated instead of trapping. `str_slice` now
checks `start < 0 || end < start || end > length(source)` explicitly (an
`erlang:length/1` call plus `is_ge` branches, mirroring the label-synthesis
`cmp_*` already uses) and raises `erlang:error(badarg)` on any violation,
before `sublist` runs — see "Unsupported (validation rejects)" above and the
CHANGELOG. 28 of 58 COBOL rows now declare BEAM, for 434 cells. Remaining
COBOL features still require individual execution proofs.

## 0.18.0 — BEAM09 byte input (2026-09-19)

Lower `getchar` with `io:get_chars/2`, EOF zero and imported-call liveness. Byte-oriented hosts must launch Erlang with `-kernel standard_io_encoding latin1`; text-language hosts retain their encoding.


### GC roots across byte operations

Normal X registers beyond parameters start as nil. After a call, the backend
captures its result, restores live values from Y slots, and resets other normal
X registers to nil before subsequent arithmetic can scan that prefix. Tape
operations initialize their additional scratch roots before index adjustment
and masking. The compact putchar reservation alone was insufficient for the
Linux byte-sweep crash; this follow-up has deterministic root-tracking tests
and requires fresh Linux CI validation. See the normal-X-prefix repair contract
in `code/specs/BEAM-normal-x-prefix-gc-safety.md`.

## LANG83 operation support

`iir_to_beam::op_support::op_support(name)` (and `OP_SUPPORT`) is this backend's answer,
`Lowered` or `Refused(reason)`, for every operation in the
[LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) standard registry
(`interpreter_ir::op_registry::STANDARD_OPS`). "Lowered" means `lower_iir_to_beam` emits BEAM code for the op. All output builtins (`print_i64`, `putchar`) and `print_str` write through the Erlang `io` server, so a program's output is one ordered stream. `lang-aot` refuses a
module that uses a refused op at compile time, with a typed error. Since LANG83 PR1b this backend also lowers `write_i64`
(`io:format("~w", [X])`), `i64_div_floor`/`i64_mod_floor` (explicit zero and
`MIN / -1` tests, then a branchy floor fix-up over truncating `div`/`rem`) and
`trap` (`erlang:error('<kind>')`). LANG83 PR4 adds `i64_add_ovf`/`i64_sub_ovf`/`i64_mul_ovf`/
`i64_neg_ovf`: Erlang integers are bignums, so the exact result is computed with one
`gc_bif2` (`+`, `-`, `*`, or `0 - a`) and then checked with two `is_lt` tests
against `MIN` and `MAX`; out of range raises `erlang:error('Trap.Overflow')`.

LANG83 PR6a added a helper that takes the shortest round-trip digits from `float_to_list(F, [short])`, first inside the float writers `write_f64_py` / `write_f64_js` (`'__iir_write_f64'/2`), which printed Python's `repr` or JavaScript's `toString` layout through `io:put_chars/1`. LANG83 PR7e removed the writers, because a backend may not carry a language's layout; a `call_builtin` of either is now refused, and each compiler lays a float out in its own module.

LANG83 PR6c lowers `f64_signbit` (`is_lt x, 0.0`, then `is_eq_exact x, -0.0`; needs OTP 27) and **refuses** the IEEE `f64_add`/`f64_sub`/`f64_mul`/`f64_div`/`f64_neg` at compile time: an Erlang float has no ±Infinity or NaN, and float arithmetic raises `badarith` (`op_support::NO_IEEE_SPECIALS`).

LANG83 PR7b moves the `float_to_list(F, [short])` parse into its own function, `'__iir_f64_shortest'(F) -> [Neg, E | D]`, behind the new `'__iir_f64_digits'/1` / `'__iir_f64_exp10'/1` (`f64_digits` / `f64_exp10`). `f64_class` is inline: two `is_eq_exact` tests against ±0.0, since a BEAM float is always finite (class 0 or 1).

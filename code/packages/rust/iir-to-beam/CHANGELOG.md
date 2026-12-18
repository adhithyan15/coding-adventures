# Changelog — iir-to-beam

## Unreleased — #21475 — no dead code after a terminator

- `lower_iir_to_beam` emits only instructions control flow can reach
  (`reachable_mask`, same rule as the CLR/JVM emitters). `if c { return 1; } else
  { return 2; }` left a `jump` after each `return` and a trailing label, and OTP
  refused the module: `Error loading function m:f/1: f: invalid opcode`.
- Label numbers are still assigned to every IIR label; a dead one is just never
  written. Reachable code is emitted exactly as before.
- Tests: no dead jump or label, live join kept when one arm returns, dead statement
  not emitted, and a real-`erl` load-and-run (f(50) = 1, f(0) = 2) that fails to
  load without the fix.

## Unreleased — LANG100 — integer remainder by zero raises `Trap.DivZero`

- Integer `mod` checks both runtime operands, then raises the registered
  `Trap.DivZero` before calling `erlang:rem/2` when the divisor is zero.
- A non-integer operand branches to the existing BIF path, preserving Erlang's
  `badarith` behavior. Signed nonzero truncating remainder is unchanged.
- Direct IIR tests cover guard order, integer zero/nonzero, and both
  non-integer operand positions. The ignored LangAot gate executes canonical
  source IIR and mixed-kind direct IIR under real Erlang for literal/dynamic
  zero, signed controls, and preserved generic `badarith` behavior.

## Unreleased — LANG83 PR5b — literals are bytes

- The validator calls `IIRModule::str_literal_errors()` (the ceiling checks plus `BytesOperand`, security review L2) where it called `str_ceiling_errors()`.
- **`validate_for_beam` accepts any `str_const` literal**, a `Str` or a raw-byte `Operand::Bytes`; the printable-ASCII check is gone. A string is a list of integers 0–255, so the lowering emits one `put_list` element per byte, whatever its value.
- New `tests/lang83_pr5b.rs` (`any_literal_byte_becomes_one_list_element`), which fails on the previous validator.

## Unreleased — LANG83 PR5a follow-ups (#18800) — a literal past the ceiling is refused at compile time

- `validate_for_beam` (and so `lower_iir_to_beam` and the codegen registry) refuses a `str_const` longer than the module's string ceiling (`StrTooLong`) and a `str_max_bytes` above `STR_MAX_BYTES` (`StrMaxBytes`), through `interpreter-ir`'s shared `IIRModule::str_ceiling_errors`. Before, nothing called `IIRModule::validate` on the way here, so a 17-byte literal in a module whose ceiling is 16 compiled.
- Test `a_literal_past_the_module_ceiling_is_refused_at_compile_time` (fails without the check).

## Unreleased — LANG83 PR5a — strings fail closed

- `str_index` guards `is_integer`, `idx >= 0` and `idx < length(src)` before `lists:nth`, and raises `erlang:error('Trap.Bounds')` on failure. Before, `lists:nth` failed with `function_clause`, which names no kind.
- `str_slice` raises `'Trap.Bounds'` instead of `badarg`, and tests `is_integer` on both offsets before its range compares (Erlang orders `1.5` between `1` and `2`).
- `str_concat` compares `length(A) + length(B)` with the module's string ceiling before `++` and raises `erlang:error('Trap.Overflow')` past it.
- New `tests/lang83_pr5a.rs` pins the guards, their order, the reasons and the ceiling operand. CI's BEAM `lang_matrix` column executes the Twig `string-ref` trap row.
- Fix: the `str_concat` ceiling check broke every `str_concat` on a real VM (`badarith erlang:'+'("K", 1)` in real-`erl` tests 71, 101 and 108). Since OTP 22 the loader turns `gc_bif1 Live length/1` into `i_length_setup`/`i_length`, which use `x[Live]..x[Live+2]` as a save area so `length` can yield; the setup writes them before the result lands. Both `length` calls said `Live = live`, so the second one stored the string `right` over the first result in `x[live]`. The second call now says `Live = s_la + 1` (the first result is live), and the register guard reserves four scratch registers, not two, because the save area reaches `next_reg + 3`.
- Tests: `length_save_area_never_holds_a_value_still_needed` scans the straight-line code after every `length` in `str_concat`, `str_index` and `str_slice` and fails if a save-area register other than the destination is read before it is written again. `str_concat_second_length_declares_the_first_result_live` pins the `Live` operand directly. Both fail on the broken lowering, and neither needs `erl`.

## Unreleased — LANG83 PR7f-1 — the dynamic-value primitives, under neutral names

- `OP_SUPPORT` declares the ten LANG83 PR7f dynamic-value primitives `Refused(NO_TAGGED_WORD_RUNTIME)`: BEAM holds dynamic values as Erlang terms (through `lang-aot`'s structural lowering) and links no tagged-word runtime.

## Unreleased — LANG83 PR7e — no float writers

- `write_f64_py` / `write_f64_js` leave `OP_SUPPORT` and the validator's
  builtin list, and the module no longer carries `'__iir_write_f64'/2`: a
  module that calls either is refused. `'__iir_f64_shortest'/1` and the two
  PR7b queries are unchanged, except that a module using them no longer
  interns the writer-only imports (`lists:duplicate/2`, `lists:nthtail/2`,
  `erlang:integer_to_list/1`) and literals, and the parse's frame shrinks
  from 10 to 8 Y slots (the two that only the writer read).
- Tests: `retired_float_writers_are_refused` replaces the writer tests; the
  PR7b test also pins that the writer-only imports are absent and that a
  module function may not take a helper's name.

## Unreleased — LANG83 PR7d — `Trap.Unbound`

- `trap` validates its kind with `exception_kind::is_trap_kind` (LANG83 PR7d
  removed `is_registered_trap_kind` with the empty `LANGUAGE_TRAP_KINDS`
  table); the accepted set is unchanged. Kind 7 is now `Trap.Unbound`, so the
  `erlang:error/1` reason atom is `'Trap.Unbound'` (was
  `'Trap.ReferenceError'`).

## Unreleased — LANG83 PR7c-py — call arguments are a parallel move

- **Fixed: a local `call` could hand its callee the wrong arguments.** The
  arguments were moved into x0, x1, … one at a time in argument order. So an
  argument already sitting in an earlier argument's slot was overwritten
  before it was read. `__py_write_float` (python-iir-compiler, PR7c-py) keeps
  `zero` in x1 and calls `__py_write_digits(d, n, zero, e1)`, so the callee got
  `from = n`. On real OTP, `print(1.5)` printed `.5` and `print(1e16)` printed
  `e+16` (the BEAM × Python cell on PR #18400). Moves are now ordered by
  `sequence_parallel_moves`: it emits a move only once nothing still has to
  read its destination, and it breaks a pure cycle (a swap, say) through one
  scratch register at or above `max(next_reg, arity)`. A call whose old order
  was already safe emits exactly the same instructions, so modules that
  worked before lower byte-for-byte the same.
- Tests: the opcode model runs `main → f(…)` for every way of passing four
  arguments from five registers (625 calls, including the PR7c-py shape), and
  checks that safe orders are unchanged. Both new tests fail before the fix.
  The model gained `erlang:*/2`.

## Unreleased — LANG83 PR7b — the language-neutral float primitives

- The PR6a `float_to_list(F, [short])` parse is its own function,
  `'__iir_f64_shortest'(F) -> [Neg, E | D]`, called by `'__iir_write_f64'/2`
  (output unchanged) and by the new `'__iir_f64_digits'/1`
  (`list_to_integer(D)`) and `'__iir_f64_exp10'/1` (`E`), each emitted and
  exported only when used; 0 for ±0.0 (BEAM has no infinities or NaN).
- `f64_class` is inline: two `is_eq_exact` tests against the literal-table
  ±0.0 (classes 2 and 3 cannot occur). `f64_digits` / `f64_exp10` are a
  local `call` and join the live-across-call list.
- Tests: the opcode-and-BIF model now runs local calls, `test_heap` and
  `put_list`; it runs the writer (unchanged output) and the three ops,
  alone and with a value live across both calls, over every finite PR6a
  value in four `float_to_list` layouts. Structural here: there is no `erl`.

## Unreleased — a failed narrowing raises `Trap.ConvRange`

- `real_to_int_trunc` / `real_to_int_floor` range-check the exact integer
  `erlang:trunc/1` / `erlang:floor/1` return against the i64 bounds and raise
  `erlang:error('Trap.ConvRange')` outside them ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md)). Before, a real
  beyond ±2⁶³ narrowed to a bignum that no other backend could produce.
  NaN and ±∞ cannot reach BEAM: Erlang floats are finite.
- Tests: the shape pin `narrowing_is_exact_bif_then_two_conv_range_checks`,
  a real-`erl` run (skipped without `erl`), and `test_91` now expects the
  two raises' `call_ext`s.

## Unreleased — non-finite float constants are refused (LANG84 6e review)

- `validate_for_beam` rejects an `f64` `const` whose value is `±Infinity` or
  `NaN`, with an `UnsupportedType` error. Erlang floats are always finite, so
  such a literal used to pass validation and lowering, and then fail when the
  BEAM loader read the literal table. JavaScript's `console.log(1e999)`
  produces exactly that: a constant with no `f64_*` op beside it. BEAM now
  refuses it at compile time, like every other program it cannot run.

## [0.24.0] — 2026-10-24 (LANG83 PR6c — non-trapping IEEE f64 arithmetic and `f64_signbit`)

- **`f64_signbit`** ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) PR6c): `is_lt x, 0.0` → 1; else
  `is_eq_exact x, -0.0` → 1; else 0, against two literal-table floats (the
  pool interns by bits, so `0.0` and `-0.0` are distinct entries). Needs
  OTP 27, where `0.0 =:= -0.0` is false.
- **`f64_add` / `f64_sub` / `f64_mul` / `f64_div` / `f64_neg` are
  `Refused(NO_IEEE_SPECIALS)`**: an Erlang float has no ±Infinity or NaN and
  float arithmetic raises `badarith`, so the non-trapping contract cannot be
  met. `lang-aot` rejects them at compile time; `validate_for_beam` also
  lists them as unsupported.
- Tests pin the instruction stream and the refusals (structural; `erl` runs
  it in CI).

## Unreleased — LANG84 phase 4b — `IIRModule::release`

- Every `IIRModule { .. }` struct literal (code, tests and doc examples)
  names the new `release: None` field from interpreter-ir (LANG84 phase 4b). No
  behaviour change: backends do not read the field.

## [0.23.0] — 2026-10-20 (LANG83 PR6a — shortest round-trip float output)

- **`write_f64_py` / `write_f64_js`** ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) PR6a): `call 2,
  '__iir_write_f64'/2`, a function emitted only when a module prints a
  float. It is exported like every function this backend emits, because
  `ir-to-beam` writes the Code chunk's function count as `exports.len()` and
  the loader rejects extra `func_info`s (found by the security review). A module that prints none keeps byte-identical tables. Its digits come
  from `erlang:float_to_list(F, [short])` (OTP 25+, Ryu), re-parsed with
  `string:split`, `string:trim` and `list_to_integer`. It prints through
  `io:put_chars/1`. Values live in an initialised Y frame across every call,
  and each `gc_bif` names the exact Live count. BEAM floats are never
  `inf`/`nan`, so it has no arms for them. The call site joins the
  live-across list of call-emitting builtins.
- `LiteralPool::intern_term` holds the helper's character-list and `[short]`
  literals.
- No local `erl`. `tests/lang83_pr6a.rs` executes the helper on an opcode and
  library model that clobbers X registers at every call and GC, and fails on
  any read of a clobbered or uninitialised register. It feeds four Erlang
  layouts of the same digits. A mutation of one Live count is caught.

## [0.22.0] — 2026-10-20 (LANG83 PR4 — overflow-checked arithmetic)

- **`i64_add_ovf` / `i64_sub_ovf` / `i64_mul_ovf` / `i64_neg_ovf`**
  ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) PR4).
  BEAM integers never overflow, they become bignums, so the lowering computes
  the *exact* result with one `gc_bif2` (`erlang:'+'`, `'-'`, `'*'`; negation
  is `0 - a`) into the destination register, then range-checks it:
  `is_lt {f,LO_OK} rd MIN` and `is_lt {f,DONE} MAX rd`, each followed by
  `erlang:error('Trap.Overflow')`. An out-of-range bignum reaches only the
  raise. The destination is a variable register below `live`, so the bignum
  survives a GC.
- `op_support`: all four `Lowered`.
- `tests/lang83_pr1b.rs`'s opcode model gains `erlang:*/2` (in `i128`, exact
  like a bignum) and runs the sequences: exact results at the range edges,
  `Trap.Overflow` for 11 overflowing inputs (including `MIN * MIN`), the
  instruction shape, and a destination that aliases an operand.

## [0.21.0] — 2026-10-19 (LANG83 PR1b — floor division, `trap`, `write_i64`)

- **`i64_div_floor` / `i64_mod_floor`** ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md)): Erlang's
  `div`/`rem` truncate, raise a kind-less `badarith` for a zero divisor and
  never overflow (`MIN div -1` is the bignum 2^63), so both edges are tested
  with `is_eq_exact` first (`Trap.DivZero`; div `Trap.Overflow`; mod returns 0
  for any `b == -1`), then the floor fix-up is done with `is_eq_exact`/`is_lt`
  branches. The truncating remainder lives in a dedicated **anonymous**
  register (`FnMeta::floor_tmp`) allocated **below** `next_reg`, so it is a GC
  root at every `gc_bif` (a bignum `div`/`rem` can collect) and is
  nil-initialised by the prologue. A dest that aliases an operand stays
  correct. (Security review, LOW: the register was first keyed by the name
  `__lang83_floor_tmp` in `reg_map` and reused a user variable of that name,
  which the expansion then clobbered; it is no longer reachable from any IIR
  name — test `user_variable_named_like_the_floor_temp_is_not_clobbered`.)
- **`trap "<kind>"`** → `move {atom,'<kind>'} x0; call_ext erlang:error/1`.
  The error reason is the kind atom itself (LANG83 updated: no
  `{iir_trap, Kind}` tuple — this backend has no tuple-construction opcodes,
  and a registered kind atom is already unambiguous).
- **`write_i64`** → `io:format("~w", [X])`, the `print_i64` sequence without
  `~n`, through the same `io` server; listed with the other `call_ext`
  builtins in the live-across analysis.
- `op_support`: the four PR1b ops are `Lowered`; `write_i64` joins
  `CALL_BUILTIN_SUPPORTED_NAMES`.
- Tests (`tests/lang83_pr1b.rs`): with no local `erl`, the emitted instruction
  stream is **executed on a model** of the opcodes it uses (i128 arithmetic,
  Erlang truncating `div`/`rem`): full sign tables, `MIN / 1`, `MIN mod -1`,
  both traps, aliasing dest, and the GC-root property of the temp; plus
  `trap`'s kind atom and `write_i64`'s `"~w"` format. CI's BEAM column runs
  the real emulator.

## [0.20.0] — 2026-10-19 (LANG83 PR1a — standard operation support)

- **LANG83 op support.** New `op_support` module exporting `OP_SUPPORT` and
  `op_support(name) -> OpSupport`: this backend's declaration for every entry of
  `interpreter_ir::op_registry::STANDARD_OPS` ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md)). Every existing registered op is `Lowered`. The four PR1b ops
  (`write_i64`, `i64_div_floor`, `i64_mod_floor`, `trap`) are
  `Refused("not yet lowered; LANG83 PR1b")`. `lang-aot`'s `check_module_for`
  uses the table to refuse an unsupported op at compile time.
- Tests: every registry entry is declared exactly once; the PR1b ops are
  refused; the Builtin rows agree with the new `validate::CALL_BUILTIN_SUPPORTED_NAMES`.
- **`print_i64` now writes through the `io` server** (`io:format("~w~n", [X])`)
  instead of `erlang:display/1`. The bytes are identical for integers (`42\n`),
  but `erlang:display` writes straight from the emulator and bypasses the `io`
  server `putchar`/`print_str` use, so mixed output could be reordered (LANG83
  "ordered output stream"). The new sequence is a real `call_ext`, so
  `print_i64` joins the call-emitting builtins in the live-across analysis (live
  values are saved to Y slots); a new test pins the sequence, the `io:format/2`
  import and GC-root validity, and runs it on real `erl` when present.
  `io_out` still uses `erlang:display/1`.
- The validator's inline builtin list is hoisted into
  `validate::CALL_BUILTIN_SUPPORTED_NAMES` (the predicates folded in; behaviour
  unchanged) so the validator and `OP_SUPPORT` share one list.

## Unreleased - reserve heap for string literals

`str_const` now emits `test_heap` for two words per byte before the
`put_list` chain that builds the literal, and parks live variables in their
Y slots around it, because a reservation may collect (`str_const` joins the
other GC points in `live_across`). Before this, every string literal wrote
2 x len words past whatever an earlier `test_heap` had reserved. It was the
same omission BEAM10 fixed in `alloc_array` and `array_set`. Whether the
overrun reached the stack depended on how full the heap was. On main's CI it
aborted erl with `erl_gc.c, line 775: Overrun stack and heap` in lang-aot's
`b11_str_3d` on one Linux shard, twice in a row (PR #17759), and never on
macOS. An empty literal is plain nil and still reserves nothing.

New tests: the reservation precedes the first `put_list` and covers every
cell; an empty literal emits no reservation; and a real-`erl` stress test of
3,000 literals with an integer live across them. Without the fix the stress
test crashes the emulator deterministically on macOS too.

## Unreleased - BEAM13: root intermediate imported-call values

ETS-backed `array_set` now saves the table identifier in an initialized Y
slot before `erlang:list_to_tuple/1` and reloads it before `ets:insert/2`.
`call_closure` similarly saves its function atom before `erlang:'++'/2` and
reloads it for `erlang:apply/3`. The same transient slot already used for ETS
allocation's length handoff is shared across these sequential paths and
counted in the frame limit. This removes the remaining known scratch-X
handoffs from issue #15882 without changing array bounds or closure results.

New emitted-instruction tests prove each save/call/reload order. Real-Erlang
stress tests run repeated ETS stores and closure calls; the existing backend
regressions retain normal semantics.

## 0.19.2 - BEAM12: bound ets-backed array stores

`array_set` on a float or string array now verifies that its index is an
integer in the declared `[Table | Length]` extent before constructing a tuple
or calling `ets:insert/2`. Negative, upper-bound, and fractional indexes raise
`badarg`, matching BEAM11 reads and the integer-array store path. Direct IIR
could previously insert those keys silently; Dartmouth BASIC's assignment and
`READ` paths emitted stores without an independent range guard.

A real-Erlang direct-IIR regression covers both ETS element types, both valid
boundaries, and the three invalid index classes. Existing float/string
round-trip and overwrite tests retain the in-range behavior. A second
real-Erlang regression exposed a pre-existing register overlap: an index
arriving in x0 was overwritten by the table before `test_heap`, so the tuple
used the wrong key. Heap preparation now uses the staged index.

## 0.19.1 - BEAM11: zero-valued reads for sparse float/string arrays

`array_get` on an ets-backed `array<f64>` or `array<str>` now checks the
declared `[Table | Length]` handle bounds and uses `ets:lookup_element/4` to
return `0.0` or `[]` when an in-range key has never been written. Negative and
upper-bound reads still raise `badarg`; allocation stays O(1), and `array_len`
continues to report the declared length. This closes VM-071 without the
proposed O(N) pre-population or additional GC-sensitive allocation calls.

The macOS PR run exposed an intermittent upper-bound mismatch: the BEAM10
allocation path carried `N` in a scratch X register across `ets:new/2`.
Allocation now reserves an initialized Y stack slot for `N` and reloads it
after the call, so the handle's extent survives call clobbering.

The previous real-Erlang unset-read trap test now asserts `0.0`. New direct
float/string boundary tests and the six sparse ALGOL array-by-value sources
execute on real Erlang. The package's full backend suite, BEAM10 array-length
suite, and Clippy remain the validation gates.

## 0.19.0 - BEAM10: `array_len`

This backend had arrays but not their length: `array_len` fell through to
`UnsupportedOp`, and it was the only backend missing the op (LLVM, WASM, CIL,
JVM and vm-core all implement it). That single gap blocked 31 of the 37 ALGOL
60 corpus programs that refused to lower to BEAM.

Measured before and after, by compiling all 292 ALGOL matrix rows to `.beam`
and **executing them on real `erl`** (OTP 27) against each row's declared
`Expect`:

| | before | after |
|---|---|---|
| run correctly on real `erl` | 254 | **277** |
| refused to compile (`array_len`) | 31 | 0 |
| trapped at runtime | 1 | 9 |
| unchanged either way | 6 | 6 |

(The 6 unchanged are 4 rows whose function signatures hit `UnsupportedType`, 1
other compile refusal, and 1 program that both prints and returns a value,
which the measuring harness scores as a mismatch. Listed so the columns sum to
292.)

The accounting closes exactly: of the 31 that could not compile, 23 now run
correctly and 8 now trap. No program that passed before changed behaviour.

### Why this was not a one-line addition

Arrays live on two substrates (BEAM04/BEAM06) that answer "how long are you?"
differently, and only one can answer at all:

- `array<i64>` is `:atomics`, which is fixed-size. `atomics:info/1` reports the
  declared extent — verified on real `erl` to be unchanged by writes. There is
  no `atomics:size/1` and this backend emits no map opcodes, so the `size` key
  is projected with `maps:get/2`, an ordinary `call_ext`.
- `array<f64>`/`array<str>` is `:ets`, which has no extent at all.
  `ets:info(Tab, size)` returns the number of entries INSERTED: a ten-element
  array with three cells written reports `3`. That is the worst failure shape
  available — a small plausible number instead of an error, on exactly the
  substrate ALGOL `real` arrays use. So `alloc_array` now records the declared
  length under a reserved atom key (its size operand was previously discarded),
  and `array_len` reads that back with `ets:lookup_element/3`.

The key is an atom rather than `-1` because `BEAMOperand::i` takes a `u64` —
this backend cannot encode a negative literal operand at all.

Dispatch cannot be copied from `array_get`/`array_set`: their `type_hint` is
the element type, while `array_len`'s is `"i64"`, its own result type. Nor can
it be deferred to runtime — both substrates are references, so `is_reference/1`
cannot separate them (confirmed on `erl`). It comes instead from a per-function
map built from each handle's defining instruction and from `IIRFunction::params`.
A handle the map cannot resolve is **refused**, not guessed: guessing emits a
call that raises `badarg` on the other substrate, or returns a wrong number.

That rule was measured before it was written. Across the 31 blocked programs it
resolves 202 of 202 `array_len` instructions with no holes — and 79 of those
202 are on `:ets`, so the cheap "atomics-only" option would have unblocked none
of them.

### The bug this shipped with, and then without

`array_len` was missing from the list of ops that emit a `call_ext`. That is
not a missing optimisation: `restore_live_across_imported_call!` ends in
`sanitize_normal_x_after_call!`, which nils every normal x-register it cannot
prove live, and an empty `live_across` entry lets it prove nothing. All five
end-to-end programs died with `{badarith,[{erlang,'-',[1,[]]}]}` until it was
added. Fourth occurrence of this class here (VM-D029, VM-D035, #15332) — and
the first to happen despite a spec section written to prevent it.

The originally-planned test for this ("assert the emitted sequence sits in a
save/restore bracket") would have passed against the broken code: the bracket
was present and correct; what was empty was the set of variables it had to
save. The shipped test asserts membership in the op list itself.

### Security review found the reserved key was forgeable, and a claim in this code was wrong

The first version of this change named the key `$array_len` and carried a
comment arguing it could not be forged, on the reasoning that `array_set`'s key
operand always holds a runtime integer and that nothing in this backend
produces an atom as a runtime *value*. The first half is true. **The second is
false**, and security review supplied the counterexample:

```
%c = alloc_closure Str("$array_len")   ; interns the NAME as an atom and
                                       ; put_lists it into a register
%k = field_load %c, 0                  ; get_list lifts the atom back out
                                       ; as an ordinary value
     array_set %arr, %k, 9999          ; ets:insert(Tab, {reserved, 9999})
%n = array_len %arr                    ; reads back the forged 9999
```

Verified rather than accepted: with the new check disabled, lowering *accepts*
that module, the source-supplied name interns to the **same atom index** the
compiler uses for its own key, and `ets:insert/2` is emitted. (An atom key
coexisting with integer keys in one ets table, and reading back through
`lookup_element`, was separately confirmed on real `erl`.) Running the forged
module end to end was not completed — a hand-built module needs export
scaffolding unrelated to the question — so the claim made here is exactly the
collision and the emitted call, not an observed wrong answer at runtime.

The impact is bounded: a program can only corrupt its own array's recorded
length, and BEAM's own BIFs still type- and range-check every access, so this
is guest data integrity rather than host memory safety. But a
compiler-maintained invariant that untrusted input can rewrite is not an
invariant. Two changes:

- The key is renamed to `$lang_vm_array_len`, matching the `$lang_vm_` prefix
  this backend already established for `$lang_vm_input_peek`.
- `validate_for_beam` now **rejects** that prefix wherever a source-supplied
  string becomes an atom: the module name, function names, and the leading
  `Operand::Str` of `global_load`/`global_store`/`alloc_closure`/`call`.
  `str_const` is deliberately exempt — its `Str` is a string *literal* that
  lowers to a character list, never an atom, and restricting it would make the
  prefix unusable as ordinary program text.

The validation also closes a **pre-existing** instance of the same class that
needed no closure trick: `global_store Str("$lang_vm_input_peek")` does
`erlang:put/2` straight over BEAM07's stdin lookahead cache.

Re-running the 292-row ALGOL corpus after the change: still 277 passing, and
**zero** programs rejected by the new check. It costs nothing.

### And a second round found the checks were screening the wrong string

`validate_for_beam` takes an `IIRModule` and screens `module.name`. The atom
actually interned as BEAM atom #1 — the name the loader identifies the module
by — is `IIRBeamConfig::module_name`, a *separate* string supplied by the
embedder. Both real drivers thread the same operator-chosen name into both,
which is exactly why the divergence went unnoticed; nothing enforced it.

This affected the new reserved-prefix check and the pre-existing
`AtomTooLong` check equally. The consequence is not a crash — `encode_atu8`
uses a `debug_assert!` and then **silently truncates** in release builds — so
an over-long config module name produced a loadable but semantically *wrong*
module. A wrong answer rather than an error, which is the failure shape this
whole spec exists to avoid.

Both rules are now hoisted into `validate::check_module_name` and applied to
`config.module_name` at the top of `lower_iir_to_beam`, so the string that is
actually interned is the string that is checked.

### The representation this arrived at, and the two defects that forced it

An ets-backed array handle is the **pair `[Tab | N]`**, not a bare table
identifier. That was not the first design, and the path to it is the useful
part.

Storing the length *inside* the table under a reserved key looks obvious and is
wrong twice:

1. **Not GC-safe.** An insert needs a tuple; this backend has no
   tuple-construction opcode, so it needs `erlang:list_to_tuple/1` — a second
   `call_ext` — with the table parked in a scratch x-register above `live`,
   which is not a GC root. An ets tid is a heap-allocated magic reference, so a
   collection inside that call relocated the real term and left the parked copy
   dangling: `size_object: bad tag for 0x…`. Intermittently, on macOS CI only,
   after passing Linux CI *and* the full local suite twice.
2. **Forgeable.** A reserved key inside a table the program can also write is
   not reserved: `alloc_closure` interns any source string as an atom,
   `field_load` lifts it back out as data, and `array_set` will use it as an
   index.

A `put_list` needs no call. The pair is built while the table is still in `x0`
and still a root, so nothing is parked across anything, and there is no
in-table key to forge. Both defects vanish rather than being mitigated — and
the correct shape is also the cheaper one: `array_len` on ets is now a single
`get_list` where it was a `call_ext`, and `array_get`/`array_set` pay one
`get_list` to recover the table.

Verified: 2000 ets-backed allocations in one function (which segfaulted the
emulator before) run cleanly, and the ALGOL corpus still reports **277 of 292**
passing on real `erl` with no heap corruption in any bucket.

### The heap bug CI caught, and the latent one beside it

`put_list` allocates a cons cell and does **not** check or grow the process
heap; a preceding `test_heap` is required. The length entry's two `put_list`s
were emitted without one.

That does not fail cleanly. It writes past the heap limit and corrupts
whatever is there — which surfaced as the emulator's own
`size_object: bad tag for 0x…` on macOS and Windows CI while every Linux job
stayed green, because whether the overflow lands on anything depends on how
full the heap happens to be at that moment.

Reproduced deterministically before fixing: 2000 ets-backed allocations in one
function **segfault** the emulator without the reservation and run cleanly with
it. That reproduction is now `test_99_real_erl_many_ets_allocations_do_not_corrupt_the_heap`,
alongside two structural tests — one asserting the `test_heap` exists, one
asserting it comes *before* the first `put_list`, since a reservation after the
allocation is no reservation at all.

**The same omission existed in `array_set`'s ets path** and had simply never
been caught: no promoted row happened to overflow. Fixed in the same change,
because it is the same bug in the same file, and a latent segfault is not
something to leave behind having just learned what it looks like.

`live` on each `test_heap` is minimal by construction: the values that must
survive a collection are moved down into `x0..` first, because `live` is a
plain count and a wider one would sweep in uninitialised registers the GC
would then try to interpret as live terms — the failure `call_builtin
"input_str"` documents at length.

Not fixed here: a scratch register above `live` is not a GC root, so a
collection *inside* `list_to_tuple/1` or `ets:insert/2` could still leave a
staged table reference stale. That is pre-existing and backend-wide
(`array_set`, `alloc_array` and `call_closure` all stage this way) and is
tracked as issue #15882 rather than half-fixed here.

### Known gap, now reachable

Implementing `array_len` exposes BEAM04's documented pre-zero limitation:
`ets:new` does not pre-zero cells, so reading a never-written element raises
`badarg`/`badkey`. Six ALGOL programs hit this, all of them passing a sparse
multi-dimensional `real`/`string` array **by value** — `emit_array_value_copy`
reads every element of the source. Previously these refused at `array_len`
before getting that far. Logged as its own backlog item with a design that
pays the O(n) cost entirely in `call_ext`s (`lists:seq/2`, `lists:duplicate/2`,
`lists:zip/2`, one `ets:insert/2`) rather than an emitted loop.

See `code/specs/BEAM10-array-length.md`.

## Unreleased - initialize and restore normal GC roots

Initialize non-parameter X registers to nil at entry and clear clobbered normal
registers after imported and local call restoration, preserving results and
live values. This closes additional invalid-prefix hazards in tape index and
scalar arithmetic; putchar compaction alone did not resolve the Linux crash.
Independent emitted-root tracking and real Erlang byte-call tests cover future
locals, calls, tape references, aliased destinations and scalar arithmetic.
Linux CI remains required before treating the persistent crash as resolved.

## Unreleased - compact putchar GC root

Save live values in Y slots and compact the character into x0 before reserving
its list cell. Scan only that initialized X root, avoiding uninitialized or
clobbered registers exposed by the Linux Brainfuck byte-sweep CI crash.

## 0.17.0 - 2026-09-16 - `global_store` lowers `erlang:put/2` via `call_ext`, not `gc_bif2` (BEAM08, closes #15332)

Closed issue #15332, the `global_store`-side half of BEAM07's VM-D036
discovery (deliberately deferred there as a properly-scoped follow-up):
`global_store` lowered `erlang:put/2` via `gc_bif2`, exactly the bug class
BEAM07 fixed for its own new `input_more`/`input_i64`/`input_str` `put/2`
usage but explicitly left in the pre-existing `global_store` arm. Real
`erlc -S` disassembly (already confirmed in BEAM07) shows `erlang:put/2`
always compiles to a genuine `call_ext`, never `gc_bif2` — growing the
process dictionary's hash table can allocate, and `put/2` does not honor a
guard BIF's "only touch the declared Dest" contract, so `gc_bif2`'s `Live`
count cannot correctly protect any OTHER live x-register across the call.

This was the confirmed root cause of Dartmouth BASIC's `RND` trapping on
real `erl` with `{badarith,[{erlang,'*',[undefined,48271],...}]}`:
`RND`'s frontend-emitted `__basic_rnd` helper shares its Park–Miller seed
through the ordinary `global_store`/`global_load` module-global substrate
(no bespoke RND-specific lowering exists), so `main`'s initial seed store
silently failed to stick under `gc_bif2`, and the helper's first
`global_load` read back `undefined`. See
`code/specs/BEAM08-rnd-beam-support.md` for the full research writeup
(this was RND's ONLY blocker — closing it required no new IIR op, no new
BEAM opcode, and no change to `dartmouth-basic-iir-compiler`).

**Fix**, mirroring BEAM07's own `put/2` conversion exactly:

- `global_store` now stages its value operand into a scratch register
  (parallel-move hazard: the source register may already be x0 or x1),
  then emits `move {a,atom(name)} {x,0}`, `move {x,scratch} {x,1}`,
  `call_ext 2 import_put` — protected by the existing
  `save_live_across_imported_call!`/`restore_live_across_imported_call!`
  Y-register machinery, exactly like `str_concat`/`str_slice`/
  `call_closure` already are.
- Added `"global_store"` to the `live_across` liveness classification list
  (`lower.rs`'s per-instruction call-site analysis) — it was absent the
  whole time `gc_bif2` was assumed non-clobbering. Without this, the new
  `call_ext` would clobber every x-register with no compensating Y-spill
  for any OTHER live IIR variable: a silent wrong-VALUE bug, not a crash.

`global_load`'s lowering is unchanged — `erlang:get/1` remains a
confirmed zero-GC guard BIF, safe via `gc_bif1`.

**New tests** (105 → 118 across BEAM07+BEAM08; 116 → 118 this slice):

- `test_114_global_store_emits_call_ext_not_gc_bif2` — instruction-shape
  proof (exactly one `call_ext`, zero `gc_bif2`), mirroring
  `test_86_f64_pow_emits_call_ext_not_gc_bif2`'s style.
- `test_115_real_erl_global_store_survives_live_across_call` — the
  disposable control test from issue #15332's own reproduction
  (`str_const` a list, an unrelated `global_store`, read the list back),
  made permanent with a correctness assertion instead of just "did not
  crash": the `str_const` value survives the call intact AND the stored
  global reads back correctly (`OK42`). Before this fix, this exact shape
  either silently corrupted the co-live value or crashed `erl` outright
  with a Windows access violation (`ExitStatus(3221225477)` =
  `0xC0000005`) — the same failure mode BEAM07 hit for its own new code
  before its fix landed.

**Re-verified the wide blast radius issue #15332 flagged**: `global_store`
is used by every BASIC/COBOL/Twig program with a module-level variable.
The full existing `iir-to-beam` suite (118 tests) and the full
`lang_matrix.rs` BEAM test group (34 tests, spanning Twig/Nib/Oct/
Brainfuck/COBOL-60/FlowMatic/Dartmouth BASIC) all pass unchanged — zero
regressions. `cargo clippy --all-targets -- -D warnings` clean.

## 0.16.0 - 2026-09-15 - host input: `input_more`/`input_i64`/`input_str` (BEAM07)

BASIC `INPUT X`/`INPUT A$` and FlowMatic `READ-ITEM`'s EOF peek all lowered
to `call_builtin` names (`input_i64`/`input_str`/`input_more`) this backend
had never implemented — every program using them failed BEAM validation
outright (`UnsupportedOp: ... call_builtin is not in the BEAM builtin set`).
Full research + decision: `code/specs/BEAM07-beam-host-input.md`.

**New lowering**, confirmed against real `erl` (OTP 29, erts-17.0.5) before
writing any bytecode-emission code:

- `input_i64`/`input_str` are a "consuming read": `io:get_line('')` for a
  fresh line (returns a char-list, a newline-less char-list for the last
  line, or the atom `eof`), then `string:to_integer/1` (parse a leading
  integer, `0` on `{error,_}` or EOF — the same permissive contract every
  other backend's `input_i64` already uses) or `string:trim/3` (strip
  exactly one trailing `"\n"`, `""`/nil on EOF — matching
  `drain_stdin_line`'s "consume the delimiter, don't include it" contract).
- `input_more` (FlowMatic's EOF peek) has no native peek primitive on real
  `erl` (unlike C's `ungetc`): a one-line lookahead is cached in the process
  dictionary under a private `$`-prefixed key no BASIC/FlowMatic source
  identifier can ever collide with. `input_more` reads-and-caches without
  consuming; `input_i64`/`input_str` atomically read-and-clear via
  `erlang:put/2`'s "returns the OLD value" contract, so a peeked line is
  delivered to the very next consuming read exactly once.

**Two confirmed pre-existing framework bugs found and fixed along the way**
(both via real-`erl` access-violation crashes on round-trip tests, not
assumed):

1. **`erlang:put/2` must lower to `call_ext`, never `gc_bif2`.** Real `erlc`
   disassembly (`erlc -S`) confirms this directly: `erlang:get/1` compiles
   to a zero-GC `bif` (never allocates, safe via `gc_bif1`), but
   `erlang:put/2` — which can grow the process dictionary's hash table —
   always compiles to a genuine `call_ext`. The existing `global_store`
   lowering (and this slice's own first cut) used `gc_bif2` anyway, which
   passed every existing test because none had a SEPARATE heap-allocated
   value also live across the call — `gc_bif2`'s `Live` parameter cannot
   correctly protect it, because `erlang:put/2` does not honor a guard
   BIF's "only touch the declared Dest" contract. Two sequential
   `input_str`/`input_i64` reads in one function (exactly BASIC's `INPUT
   A\nINPUT B`/FlowMatic's `READ-ITEM` loop shape) is the first case in
   this codebase's history to combine "erlang:put/2 call" with "a REAL heap
   value must survive it", and it reproduced a genuine access violation
   every time. `global_store`'s own `gc_bif2` usage carries the identical
   latent bug — out of scope to fix here (pervasive, needs its own
   regression pass), tracked separately as
   [#15332](https://github.com/adhithyan15/coding-adventures/issues/15332).
2. **`allocate`'s Y-register slots need explicit zero-initialization.**
   `lower_iir_to_beam` emits `{allocate, StackNeed, Live}` for any function
   needing cross-call Y-register spilling, but never the `init_yregs` a
   real `erlc` always follows it with — a GC that runs before a slot's
   first write scans whatever stack garbage was already there as if it
   were a live term. Latent for the same reason as (1): no prior op put two
   independent call-sites each introducing a NEW live variable into a NEW
   Y-slot in one straight-line function. Fixed generally (every function
   allocating a stack frame benefits, not just the new host-input ops): a
   `move {a,0} {y,N}` (BEAM nil — an immediate, always GC-safe) for every
   slot immediately after `allocate`.

- `lower.rs`: new atoms/imports (`io:get_line/1`, `string:to_integer/1`,
  `string:trim/3`, plus `eof`/`undefined`/the empty-atom prompt/the private
  cache-key atom); new opcode constants `OP_IS_INTEGER` (45) and
  `OP_GET_TUPLE_ELEMENT` (66), both confirmed via
  `beam_opcodes:opcode/2` on this host's real `erl`; three new
  `call_builtin` match arms; the `live_across` liveness filter list gains
  `input_more`/`input_i64`/`input_str` (each emits a genuine `call_ext`
  somewhere in its expansion); a new `alloc_synth_label!` macro factoring
  out the repeated label-allocation boilerplate multi-label arms already
  had.
- `validate.rs`: Check 4's `"str"`-type_hint allow-list gains
  `"call_builtin"` (for `input_str`'s `"str"`-typed result); Check 6b's
  `call_builtin` name allow-list gains `input_more`/`input_i64`/
  `input_str`.
- 11 new tests (105 → 116): `test_103` (validation acceptance, all three
  builtins), `test_104`/`test_105`/`test_106` (instruction-shape: each
  builtin calls exactly the imports it should and none it shouldn't),
  `test_107`–`test_113` (real-`erl` round-trips: two sequential `input_i64`
  reads summed, two sequential `input_str` reads concatenated, `input_i64`
  EOF/parse-failure both return `0`, `input_more` peek-then-consume across
  two records with EOF, `input_more` double-peek doesn't double-consume,
  `input_str` EOF returns the empty string).
- Clippy with warnings denied is clean.

## 0.15.0 - 2026-09-15 - str-typed array elements reuse the :ets substrate (BEAM06)

Dartmouth BASIC's `DIM A$(n)` (`array<str>`) and its mixed numeric/string
`DATA` pool's string pool both failed BEAM VALIDATION outright
(`UnsupportedType: ... has type_hint "str"`) — `array_set`/`array_get` were
not in the validator's `"str"`-type_hint allow-list, and `iir-to-beam` had
no `str`-typed array element representation at all. Full research +
decision: `code/specs/BEAM06-string-array-representation.md`.

**Zero new representation work was needed.** A `str` value is already an
ordinary Erlang character list (the `"str_const"` scalar lowering), and
BEAM04's `:ets`-backed array substrate already stores arbitrary Erlang
terms natively — confirmed directly against real `erl` with a standalone
probe mirroring `iir-to-beam`'s exact `array_set`/`array_get` instruction
shape (round-trip, overwrite, concatenation of two round-tripped elements,
and the empty-string edge case all pass). Also traced BASIC's mixed
numeric/string `DATA` pool and confirmed it uses THREE separate parallel
typed arrays (kind/numeric/string), never one heterogeneous array — so no
tagged/variant element representation is needed anywhere in this backend.

- `validate.rs`: Check 4's `"str"`-type_hint allow-list gains `"array_set"`
  and `"array_get"`, mirroring the existing `str_const`/`str_concat`/
  `str_slice`/`call`/`ret`/`mov` entries. `alloc_array`'s `"array<str>"`
  type_hint was never rejected in the first place (Check 4 only matches
  the exact string `"str"`), so no change was needed there.
- `lower.rs`: the `alloc_array`/`array_set`/`array_get` `:ets`-dispatch
  conditions each widen from a single `== "array<f64>"`/`"f64"` check to
  also match `"array<str>"`/`"str"`. The emitted instruction sequence is
  byte-for-byte identical to the existing `f64` path — no branch on
  element type inside the lowering itself, because nothing about the BEAM
  instructions depends on it.
- New unit test `test_100_str_array_ops_use_ets_not_atomics`
  (instruction-shape): confirms an all-`str`-array module's emitted
  `call_ext`s target `ets:*`/`erlang:list_to_tuple/1` and none target
  `atomics:*`.
- New real-`erl` test `test_101_real_erl_string_array_set_get_roundtrip`:
  the exact shape of the promoted `DIM A$(2)` corpus row — `alloc_array`,
  two `str`-typed `array_set`s, two `array_get`s, `str_concat` — executed
  on real Erlang, printing `OK`.
- New real-`erl` test `test_102_real_erl_string_array_overwrite`: writes
  index 0 twice (`"lo"` then `"hi"`) and confirms the read-back is `"hi"`,
  proving `ets:insert` overwrites for string values exactly as
  `test_96_real_erl_float_array_overwrite` already proved for float
  values.

105 tests total (up from 102), all green; `cargo clippy --all-targets -- -D
warnings` clean.

## 0.14.0 - 2026-09-15 - call_closure liveness fix + mov ref<LispyPair> validator fix (VM-041)

**Fixed a confirmed silent-data-corruption bug (VM-D035):** `"call_closure"`
lowers to TWO `call_ext` instructions (`erlang:'++'/2` to build the combined
`caps ++ args` list, then `erlang:apply/3` to dispatch). Neither call was
wrapped in `save_live_across_imported_call!`/
`restore_live_across_imported_call!`, even though `call_closure` was already
listed in the `live_across` liveness match (the surrounding comment even
named the exact bug class, VM-D029, already fixed once for the six
`:atomics` ops). A `call_ext` clobbers every X-register; any SSA variable
live across a `call_closure` invocation had its value silently destroyed —
a wrong VALUE, not a crash — rather than raising an error. This was
CURRENTLY DORMANT before this release: no `lang_matrix.rs` row exercising
`call_closure` declared `Beam` yet.

- Both `call_ext` emissions in the `"call_closure"` lowering arm
  (`src/lower.rs`) are now wrapped in a SINGLE `save_live_across_imported_call!`
  / `restore_live_across_imported_call!` pair spanning both calls — the same
  pattern the `array_set` (f64/ets) arm already uses for its own two-call
  sequence (`list_to_tuple` then `ets:insert`). The call result is moved out
  of `x0` into the destination register BEFORE the restore runs (mirroring
  `alloc_array`'s ordering), since restore can write back into `x0` itself.
- New real-`erl` regression test,
  `test_98_real_erl_call_closure_survives_live_across_call`: a variable
  defined before `call_closure` and used after it is allocated `x0` — the
  exact register the closure dispatch's internal `caps -> x0` move clobbers
  first — and the test proves it survives with the correct value. Confirmed
  the test fails (`14` instead of the correct `106`) when the fix is
  reverted, proving the test actually exercises the bug.

**Also relaxed the validator to accept `"mov"` with a `ref<...>` type_hint**
(VM-041 discovery, made while probing Twig's `match`/`union` rows): Twig's
`if`/`match` codegen (`twig-ir-compiler::compiler.rs`'s `emit_move`) merges
each branch's result into one mutable "phi" variable via a typed `mov`,
using the SOURCE value's own inferred type as the `mov`'s type_hint. When a
branch's value is a cons cell (a `union` variant constructor's result, or
anything that started as `box`/`unbox` — which `lang-aot`'s
`concretize_scalar_any_for_beam` renames to `mov` without touching
type_hint), that type_hint is `ref<LispyPair>`, not a scalar — but the
validator rejected every `mov` with any `ref<...>` type_hint outright, even
though `lower.rs`'s `"mov"` arm already lowers it correctly for ANY
type_hint (an unconditional `{operand} -> {x,rd}` move, agnostic to what the
register holds). Added `"mov"` to the ref<...> accepted-ops match, mirroring
the existing `"str"` type_hint exception already there. Proven correct (not
just accepted) by a new real-`erl` test,
`test_99_real_erl_mov_ref_lispy_pair_lowers_correctly`, which merges two
cons cells built in the two arms of an `if` through the exact
mutually-exclusive two-`mov` pattern `emit_move` produces, and reads back the
correct one. This fix alone does NOT promote Twig's `match`/`union` corpus
rows — they hit a SEPARATE, deeper, still-open gap (the `alloc`+2×
`field_store` → `put_list` fusion only recognizes the three instructions
immediately adjacent; the union-variant constructor interleaves a `mov`
between them) — see `code/specs/LANG-VM-NON-ALGOL-BACKLOG.md`'s "VM-041"
section.

Suite: 102 unit/integration tests + 5 doc tests pass (up from 100 + 5),
including the two new tests above. All-target Clippy with warnings denied
is clean.

## 0.13.0 - 2026-09-15 - ets-backed f64 array representation (BEAM04)

`alloc_array`/`array_set`/`array_get` with `type_hint == "array<f64>"`/
`"f64"` now lower to Erlang's `:ets` module instead of `:atomics`.
`:atomics` can only hold 64-bit INTEGERS — every BASIC numeric-array write
previously traps at runtime (`{badarg,[{atomics,put,[Ref,Index,FloatValue],
...}]}`), confirmed on real `erl`. Full research + decision:
`code/specs/BEAM04-float-array-representation.md`.

- **Two candidates researched concretely against real `erl`/`erlc -S`, not
  guessed at:** (a) bit-reinterpret the f64 as an i64 via BEAM bit-syntax,
  keep `:atomics` — the bit pattern round-trips exactly, but the actual
  instruction shape needs three entirely new opcode families
  (`bs_create_bin`, `bs_start_match4`/`bs_match` with a nested `commands`
  operand list, and a typed `test bs_get_float2`) this backend has never
  implemented; (b) switch to `:ets`, which stores floats natively — needs
  **zero** new BEAM opcodes (`ets:new/2`/`ets:insert/2`/
  `ets:lookup_element/3` are ordinary `call_ext`s, the same shape `math:*`
  already uses; the `{Idx, Val}` insert tuple is built with `put_list` +
  `erlang:list_to_tuple/1`, the same list-construction op `call_closure`'s
  arg-list already uses). (b) was chosen — this backlog's own prior
  assumption that reusing `:atomics` would "likely" be simpler did not hold
  up once actually measured.
- **`alloc_array` (f64):** `x0 = 'farray' ; x1 = [] ; call_ext 2
  ets:new/2 ; dest = x0`. No size argument — `:ets` tables grow
  dynamically, so the length source is validated for shape but unused. A
  fixed table-name atom is safe to reuse across every call site: `ets:new`
  without `named_table` always returns a fresh, non-colliding table
  identifier (confirmed on real `erl`).
- **`array_set` (f64):** stage `Ref`/`Idx`/`Val` into scratch registers
  (same discipline as the existing `:atomics` staging), build `[Idx, Val]`
  with `put_list`, convert with `erlang:list_to_tuple/1` (`call_ext`), then
  `ets:insert(Tab, Tuple)` (`call_ext`). No index `+1` — unlike `:atomics`,
  `:ets` is not 1-indexed.
- **`array_get` (f64):** `ets:lookup_element(Tab, Idx, 2)` (`call_ext`)
  returns the value directly — no destructuring needed. Traps `badarg` on a
  missing key, the same failure mode `atomics:get` already has for
  out-of-range `array<i64>` reads.
- Every other array/tape use (Brainfuck's byte tape, the GOSUB
  return-address `array<i64>` stack, the `DATA` pool's kind array) is
  untouched — still `:atomics`. `add`/`sub`/`mul`/`cmp_*`/etc. need zero
  changes; they already lower generically over any register contents once a
  valid boxed float is there.
- **Known, documented limitation, not fixed:** unlike `atomics:new`,
  `ets:new` does not pre-zero N cells — reading a never-`array_set` index
  traps (`badarg`) instead of returning `0.0`. Not exercised by any
  promoted row (each writes every cell it later reads); pinned by a
  dedicated test (`test_97_real_erl_float_array_unset_read_traps`) rather
  than left to regress silently.
- New tests: `test_94_f64_array_ops_use_ets_not_atomics` (instruction-shape:
  confirms the actual `call_ext` operands, not just import-table presence —
  every import is pre-registered unconditionally at module setup, so
  import-table presence alone can't distinguish "calls atomics" from "the
  backend always reserves the slot"), plus three real-`erl` integration
  tests: `test_95_real_erl_float_array_set_get_roundtrip` (the promoted
  1-D-array row's exact shape), `test_96_real_erl_float_array_overwrite`
  (re-`array_set` at the same index replaces, not duplicates), and
  `test_97_real_erl_float_array_unset_read_traps` (the limitation above,
  pinned as an intentional trap). 104 unit/integration tests + 5 doc tests
  pass (up from 100). All-target Clippy with warnings denied is clean.

## 0.12.0 - 2026-09-15 - math:* transcendentals and real_to_int_floor (VM-LOOP-24)

A probe-first sweep of Dartmouth BASIC's remaining non-`INPUT` corpus rows
found 5 that need new but bounded/mechanical lowering, mirroring `f64_pow`'s
existing `call_ext` shape exactly. Full design + probe transcript:
`code/specs/BEAM03-float-lowering.md` §9.

- **`f64_sqrt`/`f64_sin`/`f64_cos`/`f64_ln`/`f64_exp`/`f64_atan`/`f64_tan`
  (new ops, no prior lowering):** each lowers to a `call_ext` targeting a
  new single-arity `math:*` import (`math:sqrt/1`, `math:sin/1`,
  `math:cos/1`, `math:log/1` — natural log, matching BASIC's `LOG`/IIR
  `f64_ln` — `math:exp/1`, `math:atan/1`, `math:tan/1`) — confirmed by real
  `erlc -S` disassembly to be ordinary `math` module functions, never
  loader-recognized guard BIFs, so none can use `gc_bif1`. Each reuses the
  `f64_pow` staging pattern with ONE operand instead of two: stage into a
  scratch register above `next_reg`, `save_live_across_imported_call!`,
  move into `x0`, `call_ext 1 {u,import_idx}`, move the result to the
  destination, `restore_live_across_imported_call!`. All seven joined the
  `live_across` call-list match (the same invariant `f64_pow` joined in
  0.11.0 — an omission there silently destroys a live variable's value, not
  a crash).
- **`real_to_int_floor` (new op, no prior lowering):** lowers to a
  `gc_bif1` targeting a new `erlang:floor/1` import — UNLIKE the `math:*`
  ops above, `erlang:floor/1` IS a loader-recognized guard BIF (confirmed,
  also via `erlc -S`, to disassemble to the same generic `{gc_bif,floor,
  ...}` shape `int_to_real`/`real_to_int_trunc` already use), so it joins
  THEIR match arm instead of the new `call_ext` family, despite being
  adjacent in the frontend's own `INT(X) = real_to_int_floor + int_to_real`
  lowering.
- Proven with new unit tests: instruction-shape tests for all 8 ops
  (`call_ext`-not-`gc_bif`/`gc_bif1`-not-`call_ext`, plus the correct new
  import-table entry for each), and real-`erl` integration tests: all 7
  transcendentals chained in one module against their exact Dartmouth BASIC
  corpus arguments (`SQR(49) + SIN(0) + COS(0) + LOG(1) + EXP(0) + ATN(0) +
  TAN(0)` truncated = `9`) and `real_to_int_floor(3.7)` = `3`.
- No new platform-limitation surface: every one of these ops is a direct
  libm binding on both Erlang's `math` module and the `vm-core` oracle, so
  they agree on every finite input; none of the promoted rows reach a
  non-finite result.

## 0.11.0 - 2026-09-15 - neg(f64) and f64_pow (BEAM03 continuation)

Second bounded BEAM03 slice, continuing the f64 lowering track. Full design:
`code/specs/BEAM03-float-lowering.md` §8.

- **`neg`(f64): no lowering change.** The existing `"neg" | "not"` arm
  already dispatches unconditionally to `erlang:-/1` (`gc_bif1`), and
  Erlang's unary minus is already polymorphic over integer and float
  operands — unlike `div` (VM-D034), there is only one operator, not two.
  The arm's only per-`type_hint` branch (the `u4`/`u8` narrowing mask) never
  matches `"f64"`, so a float `neg` already took the correct unmasked path.
  Proven with new unit tests (`gc_bif1` count, no masking `gc_bif2`) and
  real-`erl` integration tests (double negation, and a combined case
  chaining `neg` + `f64_pow` in one module).
- **`f64_pow` (new op, no prior lowering at all):** lowers to a `call_ext`
  targeting a new `math:pow/2` import — NOT `gc_bif2`, because `math:pow/2`
  is an ordinary Erlang function, not a loader-recognized guard BIF (unlike
  `add`/`sub`/`mul`/`int_to_real`/`real_to_int_trunc`, all of which ARE
  guard BIFs). Both source registers are staged into scratch registers
  above `next_reg` before the call (the same parallel-move-hazard avoidance
  `str_index`'s `lists:nth/2` call already uses), the call clobbers all
  x-registers so it participates in the existing `live_across`
  save/restore-around-call-ext machinery (added to that match list — an
  omission there silently destroys a live variable's value, not a crash),
  and the result is moved to the destination register.
- Real-`erl` proof: `f64_pow(2.0, 10.0)` truncates to `1024`; the combined
  `neg`+`f64_pow` case reproduces the `4 ^ 0.5` BASIC row's arithmetic
  (`neg(-4.0)` = `4.0`, then `pow(4.0, 0.5)` = `2.0`) in one process.
- No new platform-limitation surface: `f64_pow`'s Inf/NaN behavior is the
  same already-documented Erlang-floats-are-not-full-IEEE-754 gap `div` has
  (BEAM03-float-lowering.md §6), not newly discovered here and not
  reachable by the promoted `lang-aot` corpus row.

## 0.10.0 - 2026-09-15 - f64 lowering (BEAM03): const, arithmetic, comparison, conversion

`iir-to-beam` previously had **zero** `f64`/`Float` support at all — every
`const` with an `Operand::Float` source was unconditionally rejected by
`validate_for_beam`. This blocked Dartmouth BASIC's entire numeric corpus on
BEAM (BA7-1b routes every scalar numeric value, even an integer-spelled
literal like `PRINT 42`, through the shared `f64` track). Full design and
real-`erl` verification method: `code/specs/BEAM03-float-lowering.md`.

**New/changed ops:**

- `const` with `Operand::Float` and `type_hint == "f64"` is now accepted
  (previously rejected unconditionally) — lowers to a `move` referencing a
  new module-level `LiteralPool` (dedups by exact bit pattern, mirroring the
  existing `AtomTable`/`ImportTable` pattern) via `ir-to-beam` 0.4.0's new
  `literal_operand`/`LitT`-chunk infrastructure. Any type_hint other than
  `"f64"` on a float const is still rejected.
- `int_to_real` / `real_to_int_trunc` (new ops, no prior lowering at all):
  single-argument `gc_bif1` calls to `erlang:float/1` / `erlang:trunc/1`
  respectively — the same shape already used for `neg`/`not`.
- `add`/`sub`/`mul`/`cmp_eq`/`cmp_ne`/`cmp_lt`/`cmp_le`/`cmp_gt`/`cmp_ge`
  needed **no code changes at all**: they already lower generically over
  `Operand::Var` registers regardless of the term type the register holds
  (confirmed by disassembling real compiled Erlang: `is_lt`/`is_eq` are the
  same generic term-comparison opcodes for floats as for integers). Once
  `const` can put a valid boxed float into a register, these "just work".

**VM-D034 (discovered while writing the real-`erl` div test):** `div`
**does** need a code change — `erlang:div/2` (the existing i64 lowering's
BIF) requires both operands to be integers and traps (`badarith`) on a
float; confirmed with `erlang:div(10.0, 4.0)`. Unlike `+`/`-`/`*`
(`erlang:'+'`/`'-'`/`'*'`, already polymorphic over int/float), Erlang
division has two distinct operators with no shared polymorphic form. Fixed
by dispatching `"div"` to a new `erlang:'/'/2` import specifically when
`type_hint == "f64"`, leaving the i64 `erlang:div/2` path unchanged. `mod`
has no f64 case in the current corpus and was deliberately left unfixed
(documented in the match arm) — a future f64 `mod` would hit the same trap.

**Known, documented, out-of-scope gap:** general float division by zero.
Real Erlang floats cannot represent IEEE-754 Inf/NaN at all — `X/0.0` raises
`badarith`, and the ETF decoder itself refuses a non-finite float bit
pattern (`binary_to_term` → `badarg`). This diverges from the `vm-core`
oracle's documented IEEE-754 contract (matched by LLVM/WASM/JVM/CLR `fdiv`).
Not reachable by the two rows promoted with this release (every divisor is
a compile-time nonzero constant), but a real gap for a future frontend
program that divides by a runtime zero. See `BEAM03-float-lowering.md` §6
for the two possible directions — deliberately left as an open design
question, not guessed at.

**Tests:** new unit tests (literal-pool dedup, `int_to_real`/
`real_to_int_trunc` `gc_bif1` shape) plus three new real-`erl` integration
tests in `tests/test_backend.rs` (float arithmetic incl. division by a
nonzero constant, float comparisons, `int_to_real`/`real_to_int_trunc`
round-trip) — all executed against real Erlang, not just validated for
shape. `lang-aot` promotes the two Dartmouth BASIC numeric-baseline
`lang_matrix` rows to `Beam` in the same PR (see its own changelog).

## 0.9.3 - 2026-09-12 - add `str_len`/`str_index` (VM-040 COBOL BEAM STRING SIZE/delimiter)

Added two new string ops needed by the next COBOL BEAM promotion batch:
COBOL's `STRING ... DELIMITED BY delim` and `UNSTRING` both scan a sending
field character-by-character (`cobol-iir-compiler::emit_prefix_before_delim`
and `emit_unstring`'s comment: "the whole scan below reads it purely as a
string register (`str_len`/`str_index`/`str_slice`)"). The four rows this
slice promotes are three `DELIMITED BY SIZE` rows (already representable with
`str_concat`/`str_slice`/`const`, already proven) and one `DELIMITED BY ","`
row, which is the first COBOL BEAM row to actually need the per-character
scan — so `str_len`/`str_index` had no BEAM lowering before this release
(compiling that row previously failed cleanly with `UnsupportedOp: … "str_len"`,
caught by the crate's own exhaustive lowering fallback, never silently).

`str_len` lowers to `erlang:length/1` — a recognized guard BIF, reusing the
same `gc_bif1` pattern `neg`/`not` and `str_slice`'s own bounds check already
use, and the same `import_length` `str_slice` already registered. No bounds
concern: length has no failure mode.

`str_index` lowers to `lists:nth(idx+1, source)` via `call_ext` (new
`lists:nth/2` import). Unlike `str_slice`'s `lists:sublist/3` gap (VM-D032,
0.9.2 below), `lists:nth`'s own two clauses have no case for `N =< 0`, and
recursing past the list's end always lands on `nth(K, [])` for some `K >= 1`,
which also matches neither clause — both out-of-range directions already
raise `function_clause` on their own. So converting the 0-based IIR index to
`nth`'s 1-based index is *itself* what makes the host's native failure mode
line up exactly with `str_index`'s documented contract
(`vm-core::dispatch::handle_str_index`: trap when `idx < 0 || idx >= len`) —
no separate explicit guard was needed here, in contrast to `str_slice`.
Checked as part of this same slice: the `atomics`-backed `array_get`/
`array_set`/`load_byte`/`store_byte` lowering (already shipped) has the same
property — `atomics:get/put` themselves enforce a strict `1..size` range,
stricter than `sublist`'s leniency, not weaker — so no other BEAM string/array
op was found relying on incidental host leniency the way `str_slice` did.

Four new real-`erl` regressions: `test_75_real_erl_str_len` and
`test_76_real_erl_str_index` (basic correctness), plus
`test_77_real_erl_str_index_traps_at_length` /
`test_78_real_erl_str_index_last_valid_index_is_in_bounds` (the same
trap/boundary-control pair shape `test_73`/`test_74` established for
`str_slice`). Three new `validate_for_beam` unit tests pin the operand-shape
checks (`str_len_and_str_index_are_accepted`, `str_len_wrong_arity_is_rejected`,
`str_index_wrong_arity_is_rejected`).

## 0.9.2 - 2026-09-11 - `str_slice` fails closed on out-of-range bounds (VM-040 COBOL BEAM refmod MOVE/trap)

Fixed a real defect found while probing the next COBOL BEAM reference-
modification rows for promotion. `str_slice` lowered straight to
`lists:sublist(List, Start+1, Len)`, which is NOT a faithful implementation
of the documented `str_slice` contract every other backend already enforces
(`vm-core::dispatch::handle_str_slice`: trap when `start < 0 || end < start
|| end > len`). `lists:sublist` is far more lenient: when `Start` is in range
but `Start + Len - 1` runs past the source list, it silently returns a SHORT
result instead of raising — `sublist("ABCDE", 4, 5)` (asking for
`[3, 8)` of a 5-character string) returned `"DE"` (2 characters) instead of
failing closed. Only `Start =< 0` happened to raise on its own (a
`function_clause` error, an accident of `sublist`'s own guard clauses, not a
contract).

`str_slice`'s lowering now computes `length(List)` (`erlang:length/1`, a
recognized guard BIF, via the same `gc_bif1` pattern `neg`/`not` already use)
and explicitly checks all three predicates with `is_ge` conditional
branches — reusing the exact label-allocation/branch pattern `cmp_*` already
established — before ever calling `sublist`. Any violation jumps to a shared
trap block that calls `erlang:error(badarg)` (`call_ext` to `erlang:error/1`,
which unconditionally raises); the in-bounds path falls through unchanged.

Two new real-`erl` regressions pin this directly at the `iir-to-beam` level:
`test_73_real_erl_str_slice_traps_end_past_length` (the exact silent-
truncation case above, which must now fail closed) and
`test_74_real_erl_str_slice_end_equal_to_length_is_in_bounds` (the boundary
control — `end == length` is NOT past the end, so it must still succeed,
proving the check is `end > len`, not an off-by-one `end >= len`). Both
existing `str_slice` regressions (`test_70`, `test_71`) still pass unchanged,
confirming no regression to in-bounds slicing.

## 0.9.1 - 2026-09-10 - pin the `getchar` refusal (VM-042/VM-D031)

Test-only. `brainfuck-iir-compiler`'s README long claimed BEAM tape mutation
was intentionally unsupported; that was true when written (2026-05-22) but
went stale the moment PR #11343 (2026-08-13) added `:atomics`-backed
`alloc_bytes`/`store_byte`/`load_byte` here, explicitly to unblock Brainfuck.
A real `erl` probe (VM-D031, logged in `LANG-VM-NON-ALGOL-BACKLOG.md`) found
three of Brainfuck's six matrix rows already execute correctly through this
crate's existing `store_byte`/`putchar` lowering — no code change was needed
in this crate to support them.

The one part of the old claim that IS still true: `,` (read) needs a
`getchar` builtin, and this crate has none — `call_builtin` already refuses
it with `UnsupportedOp: … "getchar" is not in the BEAM builtin set`. Added
`call_builtin_getchar_rejected_but_putchar_accepted` to pin that refusal
explicitly (naming `getchar`, not a generic failure) and, as its control,
that `putchar` — the SAME `call_builtin` allowlist check, and the builtin the
three newly-promoted Brainfuck rows depend on — remains accepted. This
distinguishes the real, still-open gap (host input, VM-060b, shared with
every other frontend's BEAM input rows) from the now-corrected "mutable tape
doesn't work" premise.

## 0.9.0 - 2026-09-09 - `str_slice` (VM-040 COBOL BEAM signed/algebra probe)

Added `str_slice` to the ASCII string subset: a fixed- or computed-bounds
`[start, end)` byte range of an existing string, lowered to
`lists:sublist(List, Start+1, Len)` via `call_ext` (BEAM strings are
character lists — see `str_const` — and `lists:sublist` is 1-indexed and
takes a count, not an end offset, so the call site converts both). Promoted
by VM-040's COBOL signed/algebra BEAM probe, whose truncating `MOVE`
(`cobol-iir-compiler`'s `move_char_item`) is the first COBOL BEAM row to emit
`str_slice` — every prior BEAM row's DISPLAY-formatting used only
`str_const`/`str_concat`/`putchar`.

Like `str_concat`, `lists:sublist` is an ordinary exported function (not a
loader-recognized BIF), so it goes through `call_ext`, which clobbers every
x-register; `str_slice` is now registered with the liveness pass that saves
variables across such calls (the same list `store_byte`/`array_set`/
`call_closure` are on — an op emitting `call_ext` and missing from that list
has its live variables silently destroyed, not crashed). Its three arguments
are staged through scratch registers above `next_reg` before the call,
mirroring `store_byte`/`array_set`'s existing parallel-move-hazard discipline
(moving operands straight into x0/x1/x2 can clobber a source still needed for
another argument).

New tests (`test_70_real_erl_str_slice`, `test_71_real_erl_str_slice_survives_live_across_call`)
run on real `erl`; `str_slice_wrong_arity_is_rejected` and an extended
`ascii_string_subset_passes_validation` cover the validator's new shape
check.

### Fixed (transitively, via `ir-to-beam` 0.3.0)

The same probe exposed — independently of `str_slice` — that large positive
`const` literals could silently come back negative on real BEAM (a COBOL
`COMPUTE`'s scale-12 intermediate, `2 * 1_000_000_000_000`, was the actual
repro). The bug lives in `ir-to-beam`'s compact-term encoder, not in this
crate's lowering; see `ir-to-beam`'s changelog for the fix. New end-to-end
test `test_72_real_erl_large_positive_const_stays_positive` pins the observed
behavior at this crate's `const`-lowering boundary.

## 0.8.0 - 2026-08-13 - mutable memory via `:atomics`

The six memory/array ops now lower: `alloc_bytes`, `alloc_array`, `store_byte`,
`load_byte`, `array_set`, `array_get`. This unblocks Brainfuck (which needs a
mutable tape) and array-using programs on the BEAM column.

**Why `:atomics`.** BEAM has no raw memory — no linear address space, and every
term is immutable — so `alloc_bytes` cannot be "N bytes at an address" the way
it is on every other backend; it has to become a runtime object. `atomics` is a
fixed-size, off-heap array of 64-bit integers with destructive O(1) `get`/`put`
(OTP 21.2+; CI pins 27.3.4.11). The alternatives all lose: `array` is persistent
and O(log n), so every write would have to be threaded back through the caller;
ETS copies the term into the process heap on every read; a binary costs O(n) per
mid-array write, which is fatal for a tape that writes constantly.

Three things here fail SILENTLY — wrong values, not crashes — and each has a
run-verified test under real `erl`:

* **`atomics` is 1-indexed, IIR is 0-indexed.** Every index gets +1. An
  off-by-one does not raise; it reads or writes the neighbouring cell. The test
  writes indices 0 and 3 with different values so a uniform shift cannot pass.
* **BEAM integers are arbitrary precision and never wrap.** `store_byte` masks
  with `band 255`, so storing 300 reads back as 44. `array_set`/`array_get` do
  NOT mask, and a separate test pins that — otherwise a lowering that masked
  everywhere would still look correct.
* **Every op that emits a `call_ext` must be registered with the liveness
  pass.** A call clobbers the x-registers, and the pass previously recognised
  only `call`/`call_ext`/`str_concat`/`print_str`, so the new ops had their live
  variables destroyed: `atomics:get` received `(1, 45)` instead of `(Ref, 1)`
  because an earlier `atomics:put` return had overwritten the reference. Both
  tests go red with that one list entry removed.

Arguments are staged through scratch registers before being moved into
x0/x1/x2, because moving them directly is a parallel-move hazard — writing x1
can clobber a source still sitting in x1.

Four defects found in security review, each confirmed by executing emitted
bytecode rather than by reading the diff, and each now pinned by a test that
goes red without its fix:

* **Loop-carried liveness was not modelled** (the serious one). `last_use` was a
  maximum TEXTUAL index, so a backward jump was invisible: a variable whose last
  textual read sits at the bottom of a loop looked dead there and was never
  spilled, and the `atomics:put` inside the loop clobbered it. That is precisely
  the Brainfuck tape loop — the motivating workload — and the straight-line
  tests could not reach it. `last_use` is now extended across backward branches
  to a fixpoint. This also repairs the same pre-existing hole for a plain `call`
  inside a loop.
* **`call_closure` was missing from the call list**, though it emits two
  `call_ext`s. A variable live across a closure call was silently destroyed
  (a repro returned 16 instead of 15).
* **`meta.next_reg + N` could overflow `u8`** — a panic in debug and, worse, a
  silent wrap in release that put a masked byte into a live variable's register.
  Now guarded with `checked_add`, matching the existing guards on the closure
  and global paths.
* **Scratch registers holding heap terms sat above `live` across a GC-capable
  `gc_bif2`.** All scratch registers are now staged with valid terms first and
  `live` is raised to cover them, so a collection cannot leave a stale pointer.

## [0.7.0] — 2026-07-30 — ASCII runtime string ordering

Add `str_cmp` for validated printable-ASCII character lists. The lowering uses
native `is_eq_exact` and `is_lt` term tests to materialize `-1`, `0`, or `1`,
which preserves lexical order and the shorter-prefix rule without an imported
runtime helper. A real `erl` test now executes an ALGOL procedure result copied
to a local, lexically compares it, prints it, and returns 42.

## [0.6.0] — 2026-07-30 — ASCII runtime strings

Add a deliberately narrow, executable string subset using proper Erlang
character lists: `str_const`, `str_concat` via `erlang:'++'/2`, `str_eq` via
exact term equality, and `print_str` via `io:put_chars/1`. String values can
therefore cross ordinary calls and returns. Imported concat/output calls now
participate in the existing Y-register liveness preservation.

`str_const` accepts printable ASCII plus tab/newline/carriage return only;
Unicode-aware strings and richer operations remain rejected. A real `erl` test
executes an ALGOL procedure result copied to a local, compared, printed, and
returned.

## [0.5.0] — 2026-06-10 — McCarthy predicates: ATOM / EQ / COND (W10, F3–F5)

Lower the McCarthy predicate `call_builtin`s to native Erlang type/equality
guards, each producing a 0/1 boolean via the same synthesis the `cmp_*` ops use
(preload 0 → test that branches to a synth label on FALSE → move 1 → label):
- `pair?`  → `is_nonempty_list` (opcode 56) — a McCarthy cons IS a list cell `[H|T]`.
- `equal?` → `is_eq_exact` (`=:=`).
- `not`    → `is_eq_exact x 0` (logical `x == 0`).
`COND` reuses the existing `jmp_if_true`/`jmp_if_false`. Removed `call_builtin`
from `UNSUPPORTED_OPS`; the lowering arm returns `UnsupportedOp` for any builtin
outside the predicate set. The native-Erlang twins of the JVM instanceof/ixor/
if_icmpeq and the CLR isinst/xor/ceq.

All notable changes to this crate are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [0.4.2] — 2026-05-22

### Added — handle the universal `mov` opcode

- `lower.rs`: new match arm `"mov" => …` that lowers `mov dest = src`
  to a single BEAM `move {x,src_reg}, {x,dest_reg}` register copy.

### Why this matters

Before this fix, frontends that emit the IIR canonical `mov` (e.g.
`dartmouth-basic-iir-compiler` for `LET` statements,
`oct-iir-compiler` for `let`) compiled cleanly through the AOT chain
(`lang-aot` rewrites `mov` → typed `mov_<ty>` CIR before the native
backends see it) but **panicked** when handed to
`IIRBeamCodeGenerator::generate`:

```text
IIRBeamCodeGenerator::generate called on invalid IIRModule:
  function "main": unsupported op "mov"
```

The validator accepted the module (mov wasn't in `UNSUPPORTED_OPS`),
but the codegen had no lowering rule.  Now both the JIT chain
(vm-core + jit-core, via the companion `vm-core` 0.2.1 release) and
the BEAM target accept `mov` directly — closing the gap shown by a
5-frontend × 4-backend probe matrix run after the vm-core fix.

### Tests

- `mov_lowers_to_beam_move_between_registers`: feeds a 3-instr
  module (`const 42 → a; mov b = a; ret b`) and asserts at least two
  `OP_MOVE` instructions appear in the output (one from `const`, one
  from `mov`).  Before this fix the codegen panicked.

## [0.4.1] — 2026-05-13

### Added

- **Y-register (stack-slot) support** — functions that make internal `call`
  or `call_ext` instructions now emit `{allocate, StackNeed, Live}` at
  function entry and `{deallocate, StackNeed}` on every return path.
  Values that are live across a call are saved to Y-registers before the
  call and restored afterwards, matching the BEAM calling convention where
  all X-registers are caller-saved.
  Live-across-call analysis is done with a lightweight def-pos/last-use
  pass over the IIR instruction list.
- **`OP_ALLOCATE` (12) and `OP_DEALLOCATE` (18) constants** — added alongside
  the existing opcode constants, with full literate-programming explanations.

### Fixed

- **Y-register overflow guard** — `y_reg_map.len() as u8` previously silently
  truncated to 0 when more than 255 live-across-call variables were present.
  Now returns `IIRBeamError::UnsupportedOp` with a clear message before the
  truncation can happen.  BEAM Y-registers are 8-bit (0–255).
- **`jmp_if_true` / `jmp_if_false` synthesis** — replaced the old three-
  instruction pattern (`is_eq_exact + jump + label`) with the minimal correct
  single-instruction form:
  - `jmp_if_true`  → `is_eq_exact  {f,target} cond 0`
    (BEAM fails = jumps to target when `cond != 0`, i.e. TRUE)
  - `jmp_if_false` → `is_ne_exact  {f,target} cond 0`
    (BEAM fails = jumps to target when `cond == 0`, i.e. FALSE)
  The previous synthesis used a synthetic fall-through label that inverted
  the branch sense, which was semantically wrong.  Tests updated to match.

## [0.4.0] — 2026-05-12

### Fixed (OTP 28 runtime compatibility — BEAM opcode correctness)

This release fixes five bugs in `lower.rs` that prevented generated `.beam`
files from loading under OTP 28.  The root causes were discovered by comparing
`erlc`-compiled hexdumps against generated output, and by querying
`beam_opcodes:opcode/2` directly.

#### Corrected opcode numbers

Four opcode constants were wrong, causing the VM to execute unrelated
instructions:

| Constant | Old value | New value | Old opcode | Correct opcode |
|---|---|---|---|---|
| `OP_JUMP` | 36 (`int_bsl`) | **61** | shift-left | unconditional branch |
| `OP_IS_LT` | 47 (`is_number`) | **39** | type guard | signed less-than |
| `OP_IS_GE` | 48 (`is_atom`) | **40** | type guard | signed ≥ |
| `OP_CALL_EXT` | 6 (`call_only`) | **7** | tail call | regular external call |

#### gc_bif2 / gc_bif1 import-index operand type

- The import index in `gc_bif2` and `gc_bif1` must be a **U-type** (tag `0`)
  compact term, not an A-type (tag `2`) atom reference.  OTP 25+ changed
  the operand encoding; using A-type caused `{undef, [{M,F,A,[]},...]}` at
  runtime because the VM decoded the index as an atom selector, not a BIF
  index.  All 6 call sites (`add`, `sub`, `mul`, `div`, `mod`, `neg`,
  arithmetic comparisons, global_store/global_load, io_out, and the closure
  `erlang:'++'` and `erlang:apply`) changed from
  `BEAMOperand::a(import_idx)` to `BEAMOperand::u(import_idx as u64)`.

#### BEAM nil encoding

- BEAM's compact-term encoding reserves atom index 0 as the **empty list
  (`[]`)**.  Atom indices for user-defined atoms start at 1.  Four
  occurrences of `BEAMOperand::a(atom_nil)` (which looked up the atom-table
  index for the literal atom `'[]'`) were replaced with
  `BEAMOperand::a(0)`.  Using `atom_nil` put the *atom* `'[]'` in a register
  rather than a proper nil; `erlang:'++'` then rejected it with `{badarg,...}`.

#### `max_opcode` field in Code chunk header

- Changed from `0` (derived lazily from the instruction stream — always
  too low) to the hard-coded value **`177`**, which is what `erlc` 28.4.1
  emits.  The OTP 28 C-loader requires `max_opcode ≥ ~169`; a value of 0
  or 125 triggers "compiled for an old version" even after the AtU8/Attr/Meta
  fix.

#### Real-ERL round-trip tests now pass

- **Test 65** (`test_65_real_erl_arithmetic`) — re-enabled; passes with
  OTP 28 loader after AtU8/Attr/CInf/Meta and max_opcode fixes.
- **Test 66** (`test_66_real_erl_closure_adder`) — re-enabled; passes after
  all five fixes above (opcodes, import operand type, nil encoding).
- Both tests were previously marked `#[ignore]` with "pre-OTP-25 format"
  notes; those annotations are removed in this release.

---

## [0.3.0] — 2026-05-12

### Added (LANG35 — Closure Backend Integration)

#### Validator accepts closure opcodes

- `validate_for_beam` now accepts `alloc_closure` and `call_closure` (LANG34
  opcodes) instead of returning `UntypedInstruction` for them.  The validator
  still rejects `call_builtin "make_closure"` / `"apply_closure"` patterns,
  which should be lowered by `iir-builtin-lowering` before reaching a backend.

#### BEAM lowering for `alloc_closure`

- Encodes a closure as a BEAM cons-cell list: `[fn_atom | captures]`.
  - `srcs[0]` must be `Operand::Str(fn_name)` — the callee atom is interned
    into the module atom table at lowering time.
  - `srcs[1..]` are capture variables, each resolved to its x-register.
  - Emits one `put_list` per capture variable (right-fold: innermost cons
    first).  Zero captures → a single `put_list(fn_atom, nil)`.
  - The final cons-cell head is stored in `instr.dest`.

#### BEAM lowering for `call_closure`

- Dispatches a closure via `erlang:apply/3`:
  1. `srcs[0]` is the closure handle (cons-cell list `[fn_atom | caps]`).
  2. Uses `get_list` to split the list into `head` (atom) and `tail` (caps).
  3. Appends user args to caps via `erlang:'++'`/2 (BIF import).
  4. Calls `erlang:apply(Module, Atom, ArgList)` via `erlang:apply/3` (BIF import).
  - Both `erlang:'++'/2` and `erlang:apply/3` are registered as BIF imports.
  - 4 scratch registers are allocated beyond the function's max register.

#### Tests (59–66)

- Tests 59–61: validator acceptance — `alloc_closure` / `call_closure` pass
  validation; `call_builtin "make_closure"` is still rejected.
- Tests 62–64: lowering checks — correct number of `put_list` opcodes for
  0 and 2 captures; `call_closure` emits `get_list` + 2× `call_ext`.
- Test 65 (`test_65_real_erl_arithmetic`): **ignored** — `encode_beam` in
  `ir-to-beam` produces pre-OTP-25 BEAM format rejected by OTP 28 with
  "compiled for an old version".  Requires `Meta` chunk + new `AtU8`
  negative-count encoding to fix.
- Test 66 (`test_66_real_erl_closure_adder`): **ignored** — same root cause
  as test 65.

---

## [0.2.0] — 2026-05-11

### Added (LANG32 — Global Variables and I/O)

#### Global variable support via BEAM process dictionary

- `global_store "x", %v` → `erlang:put(x, %v)` via `gc_bif2`.
  Each global name becomes a BEAM atom constant.
- `global_load "x" → %r` → `erlang:get(x)` via `gc_bif1`, result
  moved to `%r`.
- Atom pre-registration: `erlang:put/2` and `erlang:get/1` BIF
  imports are added to the atom and import tables during module init.

#### I/O support

- `io_out %v` → `erlang:display(%v)` via `gc_bif1`.
  The `erlang:display/1` BIF prints any BEAM term to stdout.

---

## [0.1.0] — 2026-05-11

### Added

- `validate::validate_for_beam(module: &IIRModule) -> Vec<String>` — pre-flight
  validation pass that rejects modules containing BEAM-incompatible instructions
  or types before any lowering starts. Catches:
  - Empty module (no functions)
  - Empty function (function with no instructions)
  - Untyped instructions (`type_hint == "any"` or `"polymorphic"`)
  - Unsupported types (`"str"`, `ref<…>`, float constants)
  - Unsupported opcodes (`call_builtin`, `io_in`, `io_out`, `cast`, memory ops,
    GC ops, `safepoint`)

- `lower::IIRBeamConfig` — lowering configuration, currently just `module_name`.
  Implements `Default` (uses `"iir_module"`) and `new(module_name)`.

- `lower::IIRBeamError` — typed error variants:
  `ValidationFailed`, `UnsupportedOp`, `UnsupportedType`, `UndefinedLabel`,
  `UndefinedVariable`, `InvalidOperand`. Implements `Display` and `std::error::Error`.

- `lower::lower_iir_to_beam(module: &IIRModule, config: &IIRBeamConfig) -> Result<BEAMModule, IIRBeamError>` —
  two-pass lowering algorithm:
  - Pass 1 per function: assign x-registers to params and variable names, scan
    `label` instructions and assign globally-unique BEAM label numbers.
  - Emit `func_info` preamble for each function (`{label,N}`, `{func_info,...}`,
    `{label,N+1}`).
  - Pass 2 per function: translate each `IIRInstr` to BEAM instructions.
  - Build atom table, import table, exports, and final `BEAMModule`.

- Supported IIR opcodes:
  `const` (Int + Bool), `add`, `sub`, `mul`, `div`, `mod`, `neg`,
  `and`, `or`, `xor`, `not`, `shl`, `shr`,
  `cmp_eq`, `cmp_ne`, `cmp_lt`, `cmp_le`, `cmp_gt`, `cmp_ge`,
  `label`, `jmp`, `jmp_if_true`, `jmp_if_false`,
  `ret`, `ret_void`, `call`, `load_reg`, `store_reg`, `type_assert`.

- `codegen::IIRBeamCodeGenerator` — thin adapter that wires `validate_for_beam`
  and `lower_iir_to_beam` behind the `name()` / `validate()` / `generate()` API.

- Re-exported `BEAMModule` and `encode_beam` from `ir-to-beam` for convenience.

- 45 integration tests in `tests/test_backend.rs` covering validation, lowering,
  instruction emission, register allocation, export table, multi-function modules,
  call sequences, and comparison synthesis.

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

## 0.18.0 — BEAM09 byte input (2026-09-19)

Lower `getchar` with `io:get_chars/2`, EOF zero and imported-call liveness. Byte-oriented hosts must launch Erlang with `-kernel standard_io_encoding latin1`; text-language hosts retain their encoding.

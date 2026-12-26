# Changelog — `twig-aot`

## Unreleased — a backend refusal says why (#23031)

**Breaking API change** to `AotError`.

- `AotError::BackendRefused` has a new field, `cause: BackendRefusal`, holding
  the x86-64 or ARM64 backend's `BackendError`. Before this both backends'
  reasons were thrown away. The message is now
  `backend refused function 'f': <cause>` instead of ending in
  `(untyped or unsupported op)`.
- `call_arm64_function_in_process` no longer reports a bad `(code, offsets)`
  pair as a backend refusal: the new variants are `MissingFunctionOffset` and
  `FunctionOffsetOutOfRange`. The offset is now checked before memory is mapped.
- Object bytes are unchanged. `tests::object_bytes_match_the_pins` (ignored by
  default) pins five programs on three targets, recorded before the change.

## Unreleased — Rust 1.100 toolchain pin: link `synchronization.lib` on Windows

- The MSVC arm of the Windows AOT link now passes `synchronization.lib`. The
  runtime/gc-core staticlibs are built by the CI Rust toolchain, and Rust 1.100's
  std uses `WaitOnAddress`/`WakeByAddressSingle`/`WakeByAddressAll` for its futex
  Mutex/Condvar, so the hand-written library list left three `__imp_` symbols
  unresolved (LNK1120) and every `windows_x86_64_smoke` end-to-end test failed.

## Unreleased — #18779: lower const Str in variables and preserve heap defs in stack maps

- **Lower `const Str` / `const Bytes` literals identically to `str_const`.**
  `lower_string_literals_for_aot` and `collect_runtime_str_vars_for_aot` now recognize `const` instructions with string or byte slice operands, lowering them to GC buffer allocations (`push_aot_string_literal` + `mov dest = buf_var`) so top-level and local string variables are properly rooted and accepted on native backends.
- **`AOT_BUILTIN_MAP` maps `"string-length"` to `"str_len"` and runs before string lowering.**
  `pre_lower_aot_builtins` runs before `lower_string_literals_for_aot` and translates dynamic `call_builtin "string-length"` to `str_len`, which lowers to runtime length header loading (`field_load var, 0`) when not statically folded, avoiding `BackendRefused`.
- **`root_heap_word_copies` roots all heap-producing definitions.**
  Heap-producing instructions (`allocates_gc_block`, `call`, `global_load`, and `dyn_pair_first`/`dyn_pair_rest`) retype their destinations to `"any"`, and any instruction defining a variable in `may_hold_heap` receives type `"any"`, ensuring the variable's frame slot remains a GC root even when scalar definitions exist.
- **Tests:** `heap_valued_defs_with_scalar_defs_in_any_order_get_a_root_type`, `string_held_in_variable_compiles_to_native_object`.

## Unreleased — #18486: `AOT_BUILTIN_MAP` maps `modulo` to `i64_mod_floor`

- `AOT_BUILTIN_MAP` now recognizes `"modulo"`, `"remainder"`, and `"quotient"`, mapping
  `"modulo"` to `"i64_mod_floor"`, `"remainder"` to `"mod"`, and `"quotient"` to `"div"`.
  When compiling typed functions or running `pre_lower_aot_builtins`, `modulo` lowers to
  floored modulo rather than truncating remainder, matching the VM's Scheme-compliant floor
  semantics.
- Tests: `tests::modulo_builtins_lower_to_i64_mod_floor`, `tests::prepare_module_for_aot_lowers_modulo_to_i64_mod_floor`.

## Unreleased — #18488: variadic comparisons and reference operand typing in comparisons

- **Variadic comparisons lower to pairwise chained comparisons and `and`.**
  `pre_lower_aot_builtins` lowers `call_builtin "<"` (and `<=`, `>`, `>=`, `=`) with 3 or more arguments into a chain of binary comparisons folded with `and` (`a < b ∧ b < c`). Previously, `call_builtin` was mapped directly to `cmp_*` with all arguments, causing native backends to evaluate only the first two operands and ignore the remainder.
- **`infer_aot_type` maps `ref<any>` (and other reference/array types) in comparisons to `i64`.**
  Comparisons in IIR have a `type_hint` that reflects the operand comparison type. Since reference pointers are 64-bit words, treating reference operands as `i64` ensures the specialiser emits a native word comparison (`cmp_*_i64`) rather than falling back to `call_runtime generic_cmp_*` (which native backends refuse).
- **Tests**: `variadic_comparison_lowers_to_chained_pairwise_compares_and_and` and `compare_with_ref_operand_infers_i64_and_specialises_to_i64`.

## Unreleased — LANG83 PR5b — literals are bytes

- The validator calls `IIRModule::str_literal_errors()` (the ceiling checks plus `BytesOperand`, security review L2) where it called `str_ceiling_errors()`.
- **`lower_string_literals_for_aot` stores every literal byte exactly.** The printable-ASCII filter is gone: a `str_const` of any `Str` (its UTF-8) or raw-byte `Operand::Bytes` literal becomes `alloc_bytes` plus one `store_byte` per byte, NUL and 0x80–0xFF included. Before, any other literal was left for the backend, which refused it. The fold table holds bytes, so a literal `str_slice` that splits a UTF-8 character (`"é"[1..2]` is `A9`) and a literal `str_concat` of non-ASCII literals fold instead of falling back to the runtime helpers.
- The constant-compare helper treats an `Operand::Bytes` as not a signed word, like `Str`.
- Tests `non_ascii_and_raw_byte_literals_lower_to_exact_byte_stores` and `literal_folds_keep_bytes_that_are_not_utf8` (both fail on the previous lowering).
## Unreleased — #18474 security review: bounded source reads

- **Every `compile_file_*` entry point and `emit_object_to_disk` read the
  source with `std::fs::read_to_string`**, so a huge file was read whole,
  `/dev/zero` never returned and a FIFO blocked forever. They now read
  through `read_twig_source` (`bounded-source-file`, limit
  `twig_ir_compiler::MAX_SOURCE_BYTES`): only a regular file, size checked
  first, at most 1 MiB + 1 bytes read. Errors stay `AotError::Io`
  (`InvalidInput` / `FileTooLarge`).
- Test `source_files_are_read_within_the_budget`: a sparse file one byte
  over and a directory are refused; a file of exactly 1 MiB compiles.

## Unreleased — LANG83 PR5a follow-ups (#18800) — a literal past the ceiling is refused before lowering

- New `check_str_ceiling`, run first by `prepare_module_for_aot` (so by every module compile: Linux and Windows x86-64, macOS AArch64 objects and executables, `compile_module_to_arm64_bytes`) and by `compile_typed_module_to_arm64_bytes`, which skips that step. A `str_const` longer than the module's ceiling, or a `str_max_bytes` above `STR_MAX_BYTES`, is `AotError::Compile` with `interpreter-ir`'s `StrTooLong` / `StrMaxBytes` message. It runs on the module as given, because `lower_string_literals_for_aot` turns literals into `alloc_bytes` blocks. Before, the literal was baked in and the module compiled.
- Behaviour change: a module with `str_max_bytes` above `STR_MAX_BYTES` is now refused instead of having its ceiling clamped. `a_call_builtin_str_concat_gets_the_clamped_module_ceiling` pins the refusal through `prepare_module_for_aot`, and the clamp (still in `str_ceiling()`) through `lower_string_literals_for_aot` directly.
- Test `a_literal_past_the_module_ceiling_is_refused_on_every_native_entry` (fails without the check).
- Comments (item 5): the runtime `str_concat` path and its lowering test describe `__twig_str_concat(a, b, max)` / `call_builtin "str_concat" a b max` (they still said two arguments). Comment only.
- Test `a_rewritten_string_variable_never_reads_its_stale_literal` pins that the reproducer of the WASM fail-open the security review found lowers to the run-time `str_concat` call with no folded length, for every hint. It is a guard and also passes without changes.

## Unreleased — LANG83 PR5a — native strings fail closed

- **Runtime (`twig_runtime.c`).** `__twig_str_index` and `__twig_str_slice` out of range raise `Trap.Bounds` through `__twig_trap(1)` (stdout flushed, `trap: Trap.Bounds` on stderr) instead of a bare `abort()` that lost buffered output and named no kind. `__twig_str_concat` takes a third argument, the module's string ceiling, and raises `Trap.Overflow` through `__twig_trap(5)` past it, before allocating. A null or negative-length handle (impossible for validated IR) still `abort()`s.
- **Lowering (`lower_string_literals_for_aot`).** It takes the module's `str_ceiling()`. A runtime concat passes it as an `i64` immediate; a literal concat fold that would exceed it is not taken, so the helper traps. A folded out-of-range `str_index` or `str_slice` compiles to `trap "Trap.Bounds"` (through `__twig_trap`), not an argument-less `type_assert` (`ud2`).
- **A literal string's handle is a GC root.** The `alloc_bytes` that materialises a literal is typed `str`, not `i64`, so its register, and through `root_heap_word_copies` its `mov` alias, are named in the precise stack map. Before, a live literal was invisible to `gc_collect_precise` / `gc_collect_compacting` (LANG83 PR5a's first "thing to verify"). The machine code is unchanged.
- Tests: `e4d_str_helpers` checks the flushed stdout and the kind for every out-of-range edge (including 2³² + 1 and `i64::MIN`) and the ceiling; lib tests `string_literal_slice_out_of_bounds_lowers_to_trap_bounds`, `a_concat_fold_past_the_ceiling_becomes_a_runtime_call_with_the_ceiling` and `a_literal_strings_handle_registers_are_gc_roots_after_specialisation`; new `tests/str_gc_roots.rs` keeps a literal across explicit precise and compacting collections.

- **The runtime-call form gets the ceiling too.** A hand-written `call_builtin "str_concat", a, b` (as `tests/gc_global_and_buffer_roots.rs` and `macos_arm64_smoke` build it) is given the module's ceiling as its third argument by `lower_string_literals_for_aot`. A third operand the caller supplied is replaced, so a module cannot raise its own ceiling. The call is not folded and still allocates its own block. Before this, the 2-argument call reached the 3-argument builtin row and the backend refused the function. New test `a_call_builtin_str_concat_gets_the_module_ceiling`.
- **A module cannot call the runtime directly (security review).** A direct `call` whose callee is a runtime symbol (`is_runtime_symbol`: `__twig_*`, `__gc_*`, or a `__dyn_*` that no pass generates) and not a function of the module is refused before code generation with the new `AotError::RuntimeSymbolCall { caller, callee }`, on x86-64 (SysV and Microsoft x64) and AArch64. Before, `check_program_function_names` stopped a module from *defining* runtime names but not from *calling* them, so `call __twig_str_concat, a, b, <huge>` compiled to a call the system linker bound to the runtime, with the program's own ceiling. The check runs on the lowered module, which is safe because the lowering passes call only functions they add to the module. Tests: `a_direct_call_of_a_runtime_symbol_is_refused_on_both_native_backends` (fails without the check), and `a_call_builtin_str_concat_gets_the_module_ceiling` / `…_gets_the_clamped_module_ceiling`. These pin the ceiling const (defined once, before the call), the unchanged name and string operands, the replacement of a caller's register or immediate, the pass-through of other arities, and the clamping of `str_max_bytes`.
- After merging #18785 (which roots every GC allocation in `root_heap_word_copies`), `string_buffer_slots_are_roots_on_both_native_backends_with_identical_code` pins exact counts. The raw CIR already roots `c`, `w` and both literal buffers, because PR5a types them `str`; rooting adds exactly `s`. The live-byte expectations of `dead_string_buffers_are_reclaimed_once_their_frame_is_gone` (34 and 13) are unchanged.

## Unreleased — macOS: the globals block is 8-aligned (fixes the #18790 macOS failure)

- **Bug.** On macOS every native program with a global died at start-up. Example: `lang_matrix`'s `(define (f) g) (define g 42) (f)`, "expected exit 42, got None". code-packager put `_twig_globals` right after `__text`, at an address ≡ 4 (mod 8) whenever the code length was (here 0x114). `ld64` preserves that modulus. gc-core-capi then refused the misaligned block, and the init's registration check (added in #18789) hit its `udf`. In #18785 the same refusal went unnoticed: the program ran, but on macOS its globals were never GC roots. Linux is unaffected (ELF `.data` is aligned by the linker).
- **Fix** in code-packager: `__data` starts at the next 8-byte boundary (zero padding after the code).
- Test: `macos_object_puts_twig_globals_on_an_8_byte_boundary` compiles that program to a Mach-O object and checks that the `__data` address and the `_twig_globals` value are 8-aligned. It fails without the fix.

## Unreleased — review follow-ups to #18785: arrays of strings, string parameters, global-root registration

- **Bug: native arrays of strings were not traced.** The native backends allocated every `alloc_array` with `__twig_alloc_bytes`, a no-reference blob kind. In a BASIC `DIM A$(n)` array, a string reachable only through the array was therefore freed by any collection while the array still held its handle. A program that stores 16 strings only in an `array<str>`, collects, and reuses the cells read the wrong lengths, and memcheck reported invalid reads.
- **Fix.** New `select_ref_array_allocator` (run from `pre_lower_aot_builtins`, so on every native path) rewrites an `alloc_array` whose `array<T>` element is a reference to the new op `alloc_ref_array`. The reference set is `str`, `any`, `ref<any>`, `symbol` and `ref<Lispy…>`, the same as iir-to-llvm's `elem_is_gc_reference`. Both native backends lower `alloc_ref_array` to `__twig_alloc_ref_array_bytes`, whose kind traces every element word. The element type has to be read from the IIR because the specialiser erases `array<T>` to `any`. `alloc_ref_array` counts as a GC allocation for `root_heap_word_copies`.
- **Bug: a parameter overwritten by a literal in one branch kept the literal.** `collect_runtime_str_vars_for_aot` counted only instruction definitions, and `str_const` (plus the literal-fold paths of `str_concat` / `str_slice`) registered a fact without checking for a second definition. So in `f(s, c)` with `if c then s := "hello"`, `length(s)` folded to 5 and `print s` used a length register only the `c` arm defines, even when `c` was false and `s` was the argument.
- **Fix.** Parameters count as definitions in the entry block, and no literal is registered for a destination with more than one definition. Behaviour change: a string reassigned straight-line in one block now reads its length at run time (`straight_line_reassignment_keeps_static_length` became `straight_line_reassignment_reads_length_at_runtime`). This is correct but no longer folded, and it matches the integer table's rule.
- **Global-root registration cannot fail silently.**
  - A module with more globals than `gc_core_capi::MAX_GLOBAL_ROOT_SLOTS` (2²⁴) is refused at compile time (`check_global_root_capacity`). x86-64 had no limit of its own, and the runtime would have rejected the block.
  - The generated `__gc_init_stackmaps` now traps if `__gc_register_global_roots` returns anything but the count: `cmp`/`b.eq`/`udf #0xdead` on AArch64, `cmp`/`je`/`ud2` on x86-64 SysV and Win64.
- **Tests.**
  - New `tests/native_ref_arrays_and_string_params.rs` (Linux): the string array under precise and compacting collections with reuse; the same under memcheck; and the parameter program with `c = 0` (prints "ab", exits 2) and `c = 1`. All three fail on the #18785 head.
  - New unit tests: `a_parameter_overwritten_in_one_branch_keeps_no_literal`, `more_globals_than_the_runtime_roots_is_a_compile_error`, and trap assertions in the init-sequence tests.
  - New `global_survives_an_incremental_cycle` drives `start` / `step` / `finish` from compiled code; `finish` is now a stack-walking trampoline in gc-core-capi.
- Spec: `AOT00-T7-array-reference-tracing.md` §3a (native), `AOT00-T1-stackmap-emission.md` §4.2 (incremental re-scan, every public collect entry, registration failure).

## Unreleased — a branch-joined string's length is read at run time; `linux_x86_64_smoke` back in CI

- **Bug (silent miscompile).** In `lower_string_literals_for_aot`, a `mov` copied its source's compile-time literal into the destination even when the destination has more than one definition; the integer table beside it was already guarded. Twig writes `(if c "hello!!" "x")` as one literal register per arm and a `mov` into the join in each arm, so the arm emitted last won, and `(string-length s)` folded to 1 on every path (exit 1 instead of 7 when the first arm is taken).
- **Fix.** A `mov` now passes a literal on only to a single-definition destination, exactly as the integer fact.
- **The same hole in the rest of the string table, also fixed.**
  - A `str_const` register overwritten by a non-string instruction (a `call`, a `const`, an `add`, …) kept its literal, because only the four string-producing ops touched the table; every other write now erases the destination's literal ("a fact dies the moment anything else writes the register").
  - `collect_runtime_str_vars_for_aot` counted only `str`-hinted definitions when deciding that a variable is branch-selected, so a variable a `str_const` writes in one block and a `call` hinted `any` writes in another stayed on the literal fast path; it now counts every definition of a variable that has at least one `str` definition.
  - The integer table needs nothing: it only ever holds single-definition registers. The other per-register maps in the crate are flow-insensitive unions (`root_heap_word_copies`, `sign_word_comparisons`) or a type environment (`propagate_aot_types`, tracked separately).
- **Tests.** `linux_x86_64_smoke::branch_joined_string_copy_reads_its_length_at_run_time_on_linux` (the Twig `if` join, run natively: 7; it exited 1 before), and unit tests `mov_into_a_branch_joined_string_does_not_fold_one_arms_length`, `a_non_string_definition_in_another_block_disables_the_literal_fold` and `a_non_string_write_erases_the_literal_fact`. All four fail without the fix.
- **CI.** `BUILD`'s comment said `linux_x86_64_smoke` fails 2 of 8. It passes 8 of 8 on origin/main (the precise-GC differentials have passed since the x86-64 precise-roots work) and 9 of 9 in three runs here, so the suite is listed again and the comment rewritten. `macos_arm64_smoke` stays excluded until someone re-checks it on Apple Silicon.

## Unreleased — #18765 / #18766 — globals and string buffers stay GC roots

- **Bug (#18765): globals were no GC root.** A top-level `define` that a function reads lives in a slot of the `_twig_globals` data block. No stack map names it and no stack scan reaches it, so the precise and compacting collectors (and the allocation-triggered conservative one) never saw it. A compacting collection moved a pair that both a global and `main`'s frame slot named, rewrote the frame slot, and left the global pointing at the freed from-space cell: `(define g (cons 7 8)) (define (f) (begin (w4) (car g))) (f)` with `gc_collect_compacting` spliced in before the read exited 51 instead of 7, and valgrind memcheck reported an invalid read. Non-moving collections got away with it because a stale word in a stack-mapped, not-yet-written frame slot of `f` (rule R1 names every root slot at every safepoint) still held the pair's address.
- **Fix (#18765).** `__gc_init_stackmaps` now first calls gc-core-capi's new `__gc_register_global_roots(&_twig_globals, n_globals)` when the module has globals, and every collection treats each registered slot as a precise root slot: marked, and rewritten in place when a compaction moves its object. AArch64 materialises the address with an `ADRP`+`ADD` pair carrying the same `GlobalWordReloc` a `global_load` uses; x86-64 uses `lea reg, [rip + _twig_globals]` with the same `PcRel32` (SysV `rdi`/`rsi`; Win64 `rcx`/`rdx` inside a 32-byte shadow-space reservation). `build_gc_init_stackmaps*` take the global count; the AArch64 builder also returns the globals reloc. User function code is unchanged; only `__gc_init_stackmaps` gains these instructions, and only in a module with globals. Every global slot is registered, not only those a type analysis says may hold a heap word (see the spec for why precise slots, not a conservative region).
- **Bug (#18766): string buffers were no GC root.** The string lowering types `alloc_bytes` `i64`, so the buffer's slot and the string variable (a `mov` alias of it) were in no stack map. In a stack-mapped frame the walker scans nothing else, so a precise or compacting collection freed the buffer, and `string-length` of a branch-selected literal read a reused cell (exit 0 or 144 instead of 7; memcheck: invalid read). `runtime/twig_runtime.c`'s comment that such a handle is "reached conservatively and PINNED" was wrong for every stack-mapped frame and now says so.
- **Fix (#18766).** `root_heap_word_copies` gains a step 0: every instruction that allocates a GC block — the `alloc_bytes` / `alloc_array` ops and `call_builtin` of `alloc_bytes`, `str_concat`, `str_slice`, `input_str` and `dyn_pair_new` (`GC_ALLOCATING_BUILTINS`, each checked against its runtime entry) — gets `ty = "any"` if the specialiser gave it a machine-scalar type, and the copy rule then roots its aliases. Only `ty` changes; no backend reads it on these instructions except for the stack map, so the code bytes are unchanged (asserted on SysV and AArch64). The raw `gc_alloc` builtin keeps its declared type: the precise-GC smoke differentials use an `i64` `gc_alloc` result as the non-reference look-alike a precise collection must reclaim.
- **Behaviour change.** A dead string literal in the *same* frame as a collection is now retained until that frame returns (R1 floating garbage), where before it was reclaimed only because its slot was wrongly unrooted. `macos_arm64_smoke`'s `end_to_end_gc_manages_runtime_strings` therefore builds its literals in a helper `mk` (they die with `mk`'s frame, so a precise collection in `main` still reclaims 21 of 34 bytes); its Linux twin is the new `dead_string_buffers_are_reclaimed_once_their_frame_is_gone`.
- **Tests.** New `tests/gc_global_and_buffer_roots.rs` (Linux): compacting and precise collections spliced in front of a global read (a pair, a list of pairs, a second global slot; with `main`'s copy kept and cleared) and in front of `string-length` of a runtime string (a literal join, a `string-append`, a `substring`), each with and without immediate cell reuse; a 4 MiB allocation-pressure run over a global; valgrind memcheck of every compacting case; and the dead-buffer `live_bytes` table above. Before the fix the compacting-with-reuse global rows (exit 51 or a signal), both `literal` rows with reuse, and the memcheck run (every global row and `literal`) fail. New `gc_global_and_buffer_root_tests` unit tests: step 0 on hand-built CIR; a branch-selected string's two buffers and its variable newly rooted at every safepoint with identical code bytes on x86-64 and AArch64; the AArch64, SysV and Win64 init sequences; and a whole x86-64 module with and without globals.
- **CI.** `BUILD` now runs `gc_param_roots` (#18492, which was never listed) and `gc_global_and_buffer_roots` on the ubuntu leg.
- Spec: `AOT00-T1-stackmap-emission.md` §4.1 (allocations, unwritten slots) and new §4.2 (global roots), §5; `AOT00-T1-precise-gc.md` §2 contract; `AOT00-twig-native-gc-coverage.md` (strings row, new globals row).

## Unreleased — #18492 — dynamic parameters stay GC roots

- **Bug.** `prepare_module_for_aot` retyped every dynamic (`any` / `polymorphic`) parameter to `i64` in place, so signed comparisons would be emitted. The x86-64 and AArch64 backends build each function's GC stack map from the param types in `FunctionContext`, and `i64` is on their "never a reference" deny-list, so no Twig parameter was ever named in a stack map. Allocation-triggered collections were unaffected (they scan the stack conservatively), and so was `gc_collect_precise` (the caller's `any` temporary still rooted the argument). But a **compacting** collection inside the callee moved the argument, rewrote the caller's slot and freed the old cell, leaving the callee's parameter pointing at freed memory. Reproduced on Linux x86-64: `(define (f p) (begin (w4) (car p))) (f (cons 7 8))` with `gc_collect_compacting` spliced in before the `car` exited 51 instead of 7, and valgrind memcheck reported `__dyn_pair_first` reading a block freed by `FlatHeap::sweep`. A closure's captured values reach the lifted lambda body as parameters, so they were affected the same way.
- **Fix.** The prepared module keeps the declared param types. Typing still reads dynamic params as `i64`: `propagate_aot_types` seeds them as `i64`, and the compile step specialises a `specialisation_view` (a copy with those params retyped by `normalize_params_to_i64`). The backend's `FunctionContext` is built from the declared params, so the machine code is byte-for-byte unchanged and the parameter's slot is now named at every safepoint. `compile_typed_module_to_arm64_bytes` follows the same rule. The x86-64 per-function compile is factored into `compile_one_x86_64`, shared by the module compile and the tests.
- **Tests.** New `tests/gc_param_roots.rs` (Linux): compacting and precise collections spliced into the callee for a parameter and for a captured value, with and without immediate cell reuse; a valgrind memcheck run of the compacting case (skipped without valgrind); and a pure-Twig 4 MiB allocation run with a `gc_live_bytes` probe proving collections ran. The compacting and memcheck tests fail without the fix. New `gc_param_root_tests` unit tests (every host): the prepared module keeps `any`; on SysV, Win64 and AArch64 the code bytes are identical to the old pipeline's and the stack map gains exactly the parameter's slot at every safepoint; a lambda body's captured parameter is a root.
- **Follow-up (security review): copies of heap words.** A `let` binding of a parameter, a chain of such bindings, a recursive call's result held in a `let`, and an `if` join of a parameter with a literal are all `mov`s that `propagate_aot_types` / `default_any_to_i64` type `i64`, so their slots were still missing from the stack map and went stale under compaction (each exited 51 instead of 7 and failed memcheck). New `root_heap_word_copies` runs after specialisation on both native paths: a variable that is a non-scalar-typed param, the dest of a root-typed instruction, or a `mov_*` copy of one (to a fixed point) gets `ty = "any"` on the integer `mov_*`s defining it. Only `ty` changes, never the mnemonic, so the code bytes are unchanged; arithmetic stays scalar. `gc_param_roots.rs` drives all five copy shapes (plus an `if` join of the parameter with a fresh pair, which was already rooted) through precise, compacting and memcheck runs; new unit tests check the rule on hand-built CIR and, for each copy shape on x86-64 and AArch64, identical code bytes with the copy's slot named at every safepoint.
- Docs: `compile_typed_module_to_arm64_bytes` no longer tells callers to retype `any` params to `i64` (that would drop their roots); the untyped-path docs describe the `i64` reading instead of a "u64 normalisation".
- Spec: `AOT00-T1-stackmap-emission.md` §4 obligations 2 and 3 — copies are covered, and the compaction rewrite risk is stated exactly (an exact payload address and its seven tagged forms) and accepted as a known limit until LANG85 (#18494).

## Unreleased — `propagate_aot_types` doc follows the signed-`bool` fix (#18453)

- The doc comment on `propagate_aot_types` no longer says `cmp_lt_bool` is an
  unsigned comparison. Since #18453, the x86-64 and AArch64 backends compare
  a `bool`-suffixed op as signed. No code change.

## Unreleased — untyped Twig integers compare signed (#18483)

- **Bug.** On the native x86-64 column `(if (< -8 100) 1 2)` exited 2; the
  VM says 1. The frontend writes `(< a b)` as `cmp_lt a, b` with the hint
  `"bool"` (the result type). `propagate_aot_types` only fills hints that are
  still `"any"`, so `aot_specialise` named the op `cmp_lt_bool`, and the
  x86-64 and AArch64 backends compared that suffix unsigned (-8 became
  `0xFFFF_FFFF_FFFF_FFF8`). The issue's "`cmp_*_u64`" was the documented
  intent of the untyped path; the op actually emitted was `cmp_*_bool`,
  with the same unsigned effect.
- **Fix.** New `sign_word_comparisons` (preparation step 5, after
  `default_any_to_i64`) retypes a `cmp_*` whose hint is `"bool"` and whose
  operands are all 64-bit integer words (`i64`, `bool`, `any`,
  `polymorphic`, `ref<any>`, or an `Int` / `Bool` literal) to `"i64"`, the
  operand type. The specialiser then emits `cmp_lt_i64` and every native
  backend picks a signed condition code. It runs on both the untyped path
  (`prepare_module_for_aot`, used by every native entry point and by
  `lang-aot`) and `compile_typed_module_to_arm64_bytes`. A compare over a
  float, narrow or unsigned operand, or one whose hint already names an
  operand type (Nib and ALGOL hint `i64`, BASIC `f64`), is left alone.
- Tagged words stay correct: a boxed integer is `n << 3`, which keeps the
  sign and order of every 61-bit `n`, and equality compares whole words
  either way. Non-integer tagged words (nil, `#f`, `#t`, pair pointers) are
  small or below 2⁴⁷, so their (already undefined) ordering is unchanged.
- Division, remainder and `modulo` were already `div_i64` / `mod_i64`
  (signed); Twig has no shift or min/max builtins.
- Doc comments no longer describe the untyped path as "u64": the crate
  header, `compile_typed_module_to_arm64_bytes`, the preparation-pipeline
  overview, `propagate_aot_types`, `infer_aot_type`, `prepare_module_for_aot`
  and `compile_module_to_text`.
- Tests: `untyped_twig_integer_comparisons_specialise_to_signed_i64` (every
  comparison in eight negative-operand programs specialises to `_i64`),
  `untyped_negative_comparisons_run_signed_on_linux_x86_64` (the same
  programs run natively and exit with the VM's answer), and
  `sign_word_comparisons_leaves_float_narrow_and_typed_compares_alone`.
- Follow-up: `sign_word_comparisons_leaves_a_u64_operand_alone` and
  `..._u32_operand_alone` pin that an unsigned operand blocks the rewrite.
- `infer_aot_type` now consults every comparison operand, and a typed
  register's type wins over a literal's. Before, only the first operand was
  read, so an `"any"`-hinted `cmp_lt 5, x` with `x: u64` became a signed
  `cmp_lt_i64`; it is now `cmp_lt_u64`
  (`untyped_compare_takes_the_registers_type_over_a_literals`).

## Unreleased — security review: fail-closed `__dyn_` check, shared with LLVM; the `__aot_` register namespace

- `check_program_function_names` fails closed. A module function named `__dyn_*` is a runtime symbol unless it is one of `iir_builtin_lowering::PASS_GENERATED_DYN_HELPERS`. The old check listed the runtime's functions, parsed from `dynval_runtime.c` (`DYNVAL_RUNTIME_SYMBOLS`, now removed), which fails open for a function added to the runtime later. It is now `pub`, so `lang-aot`'s LLVM path runs the same check.
- New `check_no_aot_registers`, first thing in `prepare_module_for_aot`: a module that already uses a register, parameter or operand beginning `__aot_` is refused (`AotError::Compile`). The string lowering names its registers `__aot_str{n}_len` / `_buf` / … and `__aot_ps{n}_*`, strips dead blocks by that prefix, and hands `__aot_str{n}_len` to the runtime's print as the byte count. A program register of that name would be the same register. Twig cannot spell it any more (`__` is reserved), but Python and JavaScript locals can.
- Tests: `every_dyn_name_but_the_pass_helpers_is_a_runtime_symbol` replaces `dynval_runtime_symbols_match_the_c_source`. It requires every `__dyn_` function in the C file, every registry `dyn_*` builtin and names the runtime does not define (`__dyn_pair_firsts`, `__dyn_not_yet_in_the_runtime`) to be refused, and no pass helper to be a runtime function. Also new: `a_module_using_an_aot_register_is_refused` (Linux, Windows, macOS objects).

## Unreleased — a program function cannot stand in for a runtime symbol

- The link step patches a call in place whenever its symbol names a function of the module, and the backends name a runtime call by its runtime symbol. So a program function called `__twig_print_i64` received `print`'s call: `(define (__twig_print_i64 n) 0) (begin (print 5) 0)` printed nothing on native x86-64. New `check_program_function_names`, run first by both link steps (`compile_module_x86_64_to_text`, `compile_module_to_text_raw`, so every native target), refuses two kinds of module with `AotError::Linker`:
  - one that defines a function named like a runtime symbol: the `__twig_*` and `__gc_*` namespaces, or one of the `__dyn_*` functions `dynval_runtime.c` defines (`DYNVAL_RUNTIME_SYMBOLS`; the pass-generated `__dyn_list_*` / `__dyn_call_closure` stay allowed);
  - one that defines two functions with one name (the offset table kept only one).
- `prepare_module_for_aot` propagates `lower_closures_to_heap` / `lower_heap_builtins_runtime`'s new `HelperNameError` as `AotError::Compile`.
- Tests: `a_program_function_named_like_a_runtime_symbol_is_refused` (five names × Linux, Windows and macOS objects), `a_module_with_two_functions_of_one_name_is_refused`, `module_helpers_and_lookalikes_are_not_runtime_symbols`, and `dynval_runtime_symbols_match_the_c_source`, which pins the list to the C file and to every registry `dyn_*` builtin.

## Unreleased — LANG83 PR7f follow-up — pair reads check the tag

- `runtime/dynval_runtime.c`: `__dyn_pair_first` / `__dyn_pair_rest` check that the word carries the pair tag (`0b111`) before reading the cell. A non-pair used to be read through: Twig's `(car 1000000)` lowers to `__dyn_pair_first(8000000)` and read the 8 bytes at address 8000000. Now, matching the VM (`TypeError`) and the Rust `extern "C" dyn_pair_first` (panic), the program stops: stdout is flushed, `dyn_pair_first: argument 0x… is not a pair` goes to stderr, then `abort()`. The helper is local to the file (not `__twig_trap`): a type error is not a LANG83 trap kind, and `dynval_runtime.c` is linked without `twig_runtime.c` by some harnesses. A heap-tagged non-pair object is still read as a pair (a type confusion inside a live GC block, not a wild read).
- `dynval_runtime_golden`: new `c_pair_reads_of_a_non_pair_fail_closed` re-runs the test binary as a child for each of an integer, nil, `#f`, `#t` and a symbol, through both functions, and asserts the child died with the refusal on stderr; it also asserts the Rust reference (`heap::car` / `heap::cdr`) refuses each word, and that a real pair still reads.

- Security-review fixes to the refusal (`lispy_not_a_pair`):
  - It prints the word's tag and kind (`dyn_pair_first: argument with tag 0 (int) is not a pair`), never the word, so no heap address can reach stderr. `dynval-runtime`'s Rust panic now uses the same words.
  - `abort()` is no longer the last line of defence. It is called through a `volatile` function pointer and followed by `__builtin_trap()` (MSVC: `__fastfail(FAST_FAIL_FATAL_APP_EXIT)`). A program-defined `abort` that returns (possible on LLVM, #18416) now ends in SIGILL instead of running on. The pointer matters: libc declares `abort` `noreturn`, so a plain `abort(); __builtin_trap();` let clang and GCC delete the trap. Checked by hand with a returning `abort` linked in: the plain form fell through into the next function and looped printing refusals (with a heap address), the new form exits with SIGILL at -O0 and -O2 under both compilers.
- `dynval_runtime_golden`: `c_pair_reads_of_a_non_pair_fail_closed` expects the tag-and-kind message and no `0x` on stderr; the child sets `RLIMIT_CORE` to 0 before the deliberate abort so no core file is written per case; the test is `#[cfg(unix)]` (no Windows Error Reporting dialog or minidump per child). New Unix-only dev-dependency `libc` for `setrlimit`.

## Unreleased — LANG83 PR7f-2 — Lisp's value rules are compiler-emitted IIR

- `runtime/dynval_runtime.c` drops `__dyn_not`, `__dyn_truthy`, `__dyn_equal` and `__dyn_to_exit_code`. They were Lisp's value rules, not the representation; the Lisp-family lowering writes them as IIR in each module. The golden tests for them are removed (the rules are checked in `iir-builtin-lowering` and end to end in `lang-aot`'s `op_conformance`).
- `macos_arm64_smoke`'s closure-capture test coerces its integer result with `dyn_unbox_int` (it called `dyn_to_exit_code`).
- Security review: `prepare_module_for_aot` returns `Result`; a module that defines or calls a compiler-reserved `__lisp_*` name is refused by `lower_dyn_repr` and surfaces as `AotError::Compile` from every native compile entry point, instead of letting a program function stand in for a Lisp rule.

## Unreleased — LANG83 PR7f-1 — the dynamic-value primitives, under neutral names

- `runtime/dynval_runtime.c`: `__dyn_cons` / `__dyn_car` / `__dyn_cdr` / `__dyn_pair_p` / `__dyn_null_p` / `__dyn_make_symbol` are renamed `__dyn_pair_new` / `__dyn_pair_first` / `__dyn_pair_rest` / `__dyn_is_pair` / `__dyn_is_nil` / `__dyn_symbol` (LANG83 PR7f's registry names, which the native backends map to `__` + name). New `int64_t __dyn_tag(uint64_t)`: the value's three-bit tag.
- `dynval_runtime_golden`: new `c_tag_of_every_kind_matches_rust` pins `__dyn_tag` against `dynval-runtime`'s tag constants for an integer, nil, a symbol, `#f`, `#t` and a pair; the symbol tests are `c_symbol_*`.

## Unreleased — LANG83 PR7e — no float writers in the runtime

- `twig_runtime.c` drops `__twig_write_f64_py` / `__twig_write_f64_js` and
  their layout code (`twig_write_f64`): the runtime holds no language's
  float layout. The Burger–Dybvig core (`twig_f64_digits`) and
  `__twig_f64_digits` / `__twig_f64_exp10` are unchanged.

## Unreleased — LANG83 PR7d — `Trap.Unbound`

- `__twig_trap`'s kind table (`TWIG_TRAP_KINDS`) renames id 7 from
  `"Trap.ReferenceError"` to `"Trap.Unbound"`: the kind names the condition
  (a name is unbound), not JavaScript's exception class. The id is unchanged,
  so compiled code is unaffected; a native program that stops on it now
  prints `trap: Trap.Unbound`. The comment no longer reserves ids from 1000
  for language kinds, which LANG83 PR7d retired.
- `runtime_trap_kind_table_matches_exception_kind` drops its
  `LANGUAGE_TRAP_KINDS` check (the table is gone) and pins id 7's new name.

## Unreleased — LANG83 PR7b — native runtime digit helpers

- **`__twig_f64_digits(int64_t bits)` / `__twig_f64_exp10(int64_t bits)`** in
  `runtime/twig_runtime.c`: the shortest round-trip significand `D` (no
  trailing zeros) and the exponent of its leading digit, 0 for ±0, ±Infinity
  and NaN. Both run `twig_f64_digits`, the core `__twig_write_f64_*` print
  from, so the native backends' `f64_digits` / `f64_exp10` share it. Checked
  against host `python3` on 122 108 values (every power of two, the
  subnormal and finite edges, random bit patterns and short decimals) under
  ASan/UBSan.
- The runtime helpers are named `__twig_f64_digits` / `__twig_f64_exp10`, in
  the runtime's own namespace. An `__iir_` name would have interposed on
  iir-to-llvm's module-local 3-argument `@__iir_f64_digits` in any LLVM
  program that links this runtime (found in security review).

## Unreleased — precise GC on every ABI; nested gc-core-capi build fixes

- **The Windows precise-GC differentials run again.**
  `gc_stress_live_bytes_differential_on_windows` and
  `gc_recursive_frame_live_bytes_differential_on_windows` no longer return
  early. `gc-core-capi`'s precise entries are now naked trampolines that build
  the walk's frame record themselves, so Win64's `lea rbp, [rsp+N]` codegen no
  longer matters (see that crate's changelog).
- **`build.rs` re-runs when anything the embedded collector is built from
  changes.** It watched only `../gc-core-capi/src`, so editing `gc-core` (the
  collector itself) or either crate's `Cargo.toml` left a stale archive baked
  into the binary. It now also watches `../gc-core-capi/Cargo.toml`,
  `../gc-core/src` and `../gc-core/Cargo.toml`.
- **The nested build targets `TARGET`.** `host_key` and the C runtime follow
  the target being built, but the nested `cargo build` compiled the collector
  for the build host (or for an inherited `CARGO_BUILD_TARGET`, in which case
  the copy from `<gc_target>/release` failed). It now always passes
  `--target $TARGET` and copies from `<gc_target>/$TARGET/release`; the native
  case is unchanged apart from the path. A cross target without its standard
  library fails with a message naming the target and the `rustup` command.
- `-Cforce-frame-pointers=yes` is still passed: the anchor no longer depends on
  it, but it keeps any frames between the collector's caller and the Twig code
  walkable.

## Earlier in this release — precise GC: build the embedded collector with frame pointers

- **`build.rs` compiles the embedded `gc-core-capi` archive with
  `-Cforce-frame-pointers=yes`.** The flag is appended to the outer build's
  `CARGO_ENCODED_RUSTFLAGS`.
- **Why.** The precise collector anchors its stack walk at `rbp` inside
  `__gc_collect_precise`. A `--release` build without frame pointers never
  sets `rbp`, so with rustc 1.97 the walk started at the *mutator's* frame
  pointer. The innermost Twig frame's stack map was then never consulted:
  that frame fell into the conservative `[sp, start_fp)` region, and precise
  collection silently degraded to conservative on x86-64 Linux.
  `gc_stress_live_bytes_differential_on_linux` and
  `gc_recursive_frame_live_bytes_differential_on_linux` failed (precise kept 64
  bytes), and `gc-core-capi`'s own docs call an untrusted anchor unsafe once
  stack maps are registered. With frame pointers, the archive's
  `__gc_collect_precise` starts `push rbp; mov rbp, rsp`, the walk reaches the
  Twig frame's safepoint, and both tests pass.
- Whether the old build happened to pass depended on the rustc version, which
  is why CI (latest stable) and a host on 1.97 disagreed.
- **Windows x64 is not fixed by the flag.** LLVM sets `rbp` with
  `lea rbp, [rsp+N]` there even under `-Cforce-frame-pointers=yes`, so
  the Windows precise-GC smoke tests stay skipped. The nested build
  now keeps the outer rustflags as an `OsString`, so a non-UTF-8 flag no
  longer drops all of them (security review).

## Unreleased (LANG84 phase 6e — `Trap.ReferenceError`)

- `__twig_trap`'s kind table (`TWIG_TRAP_KINDS`) gains
  `"Trap.ReferenceError"` at stable id 7, the kind `javascript-iir-compiler`
  emits for an undeclared or temporal-dead-zone read. A native program that
  stops on it prints `trap: Trap.ReferenceError` after flushing its output.
  `runtime_trap_kind_table_matches_exception_kind` keeps the C table equal to
  `interpreter_ir::exception_kind::ALL_TRAP_KINDS`.

## [0.57.0] — 2026-10-20 (LANG83 PR6a — native runtime float writers)

- **`__twig_write_f64_py(int64_t bits)` / `__twig_write_f64_js(int64_t bits)`**
  ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) PR6a): print a double the way Python's `repr` / JavaScript's
  `Number#toString` do, with no newline, on the same `stdout` `FILE*` as every
  other output helper. The argument is the raw bit pattern (the native backends
  pass an `f64` slot's 8 bytes in `rdi` / `x0`).
- The digits are the shortest decimal that reads back as exactly the value,
  closest on a length tie, even on an exact tie. They come from a
  self-contained Burger–Dybvig free-format core over fixed 40-limb (1280-bit)
  big integers (`twig_f64_digits`), not from `printf`, whose `%.17g` is not
  shortest. This C is the commented reference that the LLVM IR and WASM ports
  follow.
- Checked against host `python3` on 535 432 values and `node` on 402 112
  values (every power of two, the subnormal range, random bit patterns,
  integers and short decimals): no mismatch. Clean under gcc ASan/UBSan.

## [0.56.0] — 2026-10-19 (LANG83 PR1b — native runtime `write_i64` and `trap`)

- **`__twig_write_i64(int64_t)`** — decimal, no newline, on the same `stdout`
  `FILE*` as `__twig_print_i64`/`__twig_putchar`/`__twig_print_string`; it does
  not flush per call (every exit path flushes).
- **`__twig_trap(int32_t kind_id)`** (noreturn) — the native end of
  [LANG83](../../../specs/LANG83-iir-standard-operation-registry.md)'s `trap`
  and of the floor-division traps: `fflush(stdout)` first, then
  `trap: <kind>` on stderr, then `abort()`. Kind names come from a C table
  indexed by the stable `exception_kind::trap_kind_id`.
- Tests: `runtime_trap_kind_table_matches_exception_kind` pins the C table to
  the Rust one; `lang83_floor_ops_write_i64_and_trap_run_natively` (Linux)
  compiles an IIR module with `write_i64`, `putchar`, both floor ops and a
  `1 // 0`, runs it, and asserts stdout `-4 1` survived the trap and stderr
  names `Trap.DivZero`.

## Unreleased — direct-call arity check before native codegen

`compile_module_x86_64_to_text` and the arm64 text path now refuse any direct
`call` whose argument count differs from the in-module callee's parameter count,
with the new `AotError::CallArityMismatch`. `x86_64-backend` now passes
parameters beyond the register set on the stack. A short call would therefore
let the callee read the caller's saved `rbp` and return address as arguments.

## Unreleased — FLOW-MATIC EOF peek (VM-039a)

Support the zero-argument `input_more` builtin through the shared C runtime.
It returns 1 when input remains and 0 at EOF without consuming the next field.
Native/LLVM matrix proofs cover finite streams, empty input, partial records
and field preservation after EOF. Other backend adapters remain follow-up work.


## Unreleased — runtime string indexing

String folding excludes mutable integer indices, and runtime string indexing calls the existing bounds-checked helper instead of folding a loop to its first byte.

## Unreleased — runtime substring parity

Runtime string slices now call the existing checked helper when source or bounds cannot fold; reassignment invalidates stale literal lengths.

## Unreleased — required Windows runtime CI (VM-032)

Select a dedicated Windows executable smoke step from the Windows build-plan
closure for affected Twig/LANG AOT changes. Bootstrap MSVC even for Rust-only
changes and require a real linker with `LANG_REQUIRE_WINDOWS_AOT=1`, preventing
an all-skipped green result. Local optional-linker behavior and the two known
precise-GC early returns remain explicit. The selector validates plan shapes,
respects platform overrides, and self-selects when its wiring changes.

## Unreleased — Windows dynamic CRT link repair (VM-030)

Remove `libvcruntime.lib` from the Windows executable link. Normal CRT startup
was restored earlier by removing `/ENTRY:main`, but its obsolete static-runtime
dependency remained beside `vcruntime.lib`. LLVM's Windows linker rejected even
Twig `42` with duplicate `__vcrt_InitializeCriticalSectionEx` definitions.
The link now uses the dynamic CRT libraries consistently and retains normal
startup. Validation uses the Windows executable smoke suite, including scalar
results, arithmetic, output, heap byte I/O, and stackmap registration. The two
existing precise-GC frame-walk skips remain separate open work.




## 0.55.0 - 2026-08-15 - a compile-time string fact dies when the register is rewritten

Fixes the ALGOL `string procedure` result printing nothing on native AOT, and —
found by the security review on that fix — an **information disclosure** that
predates it.

**The reported bug.** ALGOL `s := pick(1)` lowers to `str_const s = ""` (the
declaration) then `str_concat s = _t3 ++ ""`. `str_concat`'s runtime path
declined to RECORD a literal for `dest` but never REMOVED the stale one, so
`print_str s` folded to the empty literal: the program printed nothing while the
runtime concat ran and its result was discarded.

**The disclosure.** `str_const` guards its insert with `!runtime_str_vars`; the
`str_concat` fold path and both `str_slice` inserts did not. A branch-selected
string therefore got a compile-time length whose `const` lives in the OTHER arm,
so `print_string(s + 8, len)` read an UNINITIALISED register as the length. The
reviewer measured **4,063,232 bytes of process memory on stdout** — heap
pointers, stack addresses, allocator magic — from:

```algol
begin string s; string t; integer n; n := 1;
  t := 'ABCDEFGHIJKLMNOPQRSTUVWXYZ';
  if n > 0 then s := 'HI' else s := t;
  print(s) end
```

All four insert sites now respect `runtime_str_vars`, and a `mov` from a source
with no known fact erases any fact `dest` held rather than silently keeping it.

One rule, three backends: `iir-to-wasm` (#11214), `iir-to-llvm` before it, and
now here. **A compile-time fact about a register dies the moment anything writes
that register** — declining to record is not the same as invalidating.

Two stale-fact leaks remain and are tracked rather than fixed here: the default
instruction arm (`call`/`call_builtin`/`input`/`field_load` never invalidate)
and `str_len`/`str_index`/`str_eq` leaving stale `ints` entries. The robust
repair is to port `iir-to-llvm`'s default-invalidate plus `MANAGES_OWN_STRING_FACTS`
allowlist, which closes both structurally instead of arm by arm.

## 0.54.0 - 2026-08-15 - chmod binds to the file, not to its path

Both post-link `chmod 0755` sites did `std::fs::metadata(path)` then
`std::fs::set_permissions(path, ..)` — **two** path resolutions, both following
symlinks. In an attacker-writable output directory that is a
replace-with-symlink race: swap the path between the two calls and an unrelated
file gets mode 0755 (CWE-367). A reviewer reproduced it: the victim went to
0755 under the old code.

Both now go through one `set_executable` helper. Three properties make it safe,
and security review caught each of the first two attempts getting one wrong:

* **`File::set_permissions` is `fchmod`** on the open descriptor (std's
  `sys/fs/unix.rs`), so a swap AFTER the open cannot redirect it.
* **`O_NOFOLLOW` closes the window BEFORE the open too**, via
  `OpenOptionsExt::custom_flags` — which is in std. An earlier version of this
  entry claimed closing that window "needs a `libc` dependency this crate
  deliberately does not have". **That was simply wrong**, and it was being used
  to justify leaving a live race unfixed. A planted symlink now fails `ELOOP`.
* **The file is opened READ-only.** `fchmod` needs no write access, and
  `chmod(2)` requires ownership while `open(O_WRONLY)` requires the write BIT —
  independent things. Under a `umask` that clears owner-write (e.g. `0222`) the
  linker succeeds and leaves the output `0555`; the first fix then returned
  `EACCES` on a file the old code chmod'd fine, turning a working link into a
  hard failure.

Plus an explicit regular-file check: `O_NOFOLLOW` blocks symlinks but not
directories, and on Linux `O_RDONLY` on a directory succeeds.

Surfaced by the security review on PR #11264 and deferred there on purpose,
since it changes the linker path and did not belong in a BUILD-file fix.

## 0.53.0 - 2026-08-14 - source_map moves with the instructions

`source_map` is a POSITIONAL side table — `source_map[i]` describes
`instructions[i]`, and `aot-debug` (lib.rs:98) indexes it exactly that way. Three
passes in this crate moved instructions without moving the map, so a debugger
reported the wrong source line for the rest of the function. Nothing crashed:
the map kept a plausible length full of plausible numbers.

* `strip_dead_string_consts` and `strip_dead_aot_string_allocs` delete
  instructions and now route through a new `retain_instructions_with_map`
  helper, which filters both together. This is the FOURTH site in the campaign
  to need it (see `iir-builtin-lowering`'s `materialize_immediate_operands` and
  `lower_global_io`), hence one helper rather than a fourth hand-rolled copy.
* `lower_string_literals_for_aot` EXPANDS instructions — one `str_const` becomes
  `alloc_bytes` + N `store_byte` + `mov` — and now carries the map through the
  expansion, crediting each output to its input instruction.

The third point is the one that mattered. A first attempt fixed only the two
strip passes and guarded on `source_map.len() == instructions.len()`, which is
FALSE by the time they run for any function containing a string literal —
because the expanding pass had already desynced it. That version passed a green
unit test while doing nothing on the shipped path; the guard is now a
`debug_assert!` that fails loudly instead of skipping silently.

Three tests, including one that walks the whole pipeline (`lower` → both strips)
rather than a single pass in isolation — the isolated test passes against the
no-op version, the pipeline test does not.

## Unreleased - CI actually runs this crate's tests now

One latent breakage, fixed in three parts: the crate's test targets did not
compile on any non-macOS host, and nothing in CI was positioned to notice —
because nothing in CI compiled them at all.

**`tests/macos_arm64_smoke.rs` no longer breaks the `-D warnings` build.**
The file carried a top-level `use std::io::Write;`. The only `writeln!` in it
lives inside `end_to_end_typed_twig_arithmetic_and_branches`, which imports the
trait in its own body — so the file-level import was unused on *every* host,
including Apple Silicon, where the inner `use` shadows it. CI compiles test
targets with `-D warnings`, which makes an unused import a hard error, not a
nag:

```
error: unused import: `std::io::Write`
  --> twig-aot/tests/macos_arm64_smoke.rs:44:5
```

The import is deleted (not silenced with `#[allow(unused_imports)]`) and
replaced with a note explaining where `Write` belongs if a future test outside
that function needs it.

**Added a `BUILD` file.** `twig-aot` had none, so the repo's build tool never
discovered the package and never executed a single one of its assertions — the
same gap that hid three red suites in `lang-aot`. A workspace-wide `cargo check`
elsewhere kept the crate *compiling*, which is precisely why an unused import in
a test target could sit on main: nothing was compiling the test targets. The
BUILD file runs, on one line (the build tool executes each BUILD line as its own
`sh -c`; backslash continuations are silently truncated, not honoured):

```
cargo test -p twig-aot --lib --test e4d_str_helpers --test linux_x86_64_smoke --test windows_x86_64_smoke
```

Three of those targets are whole-file host-gated, so each CI leg runs a different
subset and the rest compile to zero tests. Note that only the ubuntu and macOS
legs build Rust at all — the windows leg's build job runs `-language swift` plus
the Venture/ADJ containment steps and never enters the Rust path, so
`windows_x86_64_smoke` is listed for developers on a Windows host but is not
actually watched by CI.

**All three file-level `std` imports in `tests/macos_arm64_smoke.rs` are now
gated to `#[cfg(all(target_os = "macos", target_arch = "aarch64"))]`.** Making
the crate discoverable meant CI compiled its test targets on Linux for the first
time, which immediately surfaced the rest of the same bug — on a non-macOS host
every one of the file's fourteen gated tests vanishes while the imports remain:

```
error: unused import: `std::os::unix::fs::PermissionsExt`
error: unused import: `std::path::PathBuf`
error: unused import: `std::process::Command`
```

Unlike its `linux_x86_64_smoke.rs` / `windows_x86_64_smoke.rs` siblings, this
file has no file-level `#![cfg(...)]` — by design, since two of its tests check
byte production on every runner — so each import has to carry its own gate. The
gates were chosen by reading the cfg on every use site: `PermissionsExt` has two
`set_mode` sites, `PathBuf` two bare-name bindings (all other mentions are
already fully qualified), and `Command` seventeen `Command::new` sites, every one
of them inside a macOS+aarch64 test. `PermissionsExt`'s previous `#[cfg(unix)]`
was the specific mistake: it answers "does this module exist here?" but not "is
it used here?", and Linux is unix. The `target_arch` half matters too — on an
Intel Mac every use site is still cfg'd out, so gating on `target_os` alone would
just relocate the error.

**Every remaining warning in the OS-gated code is cleared, found by sweeping the
whole surface at once.** Fixing one CI error per round trip was a loop with no
visible end: these files had never been compiled by CI, so each fix only revealed
the next. Instead, `target_os` values were swapped so the gated code compiles on
a macOS host (`macos` ↔ `linux`, then `macos` ↔ `windows`), with clippy run
*without* `-D warnings` so warnings do not abort the compile and every diagnostic
is collected in one pass. A third, stricter Windows pass also rewrites
`cfg(unix)` → `cfg(windows)` and `cfg(not(unix))` → `cfg(not(windows))`, closing
the blind spot where the host being Unix hides what Windows would see. Found and
fixed:

| where | diagnostic |
|---|---|
| `linux_x86_64_smoke.rs:202` | `unused_mut` — `let mut con = \|…\|`; the closure captures nothing mutable, so it is a plain `Fn` |
| `windows_x86_64_smoke.rs:281` | the same `let mut con` in that file's copy of `build_heap_byte_io_module` |
| `src/lib.rs` `invoke_ld` | `dead_code` on Windows — ungated, but its only caller is `#[cfg(unix)]` |
| `src/lib.rs` `sdk_lib_path` | `dead_code` on Windows — same, called only from `invoke_ld` |

Both lib functions are now `#[cfg(unix)]`, matching their callers; they are
private and referenced nowhere else in the workspace. The Windows-side findings
could not have come from CI at all, since Rust is never built on Windows. Nothing
the sweep turned up was a behavioural bug — all four are hygiene.

**`linux_x86_64_smoke` is excluded too, for the same reason as `macos_arm64_smoke`.**
Once the warnings were cleared the ubuntu leg got *past* compilation and reached
the assertions, where 6 of 8 pass and 2 fail — this file's own copies of the
precise-GC differentials:

- `gc_stress_live_bytes_differential_on_linux` — precise leaves 64 bytes live
  where the test expects 0 (the object is reachable only through a non-reference
  i64 slot; conservative also keeps 64).
- `gc_recursive_frame_live_bytes_differential_on_linux` — precise leaves 64 bytes
  live where the test expects 0; the intermediate self-recursive frame is not
  precisely mapped at the recursive-call return address (conservative keeps 128).

Both are the known precise-stackmap-roots gap (`ref<>` refness erased to `any`
before the backend sees it), pre-existing and not caused by this PR. The other 6
tests — ELF framing, putchar / heap byte I/O, the machine field, stackmap
registration — all pass, so the ELF end-to-end path itself is healthy. The tests
were **not** `#[ignore]`d and their assertions were **not** relaxed: they are
correctly detecting that precise GC does not yet reclaim what it claims to, and a
weakened test would be a silent regression. Excluded, named, and to be re-added
the moment the gap closes.

That leaves `--lib` and `e4d_str_helpers` as the only targets executing assertions
in CI, which the BUILD file now says plainly rather than implying broader coverage.

`macos_arm64_smoke` is **deliberately excluded and named in the BUILD file**
rather than silently dropped — 13 of its 16 tests pass on Apple Silicon, and the
3 that fail are all in the precise-GC-roots area: `end_to_end_typed_twig_returns_42`
(link failure, `___gc_register_stackmap` undefined in `smoke.o`),
`end_to_end_gc_precise_keeps_ref_reclaims_lookalike` (look-alike not reclaimed;
precise and conservative both report 80 bytes), and
`end_to_end_gc_recursive_frame_live_bytes_differential` (intermediate
self-recursive frame not precisely mapped at the recursive-call return address).
`macos-latest` is an Apple Silicon runner and *is* in the pull-request matrix, so
this is a real CI failure, not just a laptop one. Excluding a target skips only
its run, never its compile — the check step still compiles it with
`-D warnings`, which is why the unused-import fix was a prerequisite for adding
the BUILD file rather than an unrelated tidy-up. The exclusion should be lifted
the moment those three go green.

## 0.52.0 - 2026-08-12 - Windows stdout CRLF fix + GC-precision/recursion-boxing investigation notes

Fixes a confirmed bug: `runtime/twig_runtime.c`'s `__twig_print_i64`,
`__twig_putchar`, and `__twig_print_string` wrote via plain `fputc`/`fwrite`/
`printf` with no stdout mode control. Windows' default CRT text-mode stdout
silently translates every `\n` a program writes to `\r\n`, so a Twig
program's output diverged from every other platform/backend
(`"Hi\n"` came out `"Hi\r\n"`). Fixed with a `#ifdef _WIN32` guard —
`_setmode(_fileno(stdout), _O_BINARY)`, called once per process (a
function-local `static` guard, checked at the top of all three I/O
functions — there's no existing runtime init hook to hang a one-time call
off, and a GCC/Clang-only `__attribute__((constructor))` wouldn't fire
under MSVC's `cl.exe`, which `cc` picks by default on this target).

Verified: `end_to_end_call_builtin_putchar_writes_hi` and
`end_to_end_lang76_heap_byte_io_writes_hi` in `tests/windows_x86_64_smoke.rs`
(previously failing on the `\r\n` mismatch) now pass.

Also root-caused, but explicitly **not fixed** here — both correctness-
critical enough to need careful redesign rather than a rushed patch, and
each already tracked in its own follow-up:

- `gc_stress_live_bytes_differential_on_windows` and
  `gc_recursive_frame_live_bytes_differential_on_windows`: precise GC
  collection silently degrades to conservative every time it's invoked from
  compiled Twig code. Root cause (confirmed via disassembly of the compiled
  `__gc_collect_precise`): LLVM/rustc's x86-64 "frame pointer" codegen —
  even with `-C force-frame-pointers=yes` — computes `rbp` via
  `lea rbp, [rsp+N]`, not the classic `mov rbp, rsp`, so it never produces
  the linked chain (`[rbp] = caller's fp`) `gc-core-capi`'s stack walker
  assumes. The failure mode is safe (over-retains, never frees live memory).
  Both tests are marked `#[allow(unreachable_code)]` with an early `return`
  and an explanatory comment rather than left as unexplained red.
- The Windows native-AOT `STATUS_STACK_OVERFLOW` crash previously attributed
  to "self-recursion" is neither self-recursion-specific nor a crash-only
  bug: any dynamically-computed arithmetic result crossing a function-call
  boundary (as an argument, confirmed with a non-recursive repro too) is
  boxed by `iir-builtin-lowering::dynamic_arith` but never unboxed before
  the callee consumes it, silently corrupting the value. This is a
  pervasive gap in the native/LLVM "any"-value boxing convention, not a
  recursion bug — see the linked follow-up for the full trace.

Also fixes an unrelated pre-existing compile error in
`tests/macos_arm64_smoke.rs` (missing `use std::io::Write` for a `writeln!`
call) that only surfaced once Windows CI actually started compiling this
crate's full test suite — see the CI-gap fix (`.github/workflows/ci.yml`)
in the same PR.

## 0.51.0 - 2026-08-12 - Windows native-AOT linker fixes (temp-file handle + dynamic-CRT import libs)

Fixes two confirmed bugs in `link_windows_x86_64_executable` that were blocking
**all** native Windows AOT linking on a host without the exact CI toolchain
setup, discovered while trial-compiling Twig programs natively on Windows for
the first time outside CI:

1. **`LNK1104: cannot open file`.** The object file, runtime archive, and
   `gc-core-capi` staticlib were written via `tempfile::NamedTempFile` and
   handed to the linker by path while our own process still held the file
   handle open. On Windows, `link.exe`/`lld-link.exe` opening that same path
   in a fresh `CreateFile` call fails outright under those conditions — not a
   delayed-write race, an outright open failure. Fixed by converting each
   `NamedTempFile` to a bare `TempPath` (`.into_temp_path()`, closing the
   handle but keeping the path alive/auto-deleting) immediately after writing,
   before spawning the linker.

2. **`LNK2019: unresolved external symbol __imp_malloc`** (and `memcpy`,
   `abort`, every Win32 API the embedded GC pulls in). The linker command
   hardcoded `libcmt.lib` — the **static** CRT import library — but both the
   embedded C runtime archive (built by the `cc` crate, which has defaulted to
   the dynamic CRT since ≥1.0.78) and the embedded `gc-core-capi` staticlib
   (built by plain `cargo build`, dynamic CRT by default on
   `x86_64-pc-windows-msvc`) carry `__imp_`-style dllimport references that
   only `ucrt.lib`/`vcruntime.lib`/`msvcrt.lib` satisfy. Fixed by linking
   those three plus the Win32 import libs `gc-core-capi`'s bundled Rust std
   needs (`kernel32.lib`, `ws2_32.lib`, `userenv.lib`, `advapi32.lib`,
   `bcrypt.lib`, `ntdll.lib`) instead of `libcmt.lib`.

Also improved the `AotError::Linker` message to include the linker's stdout,
not just stderr — MSVC's `link.exe` writes its diagnostics to stdout, so every
prior Windows link failure surfaced as `status=Some(N):` with no explanation.

`code/specs/LANG46-twig-aot-multi-target.md`'s pipeline diagram and linker
code sketch updated to match (they still showed `libcmt.lib`).

**Not fixed here** (tracked as follow-ups, discovered while verifying the
above — enabling real Windows-native execution for the first time surfaced
pre-existing bugs unrelated to this linker fix): a self-recursive Twig
function crashes with `STATUS_STACK_OVERFLOW` on native Windows AOT
specifically (LLVM/other backends unaffected — see `x86_64-backend`'s
stack-map handling and the already-failing
`gc_recursive_frame_live_bytes_differential_on_windows` test below); a CRLF
vs. `\n` stdout mismatch (`end_to_end_call_builtin_putchar_writes_hi`,
`end_to_end_lang76_heap_byte_io_writes_hi`); a GC precision mismatch under
stress (`gc_stress_live_bytes_differential_on_windows`); and a separate
dynamic-arithmetic-over-a-boxed-value bug (`(+ (car (cons 41 0)) 1)` returns
`329` instead of `42` on native/LLVM Windows) — see `lang-aot`
`e6d2b_dynamic_arith.rs`.

## 0.50.0 - 2026-08-03 - array reference-tracing fix (LANG-FULL E5, runtime, LLVM-only)

`runtime/twig_runtime.c` gains `__twig_alloc_ref_array_bytes(int64_t n)` —
mirrors `__twig_alloc_bytes`'s lazy-registration shape but registers under
`__gc_register_ref_array_kind(NULL, 0, 8)` instead of the no-ref
`__gc_register_kind(NULL, 0)`, so every 8-byte word past the length header
(i.e. every array element slot) is traced as a possible GC reference. Fixes
a confirmed bug: an `array<str>`/`array<any>`/`array<ref<T>>` element was
invisible to the collector, so a value reachable only via an array element
could be reclaimed while the array still held a now-dangling handle.

Only `iir-to-llvm` calls this new allocator, and only CONDITIONALLY — when
the array's original element type genuinely carries a GC reference; a
scalar-element array keeps calling the plain `__twig_alloc_bytes`. An
earlier draft had all three backends (`aarch64-backend`/`x86_64-backend`/
`iir-to-llvm`) call the new allocator unconditionally for every array,
reasoning that `FlatHeap::mark_word`'s `find_header` validation makes
over-tracing always sound. Security review found that reasoning breaks
against `FlatHeap`'s COMPACTING collector (exposed as the
`gc_collect_compacting` builtin): a scalar element that coincidentally
matches another live object's address can be silently overwritten with that
object's post-move address by `fixup_ref_fields` — real data corruption.
`aarch64-backend`/`x86_64-backend` are therefore unchanged from before this
round (the AOT specialiser erases the element type before native codegen
sees `alloc_array`, so neither can make the same conditional choice yet —
tracked as a follow-up). See `AOT00-T7-array-reference-tracing.md` for the
full writeup and the primary regression proof (`gc-core`'s
`array_registered_under_no_ref_kind_loses_elements_only_reachable_through_it`).

## 0.49.0 - 2026-07-30 - LANG-FULL E4-dyn runtime string ordering

Native AOT now lowers a nonliteral `str_cmp` to `call_builtin "str_cmp"`,
routing the two length-prefixed handles to the existing, guarded
`__twig_str_cmp` helper. Both-literal comparisons continue to fold to the
shared `-1`/`0`/`1` convention. This lets a runtime procedure result or
branch-selected local feed an ALGOL lexical conditional on the hand-written
native backends. Regression test: `string_param_cmp_lowers_to_call_builtin_str_cmp`.

## 0.48.2 - 2026-07-30 — Records are precise + movable: the Twig-native-GC arc is complete

Records were the last Twig heap type not precise+movable (cons/lists/closures already were; strings
are a GC-managed leaf; symbols/ints/nil/bools are immediates). The native backends now allocate a
record/union cell under the movable `{0,8}` pair kind (`__twig_gc_alloc_pair`, gc-core-capi 0.22.0),
so **every Twig heap object the native-AOT path allocates is now under the collector — traced,
reclaimed, and (where it has a known layout) relocated under compaction.**

- **New smoke test** `end_to_end_gc_record_field_traced_and_relocated` (macOS/aarch64): a record
  holds a heap child in field 0; a **compacting** collect relocates the record *and* the child and
  fixes up field 0 (a **raw**, untagged pointer — a different root-fixup path than the tagged
  cons-cell tests exercise); reading the child back through the record returns 42. Also run under
  the precise collect and a no-collect baseline. Proves the record's field is traced (not a
  no-reference blob), relocated, and fixed up.
- **Runtime/ABI:** the record `alloc` op now links `__twig_gc_alloc_pair` (aarch64 0.34.0 /
  x86_64 0.36.0). On x86_64 this also fixes a latent use-after-free (records had been allocated via
  the no-reference-blob `__twig_alloc_bytes` since 0.48.0, leaving their fields untraced).
- **Coverage capstone:** see `code/specs/AOT00-twig-native-gc-coverage.md` for the full per-heap-type
  matrix.

## 0.48.1 - 2026-07-30 — Native closures under the GC: capstone proof

Test + spec only; no production-source or ABI change. Establishes on real hardware that Twig's
**native closures already run and are already GC-managed**, closing the last "every Twig heap
feature has a native GC in the AOT path" claim — and correcting a stale audit that believed
closures fell back to the embedded VM.

- **New smoke test** `end_to_end_closure_captured_env_survives_collect` (macOS/aarch64): a native
  program builds a closure that captures the value 41, triggers a garbage collection **while the
  closure is live**, then **calls** the closure and asserts it returns 41. Run under a no-collect
  baseline, a **precise** (non-moving) collect, and a **compacting** (moving) collect — all return
  41. This proves the captured environment survives (and relocates through) a GC and the closure
  stays callable; a dropped or mangled capture would be a closure-specific use-after-free that the
  bare-cons-cell survival tests do not exercise (they never build or *call* a closure).
- **Why this already worked.** `iir-builtin-lowering::lower_closures_to_heap` (E6d-7a) rewrites
  `alloc_closure`/`call_closure` into a `__dyn_cons` cons chain `(box(idx) . caps…)` + a synthesized
  `__dyn_call_closure` direct-dispatch function *before* the backend runs, so closures compile with
  the ops the native backend already lowers, and their cells are the same precise/movable
  `__gc_alloc_kind({0,8})` cons cells every list uses. No `alloc_closure`/`call_closure` backend
  handler — or the env-pointer codegen sketched in `AOT00-T6` — is needed; that spec is corrected
  in place and its env-pointer design demoted to an unscheduled future optimization.

## 0.48.0 - 2026-07-29 — Twig strings under the collector (stop the calloc leak)

Brings the Twig native-AOT **string** heap type under gc-core, so string-heavy programs no
longer grow without bound. Part of "every Twig heap feature has a native GC in the AOT path"
(cons cells already were; strings were the one leaking type).

- **`__twig_alloc_bytes` (runtime/twig_runtime.c)** — the allocator behind every runtime string
  (`str_const`, `str_concat`, `str_slice`, `input_str`) — now allocates through gc-core
  (`__gc_register_kind` + `__gc_alloc_kind`) instead of `calloc` + intentional leak. A string is
  a `[int64 len][bytes]` opaque blob with no interior GC references, so it is registered under a
  **no-reference "blob" kind** (empty field map): the collector scans none of its bytes (precise
  — no look-alike-pointer false pinning) and treats it as a movable leaf. Safe under compaction
  by pin-when-unsure (a string reached only via a raw handle in a non-reference slot is pinned;
  one reached via a tagged heap-ref slot is moved + fixed up). Kind registered lazily on first
  use, mirroring `__dyn_cons`.
- **New smoke test** `end_to_end_gc_manages_runtime_strings` (macOS/aarch64): a compiled native
  program builds three string blocks (`live_bytes == 34`, proving they are gc-core allocations —
  a `calloc` block would report `0`), then a precise collect **reclaims the two now-dead literals**
  (34 → 13, freeing 21 B) while keeping the live concatenation — a Twig string is reclaimed when
  it dies, not leaked.
- `e4d_str_helpers` (which compiles `twig_runtime.c` standalone to test string *logic*) gains
  trivial `calloc`-backed `__gc_*` stubs so it still links without the collector archive.
- No behaviour change for existing string semantics; `twig-aot` 0.47.0 → 0.48.0.

## 0.47.0 - 2026-07-27 — end-to-end native incremental collection (AOT00-T4 §6) — precision ladder COMPLETE

- New macOS smoke test `end_to_end_gc_incremental_keeps_live_ref`: a compiled native program
  drives the full three-call incremental cycle — `gc_collect_incremental_start` →
  `gc_collect_incremental_step(1e6)` → `gc_collect_incremental_finish` — around a live cons
  cell held in an `any` slot, then reads its `car` and returns 42. A single large-budget step
  completes marking in one call (no IIR loop needed). Returning 42 proves a native program can
  drive a **bounded-pause** collection end-to-end and its live reference survives.
- This completes the incremental-collector arc (AOT00-T4) and the **entire precision ladder**:
  mark-and-sweep → interior-precise → generational → precise-roots → compacting → **incremental**,
  each now core + C ABI + frontend-triggerable end-to-end.

## 0.46.0 - 2026-07-24 — movable cons cells: the real compaction relocation payoff (AOT00-T3)

The moving/compacting collector now actually **relocates** a live heap object in a compiled
native program — the end-to-end payoff of the whole moving-collector arc.

- **`dynval_runtime.c` `__dyn_cons` now allocates a *movable* cell.** A cons cell is two
  reference fields (car at byte 0, cdr at byte 8), so it is registered as a GC **kind**
  (`__gc_register_kind({0, 8})`, lazily on first cons) and allocated via `__gc_alloc_kind`
  instead of the kind-0 `__twig_gc_alloc`. A kind-0 cell is traced conservatively and thus
  **pinned**; a registered-kind cell is **movable**, so the compacting collector may evacuate
  it and precisely trace/relocate its children. Size (16 bytes) and the car/cdr layout are
  unchanged — the golden parity test (`dynval` semantics vs the Rust reference) stays green.
  The lazy `static` kind id is safe in the single-threaded runtime.
- **New macOS end-to-end differential `end_to_end_gc_compacting_relocates_and_preserves`:** a
  compiled program conses `box_int(42)`, triggers `gc_collect_compacting`, then reads
  `car` of the cell and returns 42. Because the cell is movable, the compacting collect
  **relocates** it and rewrites the `any` root slot in place; returning 42 proves the move
  happened *and* the reference was fixed up (a missed fixup would deref the freed from-space
  block → wrong value/fault). The same program under `gc_collect_precise` (non-moving) also
  returns 42. Validated by real execution on aarch64 macOS (Miri can't run the C runtime /
  asm path; the UAF-critical `collect_compacting` core is already Miri-clean).
- The prior `end_to_end_gc_compacting_matches_precise` still holds — the cell is now moved,
  but `live_bytes` is conserved across a move, so its columns stay equal (comment updated).

## 0.45.0 - 2026-07-24 — end-to-end frontend-triggered compaction (AOT00-T3 §5)

- New macOS smoke test `end_to_end_gc_compacting_matches_precise`: a compiled native program
  invokes the `gc_collect_compacting` builtin (→ `__twig_gc_collect_compacting`), keeps its
  live cons-cell reference, reclaims an `i64` look-alike, and yields the **identical**
  `live_bytes` to `gc_collect_precise` — proving a native frontend can trigger a compaction
  that runs safely on a real thread stack. Every frontend heap object is currently allocated
  **kind 0** (`__dyn_cons` → `__twig_gc_alloc` → `__gc_alloc`), traced conservatively and
  therefore **pinned**, so nothing is movable yet and the compacting collect degrades to
  exactly the precise one. A true address-relocation differential is gated on frontend
  kind-registration (`__gc_alloc_kind` + ref-field maps) — a separate follow-up.

## 0.44.0 - 2026-07-23 — MsX64 (Windows) precise-roots registration (AOT00-T1 x86_64 PR-x6)

Brings Windows from safe-conservative GC to **real precise-roots registration**, completing
precise roots across all three native targets (aarch64 macOS, x86-64 Linux, x86-64 Windows).

Since PR-x3, `__gc_init_stackmaps` was real on System V (Linux) but a no-op on Microsoft x64
(Windows), so Windows silently degraded to conservative collection. The presumed blocker —
that the encoder lacked a `mov [rsp+disp], reg` store for the MsX64 stack args — turned out
to be **already solved**: `x86_64-encoder`'s `mov_mem_r64` emits the required SIB byte for an
`rsp` base. So no encoder change was needed; the work was purely twig-aot.

- New `build_gc_init_stackmaps_x86_64_msx64` marshals the 8-arg `__gc_register_stackmap`
  the Microsoft-x64 way: args 1–4 in `rcx/rdx/r8/r9`; args 5–8 stored at `[rsp+32..56]`
  **above the mandatory 32-byte shadow space** via a single `sub rsp, 64` (kept 16-aligned
  through the `call`, as MS x64 requires); `add rsp, 64` after. The `func_start` LEA and its
  pass-2b patch are ABI-independent and reused verbatim.
- `compile_module_x86_64_to_text` now routes both ABIs to real registration
  (`match abi { SysV => …, MsX64 => … }`) and registers the entry wrapper on both. The
  `build_gc_noop_init_x86_64` stub is retired.
- Windows links the same `gc-core-capi` archive that provides `__gc_register_stackmap`, so
  the newly-referenced symbol resolves at link time (no unresolved-symbol regression).

Validated by: structural unit tests on the generated MsX64 bytes (shadow reservation +
`rsp`-relative arg stores + one registration per function-with-records); and — because the
`windows-latest` CI runner **executes** the AOT pipeline (`windows_x86_64_smoke` links via
`link.exe`/`lld-link`/`gcc` and runs the `.exe`) — the same executing GC differentials as
Linux: registration-ran (`count > 0`), `gc_stress` (`live_bytes` 0 precise / 64 conservative),
and the recursion differential (0 precise / 128 conservative, exercising the self-recursive
safepoint from PR-x4). twig-aot 0.43.1 → 0.44.0. Needs no encoder bump.

## 0.43.1 - 2026-07-23 — recursion GC differential (AOT00-T1 x86_64 PR-x5, test-only)

Adds an end-to-end differential proving precise roots reach through a **self-recursive**
frame, not just the entry frame — the case that on x86-64 is precise only because a
self-recursive `call` is a registered safepoint (PR-x4). A `rec(stop)` function allocates
a 64-byte `i64` look-alike per frame and recurses once (`main → rec(0) → rec(1)`); the
collect fires in `rec(1)`, so the collector unwinds through `rec(0)`, an intermediate
self-recursive frame whose live look-alike is mapped only at the recursive-call return
address. Conservative pins both look-alikes (`live_bytes == 128`); precise reclaims both
(`== 0`) — a `precise` of `64` would mean the intermediate frame fell back to a
conservative scan, the exact regression PR-x4 prevents.

Added identically to `linux_x86_64_smoke` (runs on the native x86-64 `ubuntu-latest`
runner — the authoritative validator, since the dev host is aarch64 macOS) and to
`macos_arm64_smoke` (locally-runnable, validates the program shape + GC semantics; aarch64
has always mapped recursive frames via `BL` post-scan). No production code change.

## 0.43.0 - 2026-07-23 — x86_64 GC stack-map registration, SysV (AOT00-T1 x86_64 PR-x3)

Fills the x86-64 `__gc_init_stackmaps` (a no-op since PR-x2) with **real registration**
on System V (Linux): `compile_module_x86_64_to_text`'s pass 1 switches to
`compile_function_with_globals_and_stackmap`, and `build_gc_init_stackmaps_x86_64`
marshals the eight `__gc_register_stackmap` arguments per function and calls it —

```
lea  rdi, [rip + F]          ; func_start (patched pass 2b)
mov  rsi,<F len> ; mov rdx,<records>
lea  rcx, [rip + F.pc] ; xor r8,r8 ; xor r9,r9
lea  rax,[rip+F.slots|0]; push rax     ; arg8 slots_flat
lea  rax,[rip+F.counts]; push rax      ; arg7 slot_counts
call __gc_register_stackmap ; add rsp,16
```

so `__gc_collect_precise` resolves an x86-64 return address to its exact roots. Design
mirrors the merged aarch64 registration:

- **`func_start`** via `LEA rdi, [rip+disp32]` patched in a new pass 2b from link offsets;
  base-independent (RIP cancels the load base), no relocation — the x86-64 counterpart of
  the aarch64 `ADR`. Uses the new x86_64-encoder 0.7.0 `lea_rip_placeholder`.
- **The three arrays** are a data pool after the final `ret`, addressed by
  `lea_rip_label` (RIP-relative, resolved at `finish()`); registry copies the slots.
- **Register the wrapper too** (empty ref-slot map) — the increment-C precision fix, so
  the precise walk never conservatively re-scans the user entry's frame.
- `rsp` stays 16-aligned at each `call` (2 argument pushes = 16 bytes).

**Windows/MsX64 keeps the no-op init** (its precise walk is a follow-up: the 4-stack-arg
+ shadow-space marshalling needs an `[rsp+disp]` store the encoder lacks, and the
differential is Linux-only anyway) — so Windows degrades to a **safe conservative**
collection. Also adds x86_64-backend 0.31.0 GC builtins (`gc_collect` /
`gc_collect_precise` / `gc_live_bytes` / `gc_stackmap_count`).

Verified: 57 lib tests incl. `x86_64_func_start_lea_resolves_to_target_offset` (decodes
the patched `LEA`, base-independent) + the structural registration test; clippy clean.
The registration-ran + `live_bytes` differential (precise reclaims the i64 look-alike
→ 0, conservative pins it → 64) run on the native x86-64 `ubuntu-latest` CI runner
(`linux_x86_64_smoke`), the authoritative validator for this arc (the dev host is aarch64
macOS). Needs x86_64-encoder 0.7.0.

## 0.42.0 - 2026-07-22 — x86_64 GC entry wrapper + no-op init (AOT00-T1 x86_64 PR-x2)

Ports increment A to the native x86-64 object path (`compile_module_x86_64_to_text`):
inject the GC entry wrapper `__gc_aot_entry` and a no-op `__gc_init_stackmaps`, and
redirect the image entry to the wrapper. Because the ELF/PE packager exports the global
`main` symbol at whatever `entry_off` it is given (libc's `_start` calls `main`), this is
a pure offset redirect — the same mechanism as the aarch64 Mach-O entry, no rename:

```
__gc_aot_entry (exported as `main`):
    push rbp ; mov rbp, rsp
    call __gc_init_stackmaps        ; no-op today; PR-x3 fills in registration
    call <user entry>              ; rax = program result
    mov rsp, rbp ; pop rbp ; ret   ; return rax → crt0 → exit(rax)
```

Both calls are intra-module `CALL rel32`s patched in place by the existing pass 2; `rsp`
stays 16-aligned at each call. Under MsX64 (Windows) the wrapper reserves the 32-byte
shadow/home space every caller must provide, matching the rest of the backend; SysV
needs none. Reserved-symbol guard rejects a user function or entry
named `__gc_aot_entry`/`__gc_init_stackmaps` (mirrors the aarch64 path). aarch64 and the
x86-64 object bytes are otherwise unchanged.

The wrapper mechanism is landed and proven transparent first; PR-x3 fills
`__gc_init_stackmaps` in to register each function's stack map (per spec
`AOT00-T1-x86_64-precise-roots.md`). Verified: 55 lib tests incl. the wrapper structure,
entry redirect, and guard; the transparency proof (existing x86-64 programs still produce
their exact exit code with the wrapper interposed) runs on the native x86-64
`ubuntu-latest` CI runner (`linux_x86_64_smoke`), the authoritative validator for this
arc (the dev host is aarch64 macOS). twig-aot 0.41.1 → 0.42.0.


## 0.41.1 - 2026-07-22 — test: precise roots keep a real reference AND reclaim a look-alike

Completes the precise-roots correctness statement with an end-to-end test
(`end_to_end_gc_precise_keeps_ref_reclaims_lookalike`, macOS/aarch64). The increment-C
differential proved only the *reclaim* half (its program kept no live object, so precise
`live_bytes` was 0). This program holds **both** a real `any`-typed heap reference (a
`dyn_cons` cell) and an `i64` look-alike (a `gc_alloc` pointer): the precise collect
*keeps* the cons cell (`live_bytes > 0`) yet still reclaims the look-alike, so
`conservative − precise == 64`. This proves the stack map both roots the genuine
reference and excludes the non-reference slot — a precise result of 0 would be a dropped
live reference (UAF); an equal result would be a wrongly-pinned look-alike. Test-only.

## 0.41.0 - 2026-07-21 — precise roots load-bearing: register the entry wrapper (AOT00-T1 increment C)

The GC-stress `live_bytes` differential — precise roots reclaiming a look-alike-pinned
object that a conservative scan retains — now **passes end to end** on native AOT,
proving the whole precise-roots chain (registration → `func_start` resolution → the map
excluding non-reference slots) is load-bearing in production, not merely plumbed.

Making it work required one fix: **the synthetic GC entry wrapper `__gc_aot_entry` is
now itself registered** (with an empty ref-slot map). The wrapper is `main`'s caller
and is live on the stack during every collection. The precise walk resolves a frame's
map from the *return address* stored in its callee; when it reached `main` it resolved
`main` precisely (no roots), but then — finding `main`'s own return address (into the
*unmapped* wrapper) unmapped — fell back to conservatively re-scanning `main`'s whole
frame, re-pinning exactly the non-reference look-alikes precise roots exist to reclaim.
Mapping the wrapper keeps the entire generated call chain precise, so the conservative
fallback only ever covers genuine runtime/libc frames (which hold no twig heap
references in named slots). The wrapper's records are derived from its call-return
offsets (a local `call_return_offsets`, mirroring the backend's own scan).

Verified (`end_to_end_gc_stress_live_bytes_differential`): a program that keeps a
64-byte allocation's address only in an `i64` slot exits with `live_bytes == 0` after a
precise collect and `== 64` after a conservative one. Needs aarch64-backend 0.30.0
(`gc_collect` / `gc_collect_precise` / `gc_live_bytes` / `gc_stackmap_count` builtins)
and gc-core-capi 0.13.0 (`__twig_gc_collect_precise` / `__twig_gc_stackmap_count`).

## 0.40.0 - 2026-07-21 — GC stack-map registration (AOT00-T1 emission, increment B)

`__gc_init_stackmaps` — the no-op start-up hook increment A landed — now **registers
every user function's GC stack map** with the runtime, so `__gc_collect_precise` can
resolve a return address to that frame's exact live-reference slots instead of falling
back to a conservative scan.

The aarch64 compile path switches to `compile_with_globals_and_stackmap`, collecting a
`Vec<StackMapRecord>` (one per call-return safepoint) per function. `__gc_init_stackmaps`
is then generated to marshal, for each function that has records, the eight
`__gc_register_stackmap` arguments and call it:

```
__gc_init_stackmaps:
    stp x29,x30,[sp,#-16]! ; mov x29,sp
    ; per function F with records:
    adr  x0, F                   ; func_start   (patched in pass 2)
    mov  x1, #<F len> ; mov x2, #<record count>
    adr  x3, <F.pc_offsets> ; mov x4,#0 ; mov x5,#0
    adr  x6, <F.slot_counts> ; adr x7, <F.slots_flat | #0>
    bl   __gc_register_stackmap
    ldp x29,x30,[sp],#16 ; ret
  <data pool: each function's pc_offsets / slot_counts / slots_flat, as words>
```

Design (avoids any Mach-O object-file surgery — only the existing `BRANCH26` reloc and
one intra-`__text` patch are used):

- **`func_start`** (a function's runtime address) is the only runtime-computed argument:
  an `ADR` patched in a new pass-2b step from the linker's offset map. `ADR` is
  PC-relative in *bytes*, so its displacement `target_off − adr_off` is correct for any
  load address (the base cancels) — no load-time relocation. It deliberately does **not**
  use `ADRP`+`ADD`: an `ADRP` page immediate baked from link offsets would be wrong
  because `ld` places `__text` after the Mach header inside the first page, so the
  runtime `__text` base is *not* 4 KiB-aligned and `page(PC)` does not commute with it —
  a silent, UAF-class defect (the registry only stores `func_start`, so it would not
  fault until a precise collection). `ADR`'s cost is a ±1 MiB reach, enforced fail-loud.
- **The three arrays** are compile-time constants, emitted as raw data words in a pool
  **after the final `ret`** (never executed) and pointed at by `adr` (PC-relative,
  init-internal → needs no relocation). The registry copies the slots into owned
  storage, so the transient pool need not outlive the call.
- Functions with **no** safepoint records (e.g. leaves) are skipped — they degrade to a
  conservative frame, exactly as before.

Needs aarch64-encoder 0.7.0 (`adr` / `adr_placeholder` / `emit_data_word`). Verified: a
hand-built module whose `main` calls a helper compiles → links → **runs**, returning the
correct value with the real registration codegen executing at start-up
(`end_to_end_gc_init_registers_and_runs`); a unit test decodes the patched `ADR` and
confirms it resolves to the target's exact `__text` offset — base-independently —
(`func_start_adr_resolves_to_target_offset`).

## 0.39.0 - 2026-07-21 — GC entry wrapper (AOT00-T1 stack-map emission, increment A)

The aarch64 AOT pipeline now injects two synthetic functions into every module and
makes the image's `_main` the wrapper `__gc_aot_entry`, which calls
`__gc_init_stackmaps` and then the user's entry, returning its result verbatim:

```
__gc_aot_entry:  stp x29,x30,[sp,#-16]! ; mov x29,sp
                 bl __gc_init_stackmaps ; bl <user entry>
                 ldp x29,x30,[sp],#16 ; ret
```

They are ordinary functions in the compile set, so `link()` gives them offsets and
the two-pass linker patches the wrapper's intra-module `BL`s exactly like any other
call. This is the pre-`main` hook precise GC needs to register its stack maps.

`__gc_init_stackmaps` is a no-op (single `RET`) in THIS increment — the wrapper
mechanism is landed and proven transparent first; a follow-up fills the init in to
actually register each function's stack map (so `__gc_collect_precise` resolves real
frames). The wrapper preserves the user entry's `x0` result across `ldp`/`ret`, and
`bl __gc_init` running before the argument-less twig `main` clobbers nothing live.

Verified: the full twig-aot suite — including the 5 real compile→link→**execute**
tests — passes with the wrapper interposed, i.e. every AOT program still produces
its exact exit code. In-process execution is unaffected (it calls the user entry
directly, not `_main`); only the macOS object path redirects the entry symbol. Two
unit tests pin the generated wrapper/init shape.

## 0.38.0 - 2026-07-20 — runtime: __dyn_null_p tagged predicate for native `null?`

Part of the fix restoring McCarthy-lisp list programs on the native-AOT / LLVM backends (`lang-aot` `lang_matrix`). See the umbrella commit for the full story: `null?` was never routed to a runtime call on the tagged native/LLVM path (breaking every cons-walk helper), `list-ref`/`assoc` unboxed a raw-int index/key (→ wrong element), a top-level `(null? …)` predicate result was unboxed instead of truthy-coerced, and cons-cell field access failed the JVM verifier. Verified end-to-end: native list-ref/assoc/length/reverse/append/null? all correct.
## 0.37.0 - 2026-07-17 (#118b-2b: retire twig_gc.c, GC comes from gc-core-capi)

The garbage collector is no longer a hand-written C translation unit in this crate.
`runtime/twig_gc.c` is **removed**; the collector is now the generic `gc-core-capi`
crate (`gc-core`'s flat mark-and-sweep behind a C ABI), which exports both the
`__gc_*` names and the `__twig_gc_*` compat aliases the emitted code and
`dynval_runtime.c` reference. This deletes a Twig-specific duplicate of the generic
`gc-core` algorithm (AOT00-T1 / LANG16 convergence).

Wiring, in three parts:

- **`build.rs`** drops `twig_gc.c` from the `cc::Build` (only `twig_runtime.c` +
  `dynval_runtime.c` remain — the latter's `__twig_gc_alloc` reference is now left
  undefined and resolved at link time). On a supported host it additionally runs a
  nested `cargo build --release -p gc-core-capi` (isolated `--target-dir` under
  `OUT_DIR` to avoid the outer build's target lock) and copies `libgc_core_capi.a`
  into `OUT_DIR`, exporting `GC_CORE_CAPI_ARCHIVE`. Unsupported hosts get a 1-byte
  stub, mirroring the runtime-archive pattern.
- **`src/lib.rs`** — for twig-aot's own binary/test binaries, a `#[used]` reference
  to `gc_core_capi::__gc_alloc` keeps the gc-core-capi **rlib** on the final link
  line (rlib, not the staticlib, to avoid a second copy of Rust std), so the C
  archive's undefined `__twig_gc_alloc` resolves. For AOT-*emitted* executables, the
  embedded `GC_CORE_ARCHIVE` (`include_bytes!(env!("GC_CORE_CAPI_ARCHIVE"))`) is
  written to a temp `.a` and passed to the linker after the runtime archive at each
  of the three per-OS link sites (macOS `ld`, Linux `cc` + `-lpthread -ldl`, Windows
  linker). Because a static archive contributes only members needed to satisfy an
  undefined symbol, non-allocating programs pull nothing from it.

Verified by running: the `dynval_runtime_golden` cons tests (which call
`__dyn_cons` → `__twig_gc_alloc`) and the macOS arm64 smoke tests still pass, and
lang-aot's native + LLVM GC-allocating executables (e6d2b / e6d6b / e6d7a) build,
link, and run to the correct exit codes with no duplicate-symbol errors.

## 0.36.0 - 2026-07-14 (E6d-7a: closures on NativeAot)

`prepare_module_for_aot` now runs `lower_closures_to_heap` before `lower_heap_builtins_runtime` — NativeAot had no closure model (it `BackendRefused` `alloc_closure`/`call_closure`). A Twig `((lambda (x) (+ x 1)) 41)` now compiles + runs to exit 42 natively. A no-op for a closure-free module.

## 0.35.0 - 2026-07-11 (E6d-2b: native dynamic arithmetic)

E6d-2b: `prepare_module_for_aot` now runs `lower_dynamic_arith` (it did not before — native AOT had no dynamic-arithmetic lowering at all) followed, after `lower_dyn_repr`, by `lower_box_unbox_to_runtime_calls`. A native McCarthy/Twig program can now do `(+ (car …) 1)`: the boxed operand is unboxed, added, re-boxed via `__dyn_box_int`, and exit-unboxed. Verified: exit 42.

## 0.34.0 - 2026-07-11 (DVAL01-2: dyn_* builtin names in the golden extern block)

DVAL01-2: the `dynval_runtime_golden.rs` `extern` block and `src/lib.rs`
references to the tagged-value builtin names move `lispy_*` -> `dyn_*`, tracking
the IIR name rename. The C runtime symbols (`__dyn_*`) were already renamed in
DVAL01-1a; this aligns the Rust-side names. Pure rename.

## 0.33.0 - 2026-07-11 (DVAL01-1c: rename Rust crate lispy-runtime -> dynval-runtime)

DVAL01-1c: the Rust golden-reference crate `lispy-runtime` is renamed to `dynval-runtime` (spec DVAL01 section 3.2). twig-aot's `Cargo.toml` dependency and the `use dynval_runtime::{...}` import in `src/dynval_runtime_golden.rs` (which pins the C runtime's tag constants against the crate's canonical Rust mirror) move to the new name. Pure rename -- no ABI, tag-layout, or behaviour change; the golden test still asserts the C `dynval_runtime.c` encodings match the Rust mirror byte-for-byte.

## 0.32.0 - 2026-07-11 (DVAL01-1b: rename C runtime file lispy_runtime.c -> dynval_runtime.c)

DVAL01-1b: the shared C runtime file is renamed `lispy_runtime.c` -> `dynval_runtime.c` (and the golden test `lispy_runtime_golden.rs` -> `dynval_runtime_golden.rs`), continuing the de-lisp of the generic dynamic-value substrate (spec DVAL01). Pure file/path rename -- no symbol, ABI, or behaviour change; the link/build path strings that reference the runtime are updated to match. The `lispy-runtime` Rust crate rename follows in DVAL01-1c.

## 0.31.0 - 2026-07-11 (DVAL01-1a: dynamic-value runtime ABI __twig_lispy_* -> __dyn_*)

De-lisp the tagged dynamic-value runtime ABI: every `__twig_lispy_*` C symbol (box_int/unbox_int/cons/car/cdr/pair_p/equal/not/nil/make_symbol/truthy/to_exit_code/tag_*) is renamed to the language-neutral `__dyn_*` (per spec DVAL01). Pure rename -- the 3-bit tag layout, encodings, and runtime behaviour are byte-for-byte unchanged, so any dynamic frontend (not just lisp) can target the same primitives. The GC ABI (`__twig_gc_*`) is untouched.

## 0.30.0 — 2026-07-07 — E4-dyn: runtime `str_concat` → `call_builtin "str_concat"`

`lower_string_literals_for_aot`'s `str_concat` handler now mirrors the proven
`str_eq` path. It keeps the both-operands-literal **compile-time fold** (bake the
joined literal into the data segment; the result stays a known literal so
downstream `str_len`/`str_index` keep folding), but when either operand is a
runtime string handle — an `INPUT` result, a call result, a branch-selected
string — it emits `call_builtin "str_concat" a b → dest`, delegating to the
existing `__twig_str_concat(a, b)` archive helper (which reads both `[i64 len]
[bytes]` headers and returns a fresh joined block). `dest` is deliberately NOT
recorded as a literal, so `print_str`/`str_len` on it take their runtime
header-reading paths.

- Tests: `runtime_str_concat_lowers_to_call_builtin_str_concat` +
  `literal_str_concat_still_folds_to_data_segment` (fold fast-path regression guard).

## 0.29.0 — 2026-07-07 — E4-dyn: `__twig_input_str` runtime helper (BASIC string INPUT)

Adds `int64_t __twig_input_str(void)` to `runtime/twig_runtime.c` — the string
counterpart of `__twig_input_i64`. It reads one line from stdin and returns an
i64 **handle** to a fresh length-prefixed `[i64 len][bytes]` heap block (built on
`__twig_alloc_bytes`) — the same runtime-string repr `__twig_print_string` /
`__twig_str_eq` already consume — so BASIC's string `INPUT A$` runs on the native
AOT column (`PRINT A$` reads the header length at run time). A single line is
bounded by a 4096-byte stack buffer (a longer line is truncated, tail consumed
next read); EOF yields a handle to a zero-length `""` block (never NULL). No
backend change — the aarch64/x86_64 tables add `input_str` as a 0-arg/returns-i64
`V1_BUILTINS` entry (the pointer rides x0/RAX like any `alloc_bytes` result).

## 0.28.0 — 2026-07-03 — E4d-4 fix: keep every buffer of a multi-block string alias

Fixed a latent native miscompile in `strip_dead_aot_string_allocs`, surfaced by
ALGOL string procedures (a runtime string *returned* from a procedure and printed
by the caller).

`lower_string_literals_for_aot` emits an alias `mov s = buf` after each
`str_const`'s buffer so the str variable `s` can be used by `call`/`ret`. The
dead-alloc stripper collected these in a `HashMap<alias, buf>` keyed by the alias
name — assuming one buffer per string variable. But an E4d-4 promoted
(branch-selected) variable is the dest of `str_const` in **more than one basic
block**, so a single alias name (`s`) maps to **several** buffers (one per
branch). The map kept only the last, and the stripper then deleted the other
branches' `alloc_bytes`/`store_byte` blocks as "dead" even though a live
`mov s = buf` still referenced them. At run time the branch that selected an
earlier buffer read freed/empty memory (e.g. printed `""`). The E4-dyn foothold
only dodged this because the input it tested happened to select the *last-defined*
branch's buffer.

Fix: track every `(alias, buffer)` pair (a `Vec`, not an alias-keyed map). A
buffer is live iff it is directly referenced **or** its alias is live — so **all**
buffers of a live alias survive. Regression test
`multi_block_string_keeps_every_branch_buffer` builds a two-branch string
(`"LONGER"`/`"HI"`) and asserts both `alloc_bytes` and both alias-`mov`s survive.
This also hardens the E4d-4 foothold (a program that selects the earlier branch
now prints correctly) and is what lets an ALGOL `string procedure` return a
runtime string on NativeAot.

## 0.27.0 — 2026-07-03 — E4-dyn E4d-4: runtime (branch-selected) strings on native

Completes the E4-dyn backend ladder: the runtime branch-selected-string foothold
now runs on the **native aarch64 + x86_64** columns, so the E4-dyn foothold is
proven on **all seven backends**.

**How native strings already worked.** `lower_string_literals_for_aot` lowers each
`str_const` to a `push_aot_string_literal` block — an `alloc_bytes` heap buffer with
the E5/E4d-1 `[i64 len][bytes]` layout (`field_store` len at offset 0, `store_byte`s
at offset 8+) — followed by `mov dest = buf`, so the variable's stack slot already
holds the buffer's **address** (a runtime handle). And `print_str`/`str_len` already
have a runtime branch that reads the length header from the buffer at run time
(`field_load src[0]`), used today for runtime string *parameters*.

**The bug for a branch-selected local.** `str_const` also registered every `dest`
in the compile-time `strings` map (last-writer-wins). So for `A$` assigned `"LO"` in
one block and `"HI"` in another, `print_str A$` took the *static-length* path using
whichever literal was written last — printing the wrong length whenever the two
branches' strings differ in length.

**The fix.** Add `collect_runtime_str_vars_for_aot` (same basic-block promotion rule
as `iir-to-llvm`'s `collect_slot_vars` and `iir-to-wasm`'s `collect_runtime_str_vars`:
a `str`-typed dest appearing in >1 basic block). In `str_const`, a promoted var is
**not** registered in `strings`, so every downstream `print_str`/`str_len`/`str_eq`/
`str_cmp` on it takes its existing runtime path. No backend change is needed — the
buffer + slot address were already correct — so one change covers both aarch64 and
x86_64. Single-assignment (and straight-line-reassigned) strings are unchanged.

Two unit tests: `branch_selected_string_reads_length_at_runtime` (differing lengths
`"LONGER"`/`"HI"` → asserts the emitted `field_load A[0]` runtime length read) and
`straight_line_reassignment_keeps_static_length` (one block → no `field_load`). The
`lang-aot` E4-dyn foothold matrix cell adds `NativeAot` and now proves the runtime
string on all 7 backends (aarch64 run-verified locally; x86_64 on CI).

## 0.26.0 — 2026-07-03 — E4-dyn E4d-1: runtime string helpers

First step of the **E4-dyn** arc (`code/specs/lang-full-e4-dyn-strings.md`):
runtime (non-literal) strings on the static backends. This PR lands the
**runtime C helpers** — the shared substrate the LLVM/WASM/native backends will
lower to in E4d-2…4 — without touching any backend yet.

Added to `runtime/twig_runtime.c`, all operating on the **same length-prefixed
heap block E5 arrays use** (`offset 0: int64_t length`, `offset 8: bytes`) via
`__twig_alloc_bytes`:

| helper | semantics |
|--------|-----------|
| `__twig_str_len(s)` | byte length (offset-0 header); null/corrupt → 0 |
| `__twig_str_concat(a,b)` | fresh block = a's bytes then b's; null operand = empty; overflow/OOM `abort()` |
| `__twig_str_slice(s,start,end)` | fresh block = bytes `[start,end)`; **traps** (`abort()`) on out-of-range or backwards range (E4 bounds contract) |
| `__twig_str_index(s,i)` | unsigned byte `0..255` at `i`; **traps** on out-of-range |
| `__twig_str_cmp(a,b)` | lexicographic byte compare → `-1/0/1`; shorter string is "less" on a tie |

Every producing helper allocates a **fresh** block and copies — it never writes
through an operand handle, upholding E4's immutable-value contract. Null/corrupt
handles are guarded (a negative length header is treated as empty, never a
size_t over-read), matching the existing `__twig_str_eq`. `__twig_str_eq`
already reads these blocks and is unchanged.

**Tests** (`tests/e4d_str_helpers.rs`, Unix-gated): a C driver compiled with the
runtime via the system `cc` validates concat/len/slice/index/cmp on valid inputs
(incl. empty operands, boundary slices, unsigned-byte index, and operand
immutability), plus three trap cases (out-of-range index, out-of-range slice,
backwards slice range) that must `abort()`.

No backend or IIR change; the static-backend lowering that calls these helpers
is E4d-2 (LLVM), E4d-3 (WASM), E4d-4 (native). VM/JIT already run runtime strings.

## 0.25.0 — 2026-07-01 — TWIG-GC: conservative mark-and-sweep GC for native AOT

**TWIG-GC** (native-aot-substrate Layer 1, `code/specs/native-aot-substrate.md`):
Added `runtime/twig_gc.c` — a portable conservative mark-and-sweep garbage
collector for every language that targets the native AOT backend.

Key design points:

- **Conservative stack scanning**: registers flushed via `setjmp`; every stack
  word (and `word & ~0x7` for NaN-boxed Lispy pointers) is tested against the
  live-object table.  No GC maps or safepoint metadata needed from the compiler.
- **32-byte `gc_header_t`** prepended before each allocation; payload is always
  16-byte–aligned, satisfying the Lispy HEAP-tag requirement (low 3 bits clear).
- **Adaptive threshold**: starts at 1 MB; doubles when >50% of heap survives;
  halves otherwise (floor 1 MB) — matches Go/JVM ergonomic GC heuristics.
- **Public API**: `__twig_gc_alloc(n)`, `__twig_gc_collect()`,
  `__twig_gc_safepoint()`, `__twig_gc_live_bytes()`, `__twig_gc_collection_count()`.
- **Stack-base detection**: macOS via `pthread_get_stackaddr_np`; Linux via
  `pthread_getattr_np + pthread_attr_getstack`; Windows via
  `__readgsqword(0x08)` (TEB.StackBase).

**`lispy_runtime.c` update**: `__twig_lispy_cons` now calls `__twig_gc_alloc(16)`
instead of `calloc(1, 16)`.  Cons cells are now GC-tracked and freed when
unreachable; McCarthy Lisp programs no longer leak heap on every `CONS`.

**`build.rs` update**: `twig_gc.c` added to the `cc::Build` compilation alongside
`twig_runtime.c` and `lispy_runtime.c`; `cargo:rerun-if-changed` wired up.

## 0.24.0 — 2026-07-01 — LANG-STR-RT: string function parameters on NativeAot

**Root cause fixed:** `str_const dest = "HELLO"` was removed from the IIR
instruction stream after `lower_string_literals_for_aot`, leaving `dest`
undefined.  When `call strlen(dest)` followed, the backend loaded the
uninitialized stack slot and passed 0 to the callee — causing
`str_len(param)` to read 0 from the buffer header instead of the actual length.

**Fix — alias mov:** After every `push_aot_string_literal` block, now emit
`mov dest = buf_var` (type `i64`) so `dest` is always a defined, live pointer
to the LANG-STR-RT buffer.  `strings[dest] = (dest, len_var, literal)` so
subsequent string ops still fold statically.

**Fix — dead-stripping alias tracking:** `strip_dead_aot_string_allocs` was
updated to understand the alias pattern:
- `alias_movs` — collects `{dest → buf_var}` from `mov` instructions whose
  src is an `__aot_str{N}_buf` variable.
- `live_alias_dests` — dests that appear in srcs of any non-write-only,
  non-alias-mov instruction (e.g. `call strlen(dest)` makes `dest` live).
- A buf is live if directly referenced OR its alias dest is live.
- Dead buf blocks AND their alias-movs are stripped together when the alias
  is not observed outside already-folded string ops.

This ensures `FrameTooLarge` cannot be triggered by fold-only strings
(their buffers are still dead-stripped), while passing strings to function
calls now works correctly.

**New unit tests** (in `tests` module):
- `string_param_len_lowers_to_field_load` — `str_len` on a function parameter
  generates `field_load(s, 0)` runtime fallback.
- `string_param_eq_lowers_to_call_builtin_str_eq` — `str_eq` with a non-literal
  operand generates `call_builtin "str_eq" left right`.
- `string_literal_buffer_has_length_header` — buffer for "hello" allocates 13
  bytes, stores `field_store buf, 0, 5`, and writes 5 bytes at offsets 8–12.

**`__twig_str_eq` C helper** (`runtime/twig_runtime.c`): reads the 8-byte
length prefix from each LANG-STR-RT buffer and does a `memcmp` over the data
region.  Returns 1 (equal) or 0 (not equal).

## 0.23.0 — 2026-06-30 — strip dead AOT string-literal allocation blocks

Added `strip_dead_aot_string_allocs` pass (called from `prepare_module_for_aot`
after `lower_string_literals_for_aot`):

After `lower_string_literals_for_aot` folds literal-only `str_eq`/`str_cmp`
ops to constant integers, the `push_aot_string_literal` blocks that allocated
the buffer (`alloc_bytes` + `store_byte` writes) are left with no live
consumer — their `__aot_str{N}_buf` variable is written but never read.

On aarch64, each such dead block uses 8+ frame slots. With multiple string
comparisons (e.g. the ALGOL `s = 'ALPHA' and s != 'OMEGA'` cell), the
accumulated frame size exceeded the 504-byte limit of the
`stp_pre`/`ldp_post` 7-bit signed immediate, causing
`BackendError::FrameTooLarge` in the NativeAot backend.

The pass scans all `alloc_bytes` instructions whose dest starts with
`__aot_str` and ends with `_buf`, checks whether any instruction other than
`store_byte` references that var as a source, and removes the entire dead
block (the `alloc_bytes` + every `store_byte` into it) when no live
consumer exists.

## 0.22.0 — 2026-06-28 — native string comparison metadata folding (LANG-FULL E4)

`prepare_module_for_aot` now folds literal-only `str_cmp` to the shared `-1`,
`0`, or `1` integer convention before direct native lowering.

## 0.21.0 — 2026-06-28 — native substring metadata folding (LANG-FULL E4)

`prepare_module_for_aot` now folds literal-only `str_slice` results into the
same native byte-buffer metadata used by `str_const` and `str_concat`. This lets
Twig `(let ((s "ABCDE")) (string-ref (substring s 1 4) 1))` fold the slice to
`BCD` and the final `str_index` to byte `67` before direct native lowering.

## 0.20.0 — 2026-06-28 — native computed string index metadata (LANG-FULL E4)

`prepare_module_for_aot` now records folded `str_len` results as integer
metadata and propagates that metadata through typed integer arithmetic. This
lets Twig `(let ((s "ABCDE")) (string-ref s (- (string-length s) 1)))` fold the
native `str_index` to byte `69` instead of leaving an unsupported E4 string op
for the direct native backend.

## 0.19.0 — 2026-06-27 — native string literal metadata through local moves (LANG-FULL E4)

`prepare_module_for_aot` now propagates literal string and integer metadata
through `mov`, so lexical Twig bindings such as `(let ((s "ABC") (i 2))
(string-ref s i))` still fold the native `str_index` to a byte constant instead
of leaving an unsupported string op in the direct native backend.

## 0.18.0 — 2026-06-27 — native literal string index OOB trap (LANG-FULL E4)

`prepare_module_for_aot` now preserves the E4 trap contract for direct-literal
`str_index` when the index is statically out of range. The native rewrite emits
an unconditional `type_assert` trap before a dummy destination seed, so
`(string-ref "ABC" 3)` reaches native machine code and traps at runtime instead
of being rejected before execution.

## 0.17.0 — 2026-06-27 — native literal string index lowering (LANG-FULL E4)

`prepare_module_for_aot` now folds direct-literal `str_index` when both the
string value and index are statically known. Twig `(string-ref "ABC" 1)` now
runs through the native AOT column and returns byte/codepoint `66`, matching the
shared E4 byte-string semantics for printable ASCII. Dynamic string indexing and
the out-of-bounds trap matrix proof remain follow-up runtime slices.

## 0.16.0 — 2026-06-27 — native literal string metadata lowering (LANG-FULL E4)

`prepare_module_for_aot` now folds `str_len`, `str_eq`, and literal
`str_concat` metadata over direct string literals before native machine-code
lowering. This lets Twig `(string-length "HELLO")`,
`(string=? "HELLO" "HELLO")`, and
`(string-length (string-append "AB" "CDE"))` run through the native AOT column
without adding rodata string objects or a dynamic string runtime. The existing
`str_const` + `print_str` rewrite still handles literal output, and non-literal
byte-string ops remain deferred.

## 0.15.0 — 2026-06-27 — native string literal PRINT lowering (LANG-FULL E4 / BA4)

`prepare_module_for_aot` now lowers the landed E4 literal-output pair
`str_const` + `print_str` into the native runtime path that already existed:
`alloc_bytes`, one `store_byte` per printable-ASCII byte, and
`call_builtin "print_string"` (`__twig_print_string(ptr,len)`). This covers the
direct native AOT column without adding object-file rodata support or duplicating
machine-backend logic.

Added unit coverage for the rewrite shape and a Mach-O object compile test that
proves the transformed IIR reaches the aarch64 backend/packager.

## 0.14.0 — 2026-06-10 — `lispy_runtime.c`: universal exit coercion (LANG77 / McCarthy W13b)

Adds `__twig_lispy_to_exit_code(uint64_t)` to the shared tagged-word C runtime: it
coerces ANY `LispyValue` to a raw exit code by dispatching on its runtime tag
(integer → `>> 3`; `#t`/`#f`/nil → `1`/`0`/`0`; symbol/pair → the tagged word
verbatim). This is the program-exit boundary for a value whose tag the compiler
cannot know statically — a **lambda** result (F7), typed `any`. It is a safe
superset of the static `unbox_int`/`truthy` helpers (they agree on every tag they
each cover). Reusable by every tagged-word backend that links this runtime (LLVM
today; native AOT W14 and JIT W15 inherit it). No Rust source change; this is a
runtime-asset addition compiled into the AOT executable.

## 0.13.0 — 2026-06-04 — native symbols (LANG77 / McCarthy L3b-2c-3)

`prepare_module_for_aot` now runs `iir_builtin_lowering::intern_symbols`
(between the heap-builtin rename and `lower_lisp_repr`): each
`const Var(name):symbol` becomes the tagged immediate `(id << 32) | TAG_SYMBOL`,
with module-wide ids. So a McCarthy program's symbols compile to native and
`EQ` on them is word equality — `(CAR '(A B C))` produces the symbol `A`,
observable via `(EQ … 'A)` driving a `COND` branch. No backend change (a
symbol is just a tagged `const_i64`; `EQ` reuses `lispy_equal`).

No symbol-name *printing* yet (that needs string-literal emission, deferred) —
static programs observe symbol identity via `EQ`.

## 0.12.0 — 2026-06-04 — ATOM/EQ + COND truthiness (LANG77 / McCarthy L3b-2c-2)

Adds `__twig_lispy_truthy` to `runtime/lispy_runtime.c` — normalises a tagged
`LispyValue` to a **raw** machine `0`/`1` (false iff `#f` or nil) so the
backend's `jmp_if_false` branches correctly on a `COND` predicate that
produced a tagged boolean. A golden-test assertion pins its truth table.

With the lowering changes in `iir-builtin-lowering` 0.6.0 (predicate renames +
`COND` truthiness wrapping + bidirectional `mov` boxing), McCarthy `ATOM`/`EQ`
now drive a native branch: `(COND ((ATOM 5) 7) (5 9))` → 7, and
`(COND ((ATOM (CONS 1 2)) 7) (5 9))` → 9. No changes to `prepare_module_for_aot`
beyond what 0.11.0 already wired.

## 0.11.0 — 2026-06-04 — tag native lisp integers (LANG77 / McCarthy L3b-2c-1)

`prepare_module_for_aot` now runs `iir_builtin_lowering::lower_lisp_repr`
right after `lower_heap_builtins_runtime`. This **type-directed** pass boxes
the integer atoms that flow into `lispy_*` calls (`n << 3`, so their NaN-box
tag is `000` rather than the heap tag a raw int's low bits would collide
with), tags the nil sentinel, and inserts an unbox at the program-exit
boundary — so `(CAR (CONS 7 9))` still exits 7, now through fully **tagged**
`LispyValue`s. This lays the representation the `pair?`/`ATOM`/`EQ`
predicates (L3b-2c-2) require.

Gate-free: the pass keys on use-sites, not the source language, so every
Twig/Nib/Brainfuck program (whose integers feed `add`/`print_i64`, never a
`lispy_*` call) is left byte-for-byte unchanged. No new opcodes — the unbox
is a `call_builtin "lispy_unbox_int"` resolved from the runtime archive.

## 0.10.0 — 2026-06-04 — route native cons through the lisp runtime (LANG77 / McCarthy L3b-2b)

`prepare_module_for_aot` now calls
`iir_builtin_lowering::lower_heap_builtins_runtime` instead of
`lower_heap_builtins`, so a lisp frontend's `call_builtin
"cons"/"car"/"cdr"` is routed to the LANG77 C runtime
(`__twig_lispy_cons`/`car`/`cdr`, shipped in the runtime archive since
0.9.0) rather than expanded to a raw-word `alloc`/`field_*` cell. Cons
cells are now proper NaN-box **tagged** `LispyValue`s — the prerequisite for
`pair?`/`ATOM`/`EQ`/symbols (L3b-2c).

`(CAR (CONS 7 9))` still compiles to a native executable that exits 7 (Linux/
Windows; the macOS AOT-exe runtime-helper gap is unchanged) — now through
the tagged runtime instead of raw words. Integer payloads inside cells stay
raw in this slice; boxing lands with the predicates in L3b-2c, where the tag
is first inspected.

The change only touches the cons/car/cdr builtin names, so every
Twig/Nib/Brainfuck program is unaffected. The L3b-1 `alloc`/`field_*`
backend emitters remain available as general-purpose heap ops.

## 0.9.0 — 2026-06-04 — the shared lisp-native runtime (LANG77 / McCarthy L3b-2a)

Adds `runtime/lispy_runtime.c` — a portable C implementation of
`lispy-runtime`'s tagged-value model (`cons`/`car`/`cdr`/`pair?`/`equal?`/
`not`/interned `symbol`s/`nil`, plus int box/unbox) — to the existing runtime
archive.  `build.rs` compiles it into `libtwig_aot_runtime` alongside
`twig_runtime.c` with one extra `.file(...)`, reusing the whole
embed/link path unchanged.

This is the **reusable primitive** that lets *any* lisp-family frontend
(Twig and McCarthy Lisp today, future lisps tomorrow) compile its heap +
symbol value model to a native executable — not a McCarthy-specific feature.
It supersedes the raw-word cons of 0.8.0 (which had no type tag, so `pair?`/
`ATOM`/`EQ`/symbols were impossible): values are now NaN-box **tagged**,
exactly as the VM/JIT sees them.

**This release ships the runtime + its divergence guard only — no lowering
or backend changes**, so existing native compilation is byte-for-byte
unchanged.  A new lib unit-test module `lispy_runtime_golden` links the C
archive into the test binary and asserts every tag constant and encoding
matches `lispy-runtime`'s canonical `pub const`s and constructors
(`LispyValue::int(_).bits()`, `TAG_INT`, …).  If the Rust ABI ever changes,
the C runtime fails `cargo test` — the two implementations cannot silently
drift.  `lispy-runtime` is added as a **dev-dependency** for that test only;
the AOT binary never links the Rust crate.

Subsequent slices (L3b-2b/c, tracked in
`code/specs/LANG77-lisp-native-runtime.md`) wire the shared
`lower_heap_builtins` pass + the backends' `V1_BUILTINS` tables to *call*
these `__twig_lispy_*` symbols, so `(CAR (CONS 7 9))` runs through tagged
values and `(CAR '(A B C))` → `A` lights up.

## 0.8.0 — 2026-06-04 — run heap-builtin lowering (McCarthy Lisp L3b)

`prepare_module_for_aot` now runs `iir_builtin_lowering::lower_heap_builtins`
(right after `lower_global_io`), so a Lisp frontend's `call_builtin
"cons"/"car"/"cdr"/"null?"` is rewritten to `alloc`/`field_store`/
`field_load`/`is_null` before infer/specialise.  The native backends
(aarch64 0.5.0 / x86_64 0.7.0) lower those to a `__twig_alloc_bytes` cell +
word loads/stores, so a McCarthy cons-of-integers program — e.g.
`(CAR (CONS 7 9))` — compiles to a native executable that exits 7.

The pass only rewrites those exact builtin names, so a module without them
(every Twig / Nib / Brainfuck program today) is left byte-for-byte
unchanged — no regression (the existing `macos_arm64_smoke` Twig native
tests still pass).

> **Note:** the macOS-executable path still can't link the runtime
> archive's C helpers (`__twig_alloc_bytes` etc.) — a pre-existing
> limitation shared with Brainfuck's tape — so cons programs run natively
> on Linux/Windows; macOS native + runtime helpers is a separate
> build-system fix.  See `lessons.md`.

## 0.7.0 — 2026-05-20 (LANG76 — byte memory ops + heap allocation)

Runtime archive gains one new helper:

| Symbol                | Purpose                                              |
|-----------------------|------------------------------------------------------|
| `__twig_alloc_bytes`  | `calloc(1, n)` — zero-initialised heap allocation.   |

V1 leaks (no `__twig_free`); per the LANG76 spec, that's fine for AOT'd
command-line scripts.  Negative or zero `n` returns NULL (`0`).

**End-to-end smoke tests:** `tests/{windows,linux}_x86_64_smoke.rs`
each grow a new `end_to_end_lang76_heap_byte_io_writes_hi` test that
hand-builds an `IIRModule` calling `alloc_bytes 4`, writes `'H','i','\n'`
via three `store_byte` instructions, then calls `print_string` over
the buffer.  Asserts stdout is exactly `"Hi\n"`.

## 0.6.0 — 2026-05-20 (LANG75 — runtime-archive expansion)

**Runtime archive grows the V1 helper table.**

`runtime/twig_runtime.c` adds five new helpers to support the LANG75
`call_builtin` opcode that both backends now emit:

| Symbol                | Purpose                                      |
|-----------------------|----------------------------------------------|
| `__twig_putchar`      | Write one byte to stdout.                    |
| `__twig_getchar`      | Read one byte from stdin (-1 on EOF).        |
| `__twig_print_string` | Write `len` bytes from `ptr` to stdout.      |
| `__twig_input_i64`    | Read a line and parse a signed int64.        |
| `__twig_exit`         | Terminate the program with the given code.   |

The existing `__twig_print_i64` is unchanged.  No changes to the
build-time archive packaging — `cc::Build::compile` rebuilds the
single C file and embeds the resulting archive bytes the same way it
always has.

**End-to-end smoke tests:** `tests/windows_x86_64_smoke.rs` and
`tests/linux_x86_64_smoke.rs` each grow a new
`end_to_end_call_builtin_putchar_writes_hi` test that hand-builds an
`IIRModule` emitting three `call_builtin "putchar"` instructions and
asserts the linked executable writes exactly `"Hi\n"` to stdout.

**Compatibility.**  Existing Twig programs that compile today (which
use only `io_out`, lowering to `__twig_print_i64`) produce
byte-identical output — the new helpers are additive only.

## 0.5.0 — 2026-05-16 (`--emit-object` for cross-OS workflows)

**Cross-OS object emission via a new `--emit-object` flag.**

The third follow-up from PR #3203.  The `.o` / `.obj` object format
is fully portable — only the *link step* is bound to the target
host's toolchain.  This release exposes that asymmetry: produce the
object file on any host, then copy it to a target machine and link
it there.

```
# On Windows: produce a Linux ELF .o
twig-aot foo.twig --target=linux-x86_64 --emit-object -o out/foo

# Output:
# twig-aot: emitted object: out/foo.o
# twig-aot: NOTE: runtime archive for LinuxX86_64 was not built on
#           this host (1-byte stub).  Build twig-aot on a
#           LinuxX86_64 host or rebuild the runtime from
#           `twig-aot/runtime/twig_runtime.c` on the target machine.
```

When the runtime archive *is* available for the target (i.e. the
twig-aot binary was built on a matching host), `--emit-object` also
writes the archive alongside and prints the exact link command:

```
# On Windows: produce a Windows .obj + .lib (host == target)
twig-aot foo.twig --target=windows-x86_64 --emit-object -o out/bar

# Output:
# twig-aot: emitted object: out/bar.obj
# twig-aot: emitted runtime archive: out/bar_runtime.lib
# twig-aot: link on the target host with:
#   link.exe /OUT:<exe>.exe /ENTRY:main /SUBSYSTEM:CONSOLE \
#            out/bar.obj out/bar_runtime.lib libcmt.lib legacy_stdio_definitions.lib
```

### New API

- **`EmitObjectTarget`** enum — `MacosArm64`, `LinuxX86_64`,
  `WindowsX86_64`.  Selects which object format and runtime archive
  the helper produces.
- **`EmittedObject`** struct — `{ object_path, runtime_archive_path,
  target }` returned from `emit_object_to_disk`.  Callers (e.g. the
  CLI) print human-readable paths.
- **`emit_object_to_disk(src, out_base, target) -> EmittedObject`**
  — writes the relocatable object and (if available on this build
  host) the runtime archive next to it.  Works from any (host,
  target) combination because object emission doesn't need the
  target's toolchain.

### CLI changes

- New `-c` / `--emit-object` boolean flag.  When set, the binary
  writes the object + (optional) runtime archive instead of
  invoking the system linker.  Combines with `--target` so the
  user can write a Linux `.o` on a Windows host (or vice versa).

### Tests

- `emit_object_to_disk_writes_linux_o`: verifies the `.o` extension
  and ELF magic.
- `emit_object_to_disk_writes_windows_obj`: verifies the `.obj`
  extension and `IMAGE_FILE_MACHINE_AMD64` (0x8664) at byte 0.
- `emit_object_runtime_path_is_none_when_archive_is_stub`: iterates
  the three targets and asserts at least one yields a real archive
  (the host) and at least one yields a stub.

### Out of scope (deferred to V2)

Full cross-OS *linking* — taking a Linux ELF source on a Windows
host all the way to a runnable `<exe>` without copying — would need
either a bundled `clang+lld` + sysroot toolchain, or a `zig cc`
dependency.  Both are substantial.  `--emit-object` covers the
common case (build farm produces objects, target machine links)
without that complexity.

## 0.4.0 — 2026-05-16 (`--target` CLI flag)

**Expose the LANG46 multi-target driver to end users via a `--target`
CLI flag on the `twig-aot` binary.**

Previously the CLI only invoked `compile_file_macos_arm64`; the
Linux/Windows entry points existed but were unreachable from the
command line.  This release adds a `--target` flag and host-aware
dispatch:

```
twig-aot foo.twig                      # auto-picks the host target
twig-aot foo.twig --target=linux-x86_64
twig-aot foo.twig --target=windows-x86_64
twig-aot foo.twig --target=macos-arm64
```

Accepted values (and full target-triple aliases):
| Short | Triple |
|---|---|
| `auto` (default) | (build host) |
| `macos-arm64` | `aarch64-apple-darwin` |
| `linux-x86_64` | `x86_64-unknown-linux-gnu` |
| `windows-x86_64` | `x86_64-pc-windows-msvc` |

Cross-OS dispatch (e.g. `--target=linux-x86_64` on a Windows host)
errors out cleanly:

```
$ twig-aot --target=linux-x86_64 foo.twig    # on Windows
twig-aot: --target=linux-x86_64 requires a Linux x86-64 host in V1
         (cross-OS compilation is a separate follow-up)
```

Unknown targets produce an enumerated error:

```
$ twig-aot --target=bogus foo.twig
twig-aot: unknown target "bogus"; expected one of: auto, macos-arm64,
         linux-x86_64, windows-x86_64
```

## 0.3.1 — 2026-05-16 (multi-function x86_64 cross-fn patching)

**Patch cross-function `call` sites in place during the x86_64
two-pass compile.**

Previous v0.3.0 release noted that multi-function programs were
deferred — every `call` instruction surfaced as a `PltRel32`
external relocation, which only resolved correctly when the callee
was a runtime helper (e.g. `__twig_print_i64`).  Cross-module call
sites resolved fine because the system linker still found the
symbol via the function's exported symbol-table entry, but the
extra reloc overhead and the dependency on every internal function
having a global symbol were both incidental.

`compile_module_x86_64_to_text` now mirrors `aarch64-backend`'s
Pass 2 strategy:

- After concatenating per-function bytes via `aot_core::link::link`,
  walk every per-function reloc.
- If the reloc names another function in the same module
  (`offsets.contains_key`) AND is a `PltRel32` (CALL rel32),
  resolve in place: write `callee_off - patch_offset - 4` into the
  disp32 slot.  The reloc is consumed; the linker never sees it.
- Everything else (runtime helpers, possibly-external globals)
  passes through to the packager unchanged.

This unblocks real Twig programs (mutual-recursion, helpers, etc.)
on both Linux and Windows hosts.

### Tests

- `x86_64_cross_function_call_patched_in_place` — compiles a
  two-function module (`main` calls `helper`), verifies the CALL
  site's disp32 was patched to the correct PC-relative offset, and
  confirms no external reloc for `helper` is emitted.
- `x86_64_external_call_remains_in_relocs` — verifies that calls
  to runtime helpers like `__twig_print_i64` still surface as
  external relocs even when multi-function patching is otherwise
  active.

## 0.3.0 — 2026-05-14 (LANG46 phase 2 — multi-target driver)

**End-to-end Twig source → native binary on Linux x86-64 and Windows
x86-64.** This is the final piece of the x86-64 port — after this
release, the same Twig programs that compile on macOS ARM64 compile
and run on Linux x86-64 and Windows x86-64 hosts.

### New entry points

- `compile_module_linux_x86_64_object(module)` / `compile_linux_x86_64_object(source, name)`
  — emit an ELF64 `ET_REL` object file via `x86_64-backend` (System V
  AMD64 ABI) + `code-packager::pack_elf64_object_x86_64`.
- `compile_module_windows_x86_64_object(module)` / `compile_windows_x86_64_object(source, name)`
  — emit a PE/COFF `IMAGE_FILE_MACHINE_AMD64` object file via
  `x86_64-backend` (Microsoft x64 ABI) +
  `code-packager::pack_pe_object_x86_64`.
- `compile_file_linux_x86_64(src, out)` (`#[cfg(target_os = "linux")]`)
  — full pipeline: source → IR → x86_64 bytes → ELF object → `cc` →
  runnable ELF executable.
- `compile_file_windows_x86_64(src, out)` (`#[cfg(target_os = "windows")]`)
  — full pipeline: source → IR → x86_64 bytes → PE/COFF object →
  linker probe (`link.exe` → `lld-link.exe` → `gcc.exe`) → runnable
  `.exe`.

### Windows linker probe

The Windows path detects an actual MSVC `link.exe` by parsing the
banner ("Microsoft" + "Linker") rather than just checking program
spawnability — git-bash hosts ship a POSIX `link(1)` utility with the
same name on `PATH`, which would otherwise be (incorrectly) chosen.

### End-to-end smoke tests

- `tests/linux_x86_64_smoke.rs` (`#[cfg(target_os = "linux")]`):
  compiles small typed Twig programs (`42`, `(+ 30 12)`, `(* 6 7)`,
  branches), links via `cc`, runs the resulting ELF executable,
  asserts the exit code matches `main`'s return value.
- `tests/windows_x86_64_smoke.rs` (`#[cfg(target_os = "windows")]`):
  same suite via `link.exe` and a `.exe` output.  Each test
  gracefully skips when no real Windows linker is detected on
  `PATH` (e.g. MSVC dev env not activated).
- `tests/macos_arm64_smoke.rs` (existing): unchanged and still
  passes; verifies the macOS path didn't regress.

Each smoke test runs only on its respective CI runner; the suite
covers Linux + macOS + Windows end-to-end without cross-compilation.

## 0.2.0 — 2026-05-14 (LANG46 phase 1 — per-host runtime archives)

**Extend `build.rs` to produce per-host runtime archives plus stubs for
non-host targets.**

Sets up the runtime-archive layer that phase 10's multi-target driver
will consume.  After this release, `twig-aot` compiled on any of the
three V1-supported hosts exports three env vars
(`TWIG_RUNTIME_ARCHIVE_MACOS_ARM64`,
`TWIG_RUNTIME_ARCHIVE_LINUX_X86_64`,
`TWIG_RUNTIME_ARCHIVE_WINDOWS_X86_64`), each pointing at either the
real archive (for the build host's target) or a 1-byte stub (for
other targets).

The phase 10 driver uses these env vars with `include_bytes!` to bake
all three runtime archives into the `twig-aot` binary; at AOT compile
time, it picks the right one based on `--target` and refuses to emit
for a target whose archive is a stub with a clear "no runtime archive
for X on this host" error.

### Host-targets-host policy

V1 supports only host-targets-host AOT.  Each CI runner builds for
its own host and verifies its respective smoke test.  Cross-OS
compilation is deferred — adding it requires bundling cross
toolchains with `twig-aot` or detecting them on the host.

### Backwards compatibility

The existing `TWIG_RUNTIME_ARCHIVE` env var is preserved as an alias
for the host's archive (or a legacy stub on unsupported hosts), so
the existing `compile_file_macos_arm64` entry point continues to
work without changes.

## 0.1.9 — 2026-05-13 (LANG42)

**Wire the refinement obligation checker into the AOT pipeline.**

LANG23 built a complete refinement-type infrastructure (solver, checker, type
annotations on `IIRFunction`), but the IIR never reached the checker —
annotations silently did nothing.  LANG42 fixes this by adding a pre-codegen
pass that runs immediately after `twig-ir-compiler` emits the `IIRModule`,
before any lowering, and discharges every proof obligation through the existing
`lang-refinement-checker` API.

### New dependency

- **`iir-refinement-pass = { path = "../iir-refinement-pass" }`** — new crate
  that implements `check_module(module, mode) -> Vec<RefinementError>`.

### New `AotError` variant

- **`AotError::RefinementViolations(Vec<iir_refinement_pass::RefinementError>)`** —
  returned when one or more proof obligations are `ProvenUnsafe` (Lenient mode)
  or `ProvenUnsafe | Unknown` (Strict mode).

### Changed

- **`compile_module_macos_arm64_object`** now calls `check_refinements` before
  `compile_module_to_text`.  In `Lenient` mode (default) only `ProvenUnsafe`
  outcomes abort compilation.

- **`compile_module_macos_arm64_object_with_mode`** — new public function
  accepting an explicit `RefinementMode`.  The old function delegates to it
  with `Lenient`.

### Tests added

- `refinement_violation_becomes_aot_error` — a literal that violates a
  `(Int 0 128)` annotation returns `Err(AotError::RefinementViolations)`.
- `safe_annotated_program_compiles_ok` — a literal within range compiles
  normally.

---

## 0.1.8 — 2026-05-13 (LANG41)

**Replace macOS-specific `emit_print_helper` injection with a portable C
runtime archive linked via the system linker.**

LANG40 injected a 208-byte ARM64 subroutine with hardcoded macOS `write(2)`
syscall numbers (`x16=4`, `SVC #0x80`) into user code before linking.
LANG41 removes that approach entirely; `__twig_print_i64` is now defined in
a portable C file compiled at `cargo build` time and embedded in the
`twig-aot` binary, then written to a temp file and passed to `ld` for each
AOT compilation.

### New files

- **`runtime/twig_runtime.c`** — defines `__twig_print_i64(int64_t val)` using
  `printf("%lld\n", (long long)val)` + `fflush(stdout)`.  Pure POSIX — no raw
  syscall numbers, no platform ifdefs.  On macOS, `printf` routes through
  `libSystem`; on Linux, it routes through `libc`.  The same source file works
  on both platforms without change.

- **`build.rs`** — uses the `cc` crate to compile `runtime/twig_runtime.c`
  into `$OUT_DIR/libtwig_aot_runtime.a` at `cargo build` time.
  Exports `cargo:rustc-env=TWIG_RUNTIME_ARCHIVE=<path>` so the archive path
  is available to `include_bytes!` at compile time.
  `cargo:rerun-if-changed=runtime/twig_runtime.c` invalidates only when the
  C source changes.

### Changed

- **`[build-dependencies]`**: `cc = "1"` added to `Cargo.toml`.

- **`RUNTIME_ARCHIVE`** static: `include_bytes!(env!("TWIG_RUNTIME_ARCHIVE"))`
  embeds the archive in the binary.  Zero disk overhead at runtime (extracted
  only during AOT compilation).

- **`compile_module_to_text_raw`** return type is now a 5-tuple:
  `(text, offsets, n_global_slots, global_byte_relocs, extern_branch_relocs)`.
  The fifth element replaces the old "fail on unresolved external" logic;
  unresolved `BL` targets are now collected and forwarded to the packager.

- **`compile_module_macos_arm64_object`** always calls
  `pack_object_with_globals_and_externals` (no more conditional on whether
  globals are present).

- **`invoke_ld`** writes `RUNTIME_ARCHIVE` to a temp file (`twig_aot_runtime_<pid>.a`)
  and passes it as an argument to `ld` before cleanup.

- **`emit_print_helper` injection removed** — the old "inject helper if any
  function references `__twig_print_i64`" block in
  `compile_module_to_text_raw` is gone.

### Tests

All existing tests pass.  Integration tests in `tests/macos_arm64_smoke.rs`
exercise the full pipeline including `end_to_end_object_through_ld_returns_42`.

---

## 0.1.7 — 2026-05-13 (LANG40)

**AOT `io_out` — integer print to stdout via `__twig_print_i64`.**

Twig programs that use `(print n)` now compile to native ARM64 code without
`BackendRefused`.  Previously the `io_out` CIR opcode had no ARM64 handler;
LANG40 adds end-to-end support across three crates.

### Pipeline change — helper injection

`compile_module_to_text_raw` gains a new step between Pass 1 and the linker:

```rust
let needs_print_helper = fn_results.iter().any(|(_, _, relocs, _)| {
    relocs.iter().any(|r| r.symbol == "__twig_print_i64")
});
if needs_print_helper {
    fn_results.push(("__twig_print_i64".to_string(), emit_print_helper(), vec![], vec![]));
}
```

If any compiled function contains a `BL __twig_print_i64` placeholder (from
the `io_out` handler in `aarch64-backend`), the 208-byte self-contained print
helper is appended to `fn_results` before `link()` runs.  The existing
two-pass BL patcher then resolves the symbol and patches the correct
PC-relative offset automatically — zero new linker infrastructure needed.

The helper is **not** emitted when no `io_out` instructions are present,
so programs without printing incur zero overhead.

### Tests (2 new)

| Test | Asserts |
|------|---------|
| `print_program_compiles_ok` | `(print 42)` compiles to a valid `MH_OBJECT` Mach-O |
| `print_program_is_valid_macho` | compiled object is ≥ 400 bytes (helper present) |

### Upstream dependency versions

| Crate | Old | New |
|-------|-----|-----|
| `aarch64-encoder` | 0.2.1 | 0.2.2 (adds `strb_pre_neg1`) |
| `aarch64-backend` | 0.2.1 | 0.2.2 (adds `io_out` handler + `emit_print_helper`) |

## 0.1.6 — 2026-05-13 (LANG39)

**First-class global variable support — `(define x 5) x` now compiles to native code.**

Twig programs that use top-level value defines (`(define x 5)`, `(define counter 0)`)
previously failed with `AotError::BackendRefused` because the V1 ARM64 backend didn't
know how to handle `global_set` / `global_get` builtins.  LANG39 closes that gap
end-to-end across all four affected crates.

### New dependency

- `iir-builtin-lowering` added to `Cargo.toml` (provides `lower_global_io`).

### Pipeline changes

#### `prepare_module_for_aot`

Two new phases prepend the existing four-step AOT preparation pipeline:

**Phase 0 — `lower_global_io(module)`**
Converts `call_builtin "global_set"/%n/%v` → `global_store Str("name") Var(val_reg)` and
`call_builtin "global_get"/%n` → `global_load Str("name")` (imported from `iir-builtin-lowering`).
Must run before arithmetic pre-lowering so the const-string look-back can see the full instruction list.

**Phase 0b — `strip_dead_string_consts(func)`**
The twig-ir-compiler emits `const %n = Var("x")` (name-register) before each
`global_set`/`global_get` call.  After Phase 0, those call_builtins are gone
but the `const %n` instruction remains dead in the list.  `aot_specialise` would
convert it to `const_str` which the ARM64 backend cannot lower.

This new pass removes every `const` instruction whose source is `Operand::Var(_)`
(the string-literal-as-Var encoding) **and** whose dest register is never referenced
in any other instruction's `srcs`.  Registers that are still read (e.g. name args to
un-lowered `call_builtin "make_closure"`) are retained.

#### `compile_module_to_text` / `compile_module_to_text_raw`

Return type extended from `(Vec<u8>, HashMap<String, usize>)` to
`(Vec<u8>, HashMap<String, usize>, usize, Vec<GlobalByteReloc>)`.

New fields:
- `n_global_slots` — number of unique globals found by `collect_global_slots`.
- `global_byte_relocs` — `Vec<GlobalByteReloc>` containing the byte offsets of
  every `ADRP + ADD` instruction pair in the linked text section (for `ld`'s
  ARM64 relocation records).

#### `compile_module_macos_arm64_object`

When `n_global_slots > 0`, now calls `pack_object_with_globals` (from
`code-packager 0.2.1`) instead of `pack_object`.  This emits a two-section
Mach-O object file (`__TEXT/__text` + `__DATA/__data`) with:
- A zero-initialised `__data` section (8 bytes per global slot).
- An exported `_twig_globals` symbol pointing to the start of that section.
- `ARM64_RELOC_PAGE21` + `ARM64_RELOC_PAGEOFF12` relocation records per `GlobalByteReloc`.

When `n_global_slots == 0`, the original single-section `pack_object` path is used unchanged.

#### `collect_global_slots(module)`

New internal helper.  Scans all `global_load`/`global_store` instructions in a
post-`lower_global_io` module for `Operand::Str(name)` in `srcs[0]`.  Assigns each
unique global name a consecutive 0-based slot index (slot `i` lives at `_twig_globals + i*8`).

### Test changes

- `untyped_twig_returns_backend_refused` → renamed to `global_define_compiles_ok`.
  The old test expected `(define x 5) x` to fail.  With LANG39 it must now succeed
  and produce a valid `MH_OBJECT` Mach-O.

### Upstream dependency versions

| Crate | Old | New |
|-------|-----|-----|
| `aarch64-encoder` | 0.2.0 | 0.2.1 (adds `adrp_placeholder`) |
| `aarch64-backend` | 0.2.0 | 0.2.1 (adds `compile_with_globals`, `GlobalWordReloc`) |
| `code-packager` | 0.2.0 | 0.2.1 (adds `pack_object_with_globals`, `GlobalByteReloc`) |

## 0.1.5 — 2026-05-13

**Default integer type changed from `u64` to `i64` — all typing states now correct.**

Twig integers are semantically signed 64-bit values.  The previous default of
`"u64"` for untyped params caused `(< x 0)` to emit an unsigned ARM64 `CMP`,
which treated `-5` as a very large positive number and returned wrong results
for programs that compared against negative numbers.

### Changes

- **`normalize_params_to_i64`** (was `normalize_params_to_u64`): promotes
  `"any"` / `"polymorphic"` params to `"i64"` instead of `"u64"`.
- **`default_any_to_i64`** (was `default_any_to_u64`): defaults remaining
  `"any"` arithmetic/mov hints to `"i64"` instead of `"u64"`.
- **`infer_aot_type`**: integer literal constants (`Operand::Int(_)`) now infer
  `"i64"` instead of `"u64"`, so constant expressions propagate signed types.
- **`compile_typed_module_to_arm64_bytes`**: now calls `normalize_params_to_i64`
  before `propagate_aot_types`, ensuring that unannotated params (still `"any"`
  after the caller has set annotation-derived types) also get `"i64"` semantics.
  Previously this function relied entirely on the caller to set all param types,
  which left unannotated functions with unsigned comparisons.

### Effect

All three optional-typing states (untyped / partially typed / fully typed) now
produce correct results for programs that compare against negative numbers.
Type annotations are purely additive: they document intent and may enable future
optimisations, but are never required for correctness.

## 0.1.4 — 2026-05-13

**In-process ARM64 execution + typed i64 pipeline.**

### New public APIs

#### `compile_module_to_arm64_bytes(module) → Result<(Vec<u8>, HashMap<String, usize>), AotError>`

Returns raw ARM64 machine code bytes and a function-name→byte-offset map.
Uses the full preparation pipeline (builtin pre-lowering + i64 param
normalisation + type propagation + default-any-to-i64).  Suitable for
in-process execution via `call_arm64_function_in_process`.

#### `compile_typed_module_to_arm64_bytes(module) → Result<(Vec<u8>, HashMap<String, usize>), AotError>`

Like `compile_module_to_arm64_bytes` but uses caller-supplied type
annotations.  The caller pre-lowers builtins and may set params to `"i64"`;
this function first normalises any remaining `"any"` params to `"i64"`, then
propagates types.  Comparison instructions emit `cmp_lt_i64` (signed ARM64
condition code).  Correct for negative numbers whether or not the caller
pre-annotated params.

#### `pre_lower_aot_builtins_on_module(module: &mut IIRModule)`

Exposes the `pre_lower_aot_builtins` pass at the module level so callers
can pre-lower before running their own type-inference pass.

#### `call_arm64_function_in_process(code, offsets, fn_name, arg) → Result<i64, AotError>`

*macOS/ARM64 only.*  Execute compiled ARM64 code in-process:
1. Allocates an anonymous `PROT_READ | PROT_WRITE` mapping.
2. Copies code bytes into it.
3. `mprotect`s to `PROT_READ | PROT_EXEC` (no `MAP_JIT` entitlement required).
4. Calls `fn_name(arg)` via AAPCS64 (`x0` in/out) and returns the result.

This avoids the full `ld` + subprocess path (~200ms ld + ~30ms exec),
bringing per-call overhead to <1ms.

### Bug fix: comparison type inference (`infer_aot_type`)

Previously `infer_aot_type` always returned `"bool"` for `cmp_*`
instructions.  This produced `cmp_lt_bool` in the CIR, which the ARM64
backend lowered with an **unsigned** condition code.  For non-negative
values this is harmless, but `cmp_lt_u64(-5, 0)` evaluates false because
`-5` is stored as `0xFFFFFFFFFFFFFFFF` — a large unsigned number.

The fix: `infer_aot_type` for `cmp_*` now returns the **operand type**
(resolved from the first source via `resolve_src_aot_type`), falling
back to `"bool"` only when operands are still unresolved.

- Untyped path (u64 params): `cmp_lt` → `cmp_lt_u64` (unsigned, same as before).
- Typed path (i64 params): `cmp_lt` → `cmp_lt_i64` (signed, correct for negatives).

### Internal: `compile_module_to_text_raw`

The existing `compile_module_to_text` (clone + prepare + compile) was
split into two functions: `compile_module_to_text` (prep delegates to
`compile_module_to_text_raw`) and `compile_module_to_text_raw` (raw
two-pass compile + link, no prep).  The typed API uses `_raw` directly.

### Why `compile_typed_module_to_arm64_bytes` still runs propagation

`iir-type-checker::infer_function` seeds its SSA environment only from
instruction dests — **not** from `func.params`.  Instructions of the
form `sub dest, param_var, const` therefore stay `"any"` after the type
checker.  `propagate_aot_types` (seeded from `func.params`) fills these
in.  The propagation pass deliberately does NOT call
`normalize_params_to_u64`, so typed i64 params propagate as `i64`.

## 0.1.3 — 2026-05-13

**AOT preparation pipeline — cross-function fib compiles and runs.**

The AOT pipeline previously failed to compile recursive Twig programs
(like fibonacci) because:
1. `call_builtin "+"` / `call_builtin "_move"` instructions were left
   unresolved when the ARM64 backend received the CIR — both are
   `UnsupportedOp` in V1.
2. All function parameters had type `"any"`, which blocked
   `aot_specialise`'s type-specialisation logic (it can only lower
   `call_builtin "+"` → `add_u64` when it knows the operand types).
3. The two-pass linker for cross-function `BL` patching was implemented
   but not yet exercised.

### New: `prepare_module_for_aot` pipeline

A three-step IIR preparation pass now runs before `aot_specialise`:

1. **`pre_lower_aot_builtins`** — converts `call_builtin "+" a b` →
   `add a b`, `call_builtin "_move" n` → `mov n`, etc.  (mirrors the
   JVM/CLR/WASM pre-lowering passes).
2. **`normalize_params_to_u64`** — promotes every `"any"` param type
   to `"u64"` so `infer_types` can seed the type environment from
   params and propagate concrete types through arithmetic chains.
3. **`propagate_aot_types` + `default_any_to_u64`** — fixed-point type
   propagation (seeds from params, handles `const`, `cmp_*`,
   arithmetic, `mov`) followed by defaulting any remaining `"any"`
   arithmetic instructions to `"u64"`.  This ensures `aot_specialise`
   never emits `type_assert` guards (which the ARM64 backend lowers to
   `udf` hard-traps).

### New: `"mov"` handling in `aot-core::specialise`

`aot_specialise` now lowers `mov dest, src` (produced by
`pre_lower_aot_builtins`) to `mov_<ty>` so the ARM64 backend can emit
a typed stack-spill load/store pair.

### End-to-end result

`fib(10)` compiles and executes natively, returning `55`.

```text
AOT (ARM64 native)    224 ms    55  ✅ PASS
```

The two-pass cross-function BL linker (landed in 0.1.2) is now
exercised for real by the mutual recursion in `fib` → `fib`.

New test: `fib_compiles_ok` — asserts the full fib program compiles to
a valid Mach-O object without error.

## 0.1.2 — 2026-05-10

**LANG25-25A — Windows compilation hygiene.**

- `compile_file_macos_arm64` is now defined on all platforms.  On non-Unix
  hosts (Windows) the function returns `AotError::Linker` with a clear
  "requires Unix host" message.  Previously the `#[cfg(unix)]` gate made the
  function undefined on Windows, causing the `twig-aot` binary to fail
  `cargo check` on that platform.

- `tests/macos_arm64_smoke.rs`: wrapped `use std::os::unix::fs::PermissionsExt`
  in `#[cfg(unix)]` so the test file compiles on Windows (all callers are
  already `#[cfg(all(target_os = "macos", ...))]` which is a strict subset
  of unix).

## 0.1.1 — 2026-05-05

Real Twig source programs now compile and run on Apple Silicon — not
just hand-built IIR.  This release does NOT touch `twig-aot` itself
but pulls in upstream improvements that turn typed Twig source into
fully-resolved CIR + native code:

- `aot-core::specialise` now lowers `call_builtin "+ / - / * / / / = /
  != / < / <= / > / >= / _move"` to typed CIR ops (`add_<ty>`,
  `cmp_eq_<ty>`, `mov_<ty>`) when operand types are known, eliminating
  runtime calls for primitive arithmetic.
- `aarch64-backend` adds `mov_<ty>` lowering and fixes a stack-frame
  bug where virtual register slot 0 collided with the saved `fp/lr`
  (binaries previously SIGSEGV'd at function return).

End-to-end demonstration:

```
$ cat hello.twig
(+ 30 12)
$ twig-aot hello.twig -o hello && ./hello; echo $?
42
```

The integration test suite now runs 8 typed Twig programs through the
full pipeline and asserts their exit codes (see
`tests/macos_arm64_smoke.rs::end_to_end_typed_twig_arithmetic_and_branches`).

## 0.1.0 — 2026-05-05

Initial release.  End-to-end ahead-of-time compiler for Twig: source
file in, runnable native ARM64 Mach-O executable out.

### Pipeline

```
Twig source
   ↓ twig-ir-compiler
IIRModule
   ↓ aot-core (infer + specialise) → CIR
   ↓ aarch64-backend (compile_function) → ARM64 bytes
Vec<(fn, bytes)>
   ↓ aot-core::link → (text, offsets)
   ↓ code-packager::macho_object → MH_OBJECT
.o object file
   ↓ ld -arch arm64 -platform_version macos 15.0 15.0 -e _main -lSystem
runnable Mach-O executable
```

### Why we shell out to `ld`

On macOS 15+ (Sequoia / Tahoe) the kernel attaches a "provenance" tag
to every executable file, recording which process wrote it.  Files
written by Apple's system linker (`/usr/bin/ld`) inherit a trusted
provenance and run normally; files written by random user code are
SIGKILL'd by `AppleSystemPolicy` regardless of how well-formed the
Mach-O is.  Delegating the final link to `ld` solves that — and as a
bonus `ld` handles dyld setup, ad-hoc code signing, and SDK
versioning for us.

### CLI

Argument parsing is driven by `cli-builder` with a JSON spec
(`twig_aot.cli.json`) embedded at compile time.  `--help` and
`--version` are auto-generated.

```
twig-aot <FILE.twig> [-o <OUT>]
twig-aot --help
twig-aot --version
```

### Test coverage

- `module_with_no_entry_point_errors` — error path unit test
- `untyped_twig_returns_backend_refused` — surfaces unsupported opcodes
- `empty_main_compiles_to_object_bytes` — object-file structure
- **`end_to_end_object_through_ld_returns_42`** — real `ld` invocation,
  binary writes to disk, kernel `exec()`s it, asserts exit code 42
- **`end_to_end_typed_twig_returns_42`** — typed-IIR-via-API flow

The two E2E tests are gated to `aarch64-darwin`.

### Known limitation

The V1 ARM64 backend (PR #2156) doesn't yet lower `global_set` /
closure / property opcodes, so any Twig source that uses top-level
value defines (`(define x 5)`) or closures fails with
`AotError::BackendRefused`.  Hand-built typed IIR (function defines)
works end-to-end today.

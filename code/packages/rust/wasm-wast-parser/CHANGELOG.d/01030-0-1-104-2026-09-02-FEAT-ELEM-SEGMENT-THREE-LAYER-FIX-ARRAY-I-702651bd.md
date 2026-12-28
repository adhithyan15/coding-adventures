## 0.1.104 — 2026-09-02 — feat: elem-segment three-layer fix + `array.init_elem`/`array.new_elem` -- W38 slices 4/5, GC array bulk ops

Slices 4/5 of `code/specs/W38-wasm-gc-array-bulk-ops.md`'s six-slice plan
-- the riskiest, isolated elem-segment data-model fix (Correction 2),
plus the two ELEMENT-segment-sourced bulk-ops instructions it exists to
unblock.

**Layer 1 (`build_elem`'s reftype-tag recognition, generalized)**: both
of `build_elem`'s own "is this a reftype tag" call sites (`is_passive`
detection, and the `use_exprs` disambiguation) now share one helper,
`elem_reftype_tag`, which accepts ANY successfully-parsed, non-numeric
`ValueType` via the existing `parse_value_type` -- not just the bare
`funcref`/`externref` atoms it recognized before. Real corpus fix: an
`(elem $e1 arrayref (item ...) ...)` segment (`array_init_elem.wast`/
`array_new_elem.wast`) used to be misdetected as ACTIVE by `is_passive`
(`"arrayref"` matched none of the old three atoms), then tried to parse
the bare `arrayref` atom itself as an offset expression -- a confusing,
wrong-layer parse error, caught by direct re-probing before landing this
fix, not assumed from the spec's own prose alone.

**Layer 2 (`resolve_elem_expr_entry`, rewritten)**: contract changed from
"parse `(ref.func ...)` or `(ref.null ...)`, return `Option<u32>`, reject
everything else" to "parse ANY constant instruction sequence legal in an
elem-segment item -- `(item instr*)` or a bare single folded instruction,
identical `encode_instr_list` machinery every other constant expression
in this crate already uses -- return `(fast_path_func_idx, raw_bytes)`."
No opcode-level allowlist is enforced here (matching a global's own
`init_expr` parsing); illegal-in-a-constant-expression instructions are
only rejected later, at evaluation time, by `wasm-execution::
evaluate_const_expr_gc`'s own existing check.

**Layer 3 (`Element::item_exprs`/`declared_type`, populated for real)**:
every element segment this crate builds (`build_elem`'s two branches AND
the `(table funcref (elem ...))` inline shorthand) now populates
`item_exprs` with real per-item constant-expression bytes -- a plain
funcidx-list entry re-encodes as `[0xD2, <idx>, 0x0B]`/`[0xD0, 0x70,
0x0B]` (`ref.func`/`ref.null func`) via a new shared helper,
`encode_ref_func_item_expr`, so `wasm-runtime`'s later evaluation of
`item_exprs` matches `function_indices`' own reading exactly for this
common case -- and `declared_type` (the segment's own reftype tag, or
`ValueType::Funcref` for the implicit funcidx-list default).

**Binary encoding** for `array.new_elem $t $elem <s> <n>` → `0xFB 0x0A
<type_idx> <elem_idx>` and `array.init_elem $t $elem <arrayref> <d> <s>
<n>` → `0xFB 0x13 <type_idx> <elem_idx>` (operand order confirmed against
`array_init_elem.wast`'s own real corpus call sites).

**CI-caught fix, before merge**: the first draft added these two as a
SECOND combined dispatch branch alongside slice 3's own `array.new_data`/
`array.init_data` branch in `encode_gc_struct_array_instr` (each
`#[inline(never)]`, matching slice 3's own established pattern exactly)
-- and reproduced the EXACT same real-OS-stack SIGABRT slice 3's own fix
was written to prevent, caught by macOS CI running this crate's own
`deeply_folded_struct_instructions_do_not_overflow_the_real_stack`
regression test (confirmed to reproduce locally too, and confirmed via a
direct A/B -- removing just the new branch made the test pass again).
`#[inline(never)]` on the new callee did NOT help: a debug build still
reserves stack space in the CALLER for each distinct branch's own `?`-
propagated `Result`, regardless of whether the callee itself is inlined,
so a 7th top-level branch of ANY shape was enough on its own. Fixed by
merging BOTH pairs (`array.new_data`/`array.init_data` AND `array.
new_elem`/`array.init_elem`) into ONE function, `encode_array_segment_
sourced`, dispatched from a SINGLE combined branch -- keeping `encode_gc_
struct_array_instr`'s own branch count at 6 (its pre-slice-5 count).
Verified byte-for-byte behavior-preserving: the full 257-file conformance
baseline is IDENTICAL before and after this refactor.

**A real, corpus-caught regression fixed in the same PR, in a file this
spec doesn't otherwise touch**: `elem.wast`'s own `(elem (table $t)
(global.get $g3) funcref (global.get $gf))` -- an ACTIVE segment whose own
item is `(global.get $gf)`, not a literal `ref.func`/`ref.null` --
previously failed to even PARSE (Layer 2's old restriction), so `wasm-
runtime`'s active-elem-application loop (which populates the TARGET
TABLE, not an array) never had to represent anything richer than a plain
funcidx. Once Layer 1/2 make this parse, `wasm-runtime::instantiate()`'s
own active-application loop needed a matching fix -- see that crate's own
CHANGELOG for the full trace (`function_indices` has no representation
for a non-literal item; the loop now sources from the new
`element_values` table instead).

New unit test: `parse_value_type`/`elem_reftype_tag`'s own generalized
recognition, and `resolve_elem_expr_entry`'s richer item shapes, are
exercised end-to-end through `wasm-runtime`'s own new integration test
file (`tests/array_init_elem_new_elem.rs`) rather than duplicated as
parser-only unit tests here, since the real behavior of interest (does
the resulting `Element` actually drive correct execution) only manifests
once `wasm-runtime`/`wasm-execution` consume it.

`cargo test -p wasm-wast-parser`: 415 passed, 0 failed.


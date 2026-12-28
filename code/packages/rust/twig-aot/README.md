# twig-aot

String folding excludes mutable integer indices, and runtime string indexing calls the existing bounds-checked helper instead of folding a loop to its first byte.

Runtime string slices now call the existing checked helper when source or bounds cannot fold; reassignment invalidates stale literal lengths.

Twig ahead-of-time compiler.  Reads a Twig source file, produces a native
ARM64 Mach-O executable on macOS that you can run directly.

On Windows x86-64, executable linking uses the dynamic MSVC CRT with normal
startup. Do not mix in `libvcruntime.lib` or `libucrt.lib`: their static
definitions conflict with the dynamic libraries. Run
`cargo test -p twig-aot --test windows_x86_64_smoke -- --nocapture` on Windows
to exercise compilation, linking, and actual executable results. That suite
still explicitly skips two precise-GC frame-walk differentials; a green test
summary does not prove those unfinished paths.

## Usage

```bash
twig-aot fib.twig -o fib
./fib
echo $?    # → main()'s return value modulo 256
```

## How it works

1. Parse the source with `twig-ir-compiler` → `IIRModule`
2. For each function: infer types (`aot-core`), specialise to typed CIR.
   Twig integers are signed 64-bit values, so integer ops and comparisons
   are typed `i64` (`cmp_lt_i64`, never `cmp_lt_u64` or the frontend's
   result hint `cmp_lt_bool`), and the backends pick signed condition codes:
   `(< -8 100)` is true (#18483).
3. Lower CIR → ARM64 bytes (`aarch64-backend`)
4. Link per-function bytes (`aot-core::link`)
5. Wrap in a Mach-O object file (`code-packager::macho_object`)
6. Shell out to `/usr/bin/ld` for the final link → trusted provenance,
   ad-hoc code signature, dyld stub

The final `ld` invocation is what makes the binary actually launch on
modern macOS — see CHANGELOG for the trust-model background.

## In-process ARM64 byte interfaces

`compile_module_to_arm64_bytes` and `compile_typed_module_to_arm64_bytes`
return only self-contained user-function code. Internal calls are resolved;
external branch and global address relocations return the typed
`UnresolvedInProcessRelocations` error with relocation-site counts. These APIs
omit object-only GC entry/registration functions. Programs needing runtime
helpers or globals must use object emission and a system linker instead.
This contract does not certify arbitrary bytes, function signatures or all
Apple Silicon host behavior. See [LANG46a](../../../specs/LANG46a-arm64-in-process-relocation-refusal.md).

## The runtime archive

AOT-compiled programs call into a small static runtime that `build.rs`
compiles (via the `cc` crate) and embeds in the `twig-aot` binary, then
writes to a temp file and hands to the system linker at compile time. It has
two translation units:

- `runtime/twig_runtime.c` — portable I/O + heap helpers (`__twig_print_i64`,
  `__twig_print_string`, `__twig_putchar`, `__twig_alloc_bytes`, …), plus the
  LANG83 helpers `__twig_write_i64` (no newline) and `__twig_trap(kind_id)`,
  which flushes stdout, prints `trap: <kind>` on stderr and aborts, and
  `__twig_f64_digits(bits)` / `__twig_f64_exp10(bits)` (LANG83 PR7b: the
  shortest round-trip significand of a double and the exponent of its
  leading digit), which the native backends call for the `f64_digits` /
  `f64_exp10` ops. They run a self-contained Burger–Dybvig shortest-digits
  core over fixed 40-limb big integers, the commented reference the LLVM and
  WASM backends port. The runtime holds no float *layout*: LANG83 PR7e
  removed the PR6a writers `__twig_write_f64_py` / `__twig_write_f64_js`
  (Python `repr` / JavaScript `toString`), and each compiler now lays a
  float out in its own module.
- `runtime/dynval_runtime.c` — the **shared dynamic-value model** (LANG77,
  DVAL01): the LANG83 PR7f primitives `__dyn_box_int` / `__dyn_unbox_int`,
  `__dyn_tag`, `__dyn_pair_new` / `__dyn_pair_first` / `__dyn_pair_rest`,
  `__dyn_is_pair` / `__dyn_is_nil`, `__dyn_nil` and `__dyn_symbol` (the
  native backends call `__dyn_<name>` for a registered `dyn_<name>`),
  implementing `dynval-runtime`'s 3-bit-tagged 64-bit `LispyValue` ABI. This
  is what lets *any* dynamically typed frontend (Twig, McCarthy Lisp, the CAS
  languages) compile pairs and interned symbols to a native binary. The
  primitives were `__dyn_cons` / `car` / `cdr` / `pair_p` / `null_p` /
  `make_symbol` before PR7f. It holds no language's rules: Lisp truthiness,
  `not`, `equal?` and the exit coercion (`__dyn_truthy` … until LANG83
  PR7f-2) are written by the Lisp-family lowering as IIR in each module.

The C lisp runtime and the Rust `dynval-runtime` crate (used by the VM/JIT)
are two implementations of one documented ABI. The `dynval_runtime_golden`
unit test pins the C side to the Rust `pub const`s/constructors so they can
never silently diverge. See `code/specs/LANG77-lisp-native-runtime.md`.

- **Garbage collector** — the conservative mark-and-sweep collector is **no longer
  a C file in this crate**. `runtime/twig_gc.c` was retired (#118b-2b); the collector
  now lives in the `gc-core-capi` crate (`gc-core`'s flat mark-and-sweep model behind
  a C ABI), which exports both the generic `__gc_*` names and the `__twig_gc_*` compat
  aliases the emitted code and `dynval_runtime.c` reference. `build.rs` builds
  `libgc_core_capi.a` and embeds it; each AOT link site writes it to a temp `.a` and
  passes it to the linker alongside the runtime archive, so every emitted binary's
  `__twig_gc_alloc` / `__twig_gc_safepoint` references resolve against one generic
  collector. `__dyn_pair_new` still allocates pairs on the managed heap — that ABI
  is unchanged; only its implementation moved. See `code/specs/AOT00-T1-precise-gc.md`
  and `code/specs/LANG16-gc-core.md`.

- **Stack maps and dynamic parameters** — each compiled function registers a GC
  stack map naming the frame slots that may hold heap words. The backends decide
  that from the types they are handed, and treat `i64` as "never a reference".
  A Twig parameter is declared `any`: arithmetic reads it as `i64` (signed
  comparisons), but it is as often a pair or a closure. So the specialiser gets a
  copy of the function with those params typed `i64` (`specialisation_view`),
  while the backend gets the declared `any` and keeps the parameter's slot in
  every stack map. Before #18492 the param was retyped in place, and a compacting
  collection inside the callee left the parameter pointing at the freed old copy
  of its argument. The same goes for local copies (`let` bindings, `if` joins,
  copy chains): `root_heap_word_copies` keeps every `mov` that may copy a heap
  word typed `any` for the stack map while its mnemonic stays `mov_i64`.
  `tests/gc_param_roots.rs` reproduces each case end to end.

**Strings fail closed (LANG83 PR5a).** `__twig_str_index` / `__twig_str_slice`
out of range raise `Trap.Bounds` through `__twig_trap` (stdout flushed, the
kind on stderr), and `__twig_str_concat(a, b, max)` raises `Trap.Overflow`
when the result would exceed `max`, the module's string ceiling, which the
lowering passes as an immediate. A folded out-of-range `str_index` /
`str_slice` compiles to `trap "Trap.Bounds"`, and a literal concat fold stops
at the ceiling. Every native entry point first refuses a module whose
`str_const` is longer than the ceiling, or whose ceiling is above
`STR_MAX_BYTES` (`AotError::Compile`, through
`IIRModule::str_ceiling_errors`, #18800). A literal string's `alloc_bytes` handle is typed `str`, so it
(and its `mov` alias) is a root in the precise stack map, like every run-time
string.

- **String buffers and other allocations** — `alloc_bytes` (the buffer behind
  every runtime string) is typed `i64` by the string lowering, but it is a GC
  block, and in a stack-mapped frame an unnamed slot is invisible to the
  collector. `root_heap_word_copies` therefore first gives every GC allocation —
  the `alloc_bytes` / `alloc_array` ops and `call_builtin` of `alloc_bytes`,
  `str_concat`, `str_slice`, `input_str` and `dyn_pair_new` — a root type, and
  then roots its copies (#18766). Only `ty` changes; the code bytes do not.

- **Globals** — a top-level `define` that a function reads lives in the
  `_twig_globals` data block, not on the stack, so no stack map can name it.
  `__gc_init_stackmaps` therefore registers the whole block with gc-core-capi's
  `__gc_register_global_roots` before its stack maps, and every collection
  treats each global slot as a precise root: marked, and rewritten when a
  compaction moves its object (#18765). `tests/gc_global_and_buffer_roots.rs`
  reproduces both cases end to end. Design: `code/specs/AOT00-T1-stackmap-emission.md`
  §4.2. A module with more globals than the runtime can root is refused at compile
  time, and the init traps if registration is refused.

- **Arrays of references** — an `alloc_array` whose element type is a reference
  (BASIC `DIM A$(n)`: string handles) is rewritten to `alloc_ref_array` before
  specialisation erases the element type, and the native backends lower it to
  `__twig_alloc_ref_array_bytes`, whose heap kind traces every element. Scalar
  arrays keep the untraced `__twig_alloc_bytes` blob.

LANG-FULL E4 / BA4 literal string output reuses this runtime path: native AOT
preparation lowers `str_const` + `print_str` to `alloc_bytes`, `store_byte`, and
`call_builtin "print_string"`, so source-level BASIC `PRINT "HELLO"` runs through
the same object/link/runtime pipeline as byte-tape programs. Direct-literal
`str_len`, `str_index`, `str_eq`, `str_cmp`, literal `str_concat`, and literal `str_slice`
metadata over direct literals fold before machine-code lowering, so Twig
`(string-length "HELLO")`, `(string-ref "ABC" 1)`,
`(string=? "HELLO" "HELLO")`, `(string<? "ALPHA" "BETA")`,
`(string-length (string-append "AB" "CDE"))`,
and `(string-ref (substring "ABCDE" 1 4) 1)` run natively through the same
preparation pass. Folded `str_len` metadata can also flow through typed integer
arithmetic, so `(let ((s "ABCDE")) (string-ref s (- (string-length s) 1)))`
folds to byte `69` before native lowering.

When either operand is a runtime string handle, `str_eq` and `str_cmp` instead
lower to the matching `__twig_str_*` helper. This preserves equality and signed
lexical ordering for procedure results and branch-selected locals without
discarding the literal folding fast path.

As of 0.10.0, `prepare_module_for_aot` lowers a lisp frontend's `cons`/`car`/
`cdr` to **calls into this runtime** (via
`iir_builtin_lowering::lower_heap_builtins_runtime`), so a McCarthy program
like `(CAR (CONS 7 9))` compiles to a native binary that calls
`__twig_lispy_cons`/`__twig_lispy_car` and exits 7 — with the cons cell as a
tagged `LispyValue`.

As of 0.11.0 it also runs `lower_lisp_repr`, a type-directed pass that boxes
the integer atoms feeding those calls (`n << 3`, so their tag is `000`
instead of the heap tag a raw int's low bits collide with) and unboxes the
program result for the exit code. So `(CAR (CONS 7 9))` now round-trips
through fully **tagged** values — the representation the `pair?`/`ATOM`/`EQ`
predicates build on. It keys on use-sites, so non-lisp programs are
untouched.

## Requirements

- Apple Silicon Mac running macOS 15+ (Sequoia / Tahoe)
- Xcode Command Line Tools (`/usr/bin/ld`, `xcrun`)

### Windows x86-64

A Windows linker on `PATH`, probed in this order (`find_windows_linker`):
`link.exe` (MSVC, from Visual Studio Build Tools' "Desktop development with
C++" workload — note some shells (git-bash/MSYS) ship an unrelated POSIX
`link(1)` under the same name; it's detected by banner and skipped), then
`lld-link.exe` (LLVM), then `gcc.exe` (MinGW). An MSVC install also needs its
environment loaded (`vcvars64.bat`, or the Developer Command Prompt) so `LIB`/
`INCLUDE` point at the CRT and Windows SDK import libraries — `link.exe`
resolves purely by name on `PATH` and doesn't auto-detect an unregistered MSVC
install (no `vswhere` probing in V1).

### Required Windows CI execution (VM-032)

PR CI selects the native Windows smoke suite when the build plan's Windows
closure contains `rust/twig-aot` or `rust/lang-aot`, including their affected
dependencies. Edits to the gate or MSVC bootstrap also select it. The runner
activates the MSVC developer environment and runs
`cargo test -p twig-aot --test windows_x86_64_smoke -- --nocapture` with
`LANG_REQUIRE_WINDOWS_AOT=1`; missing linkers fail instead of silently skipping.
Without that flag, local hosts retain optional-toolchain skips. Of eight tests,
five link and execute programs, one inspects the PE object, and two explicitly
return early for the separately tracked precise-GC frame-walk gap (VM-031).

FLOW-MATIC EOF support (VM-039a): `input_more()` uses a non-consuming stdio
peek alongside `input_i64`. The native/LLVM input stream proof includes empty
input and repeated EOF reads; this does not change existing integer parsing.

## GC frame diagnostics

On Linux x86-64, `cargo run -p twig-aot --example gc_frame_diagnostic -- NEW_DIR`
emits ten fixed diagnostic objects/executables for #23858. It refuses an existing
output directory and does not execute the images. Retain their whole contents
before launching them. The fixtures separate live-byte and freed-object results
and vary nonallocating integer stack reuse. They preserve the existing regression
assertion; an observed retention difference does not identify a particular root
region. See [LANG46b](../../../specs/LANG46b-gc-frame-reclamation-diagnostics.md).

A Linux x86-64 observation at diagnostic source revision `cb3c27b` used Rust
1.100.0, `-Cdebuginfo=0 -Copt-level=0 -Cforce-frame-pointers=yes`, and explicit
zero debug/optimization/incremental settings for dev, test and release profiles.
The unmodified helper fixture returned 34 live bytes and zero freed objects.
After the nonallocating 32-, 128- and 512-word zero-writing calls, the live-byte
fixtures returned 13; the 512-word freed-count fixture returned two. The main-frame
controls returned 34 live bytes and zero frees, and the observer control returned
42. Object disassembly confirmed the declared stores and 256/1024/4096-byte frames.

These finite interventions show stack-layout-sensitive retention and show that
collection can free the two literal buffers in that profile. They do not identify
the retaining region or justify removing conservative roots. The original
13-byte regression and collector source remain unchanged.

A subsequent external-debugger observation located the helper case's two literal
handles in the collector's own conservative frame span, outside its explicit
register-spill buffer. Disassembly identifies the matching locations as a result
slot and exception-cleanup scratch with no normal-path write before collection.
The precise slot named only the concatenated string. In the 32-word stack-reuse
comparison, the literal candidates were absent and the process returned 13.
See [LANG46c](../../../specs/LANG46c-gc-root-origin-observations.md) for relative
locations, controls and limits. This locates a retention mechanism in those
traced invocations; the collector and original assertion are still unchanged.


When its monitored phase supplies the `TWIG_AOT_RETAIN_NATIVE_FIXTURES` output
path capability, the focused Linux `gc_global_and_buffer_roots` reclamation test
keeps its four native fixture images strictly beneath Cargo's canonical target
temporary root. Without that path capability, ordinary test runs use normal
temporary-directory cleanup. All four cases and assertions run in both modes. It checks
an unmodified Twig-source `(+ 20 22)` control returning 42, followed by the
original IIR-built string cases returning 34, 13 and 34. Each retained image is
validated as x86-64 ELF and compared byte for byte across its collected child
wait before the result is read. The source control and IIR reclamation checks
have distinct scopes; this does not establish frontend string reclamation,
complete source coverage or package qualification. See
[LANG46f](../../../specs/LANG46f-retained-gc-native-integration.md).

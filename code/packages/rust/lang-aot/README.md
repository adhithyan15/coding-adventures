# lang-aot

ALGOL runtime real output now includes values migrated through provenance-tracked
scalar slots: a real procedure result with zero parameters, value-mode scalar
parameters, value/name array descriptor formals, a direct procedure formal, or
an integer/boolean/string name formal can be assigned and copied between real
locals before the shared portable formatter prints it on all seven standard backends.
Unknown
statement conditions may also merge that provenance
when both exits establish it for the same slot, and side-effect-free conditional
value selectors may choose between proven runtime-real branches. Calling
selectors may choose between selector-safe runtime-real expressions rooted in
direct formatter-safe real procedure results or unaliased local runtime-real
snapshots through unary signs, additive, multiplicative, or power composition
with finite static operands and pure supported standard-function
transforms, plus the exact bounded `entier(sign(...))` transform. Unrestricted
runtime `entier`, globals, captured locals, and other real-name branches remain
conservative. A specialised real name formal may carry that exact transform
through power composition and up to six supported built-in numeric transforms,
including integer-valued `sign`. It may also carry the same unaliased
local-rooted proof through a selector, including unary signs around the exact
bounded transform, additive composition with finite static terms, and
multiplication or division of that additive form by finite static terms. A
single additional built-in `entier` may wrap a supported bounded transform
rooted in `sign(...)`, including the exact `entier(sign(...))` root. A real
name-formal result is also allowed when its actual has the same proof.
Whole-number additive offsets may remain inside that bounded transform while
their checked total stays within `2^53 - 1` units, so every path value remains
an exact binary64 integer; the budget is tracked through parentheses and
supported wrappers and applied per conditional path. Exact whole-number
factors may also scale the sign-rooted integer transform through magnitude
`2^53`, including exact additive composition. Independently bounded dynamic
sign-rooted transforms may multiply while their checked complete product stays
within that limit. They may add or subtract while their checked complete sum
stays within the same limit. Fractional factors, denominator roots, other
non-multiplying multiple roots, and oversized products or sums stay
conservative. A non-unit
static divisor is accepted only when it divides
every possible exact integer value of the sign-rooted transform. Static
whole-number factors may precede the sign-rooted numerator, including exact
divisions among those factors, when multiplication connects the resulting
prefix to that root. Variable-free integer `div` and `mod` reductions may also
be folded left-to-right in that prefix when multiplication connects the folded
integer to the root; zero or dynamic divisors, oversized prefixes, and division
by the root stay conservative. Parenthesized variable-free integer reductions
may also supply static offsets or factors around the root when checked
arithmetic keeps the grouped result exact and within `2^53`; zero or dynamic
divisors and inexact real divisions stay conservative. These grouped reductions
may include right-associative checked powers within the existing exponent cap;
negative or dynamic exponents and overflowing powers stay conservative.
Built-in `abs`, `sign`, and `entier` may normalize those checked reductions as
static offsets, factors, or exponents, while shadowed procedures and dynamic or
oversized inputs remain conservative. Built-in `sqrt` may consume a
nonnegative perfect-square checked reduction, including radicands using
integer `div`/`mod`, powers, and supported exact normalizers; negative,
non-square, dynamic, oversized, and overridden forms remain conservative.
Exact built-in real identities `sin(0)`, `arctan(0)`, `cos(0)`, `exp(0)`, and
`ln(1)` may also become checked integer leaves, including when their arguments
are checked reductions. Non-identity, dynamic, and overridden calls remain
conservative.
Exact built-in normalizers may also consume a pure runtime conditional when
all branches map to the same checked integer. Unequal mapped results,
procedure-calling selectors, and dynamic branches remain conservative.
Finite fractional static-real inputs may feed the same normalizers when the
result is an exact integer, including nested call-free conditionals whose
normalized branches agree. Nonintegral, dynamic, and oversized results remain
conservative.
An exact `sign` result is also treated as a static factor around the one dynamic
sign root. Two dynamic roots, path-dependent signs, and effectful selectors
remain conservative.

Checked exact-integer normalizers may provide the sign-rooted transform's
nonnegative exponent when the complete right-associative exponent chain stays
inside the established unroll cap. A zero result proves the power is exactly
one; unproven exponents remain conservative.
Nonnegative variable-free whole-number powers may raise the exact sign-rooted
integer transform within the existing exponent-unroll cap while checked
exponentiation remains within `2^53`; zero produces exact one, while negative,
dynamic, deeper, and oversized powers stay conservative. Integer `div` by a
variable-free nonzero whole number may
reduce the exact transform with a truncation-toward-zero bound, including
composition through later powers, remainders, and exact real division; zero,
dynamic, and sign-rooted divisors remain outside this composed proof. Integer
`mod` by a variable-free nonzero whole number may
reduce the exact transform, including composition through later exact powers
and divisions; zero and dynamic divisors remain outside this composed
provenance proof. Unary signs, arithmetic composition with finite static
operands, and real-valued
standard functions preserve it, while a finite static real actual is safe
directly. Variable-free exact `sign` and exact-range `entier`
results may also widen through a real name formal. Other real name-actual
provenance remains conservative.
Built-in `sign` also preserves the proof for a selector-safe runtime-real
operand because its result is always `-1`, `0`, or `1`.
The same bounded result preserves runtime-real formatter provenance when it is
widened through an ordinary real assignment or direct real name formal.
`entier(sign(runtime-real))` retains that proof because `entier` receives an
already integral `-1`, `0`, or `1`; unrestricted runtime `entier` remains gated.
Unary `+` and `-` around the built-in `sign` result preserve the same bound.
Built-in integer `abs` may also map that bounded result to exact `0` or `1`
before `entier`; a user-declared `abs` remains conservative.
Variable-free exact additive zero terms may surround that bounded result before
`entier`; nonzero or dynamic additive terms remain conservative.
Variable-free exact multiplicative unit factors may likewise surround it;
non-unit or variable factors remain conservative.
Exact unit division is also permitted when the bounded result is the numerator;
non-unit or variable divisors and a bounded denominator remain conservative.
An exact variable-free exponent chain evaluating to one may preserve the
bounded result before `entier`; other or dynamic exponents remain conservative.
Additional built-in `entier` calls may wrap that already integral bounded
result; an unrestricted runtime `entier` operand remains conservative.
Built-in `sqrt` may also map an `abs`-normalized bounded result to exact `0`
or `1` before `entier`; an unnormalized or unrestricted operand remains gated.
Additional built-in `sqrt` calls may wrap that nonnegative unit result while
preserving the same bound.
Built-in `entier` may also remain inside `sqrt` when its operand is already
nonnegative and bounded; signed, unrestricted, and overridden forms remain gated.
Built-in `sign` may likewise remain inside `sqrt` when its operand is already
nonnegative and bounded; signed and overridden forms remain gated.
Built-in `cos` over a direct built-in `sign` result may also remain inside
`sqrt`: its input is restricted to `-1`, `0`, or `1`, so the cosine is
nonnegative. Non-sign-rooted, exponential, and overridden forms remain gated.
Unary `+` and `-` may wrap that direct `sign` result without changing the
`[-1, 1]` bound; nonzero additive, non-unit multiplicative, and other computed
wrappers remain gated.
Variable-free exact additive zero terms may also surround that sign result;
nonzero terms, repeated sign operands, and overrides remain gated.
Variable-free exact multiplicative unit factors may likewise surround it, with
unit division allowed only when the sign result is the numerator; non-unit,
dynamic, repeated-sign, denominator-sign, and overridden forms remain gated.
An exact variable-free exponent chain evaluating to one may preserve that sign
result as the power base; other exponents, a sign-rooted exponent, and
overrides remain gated.
A runtime conditional may likewise preserve the unit-bounded sign range when
every branch retains a proven runtime-real sign root; unrestricted,
non-runtime-real, and overridden branches remain gated.
Built-in `abs` may normalize that sign-rooted result while retaining the same
bound; non-sign-rooted operands and `abs` or `sign` overrides remain gated.
Built-in `sin`, `cos`, and `arctan` may map a bounded sign-rooted result before
`entier`, including nested combinations; domain-sensitive or unbounded
standard functions and non-sign-rooted runtime operands remain conservative.
A single built-in `exp` may also map such a bounded chain before `entier`,
including a runtime conditional when every branch retains a proven runtime-real
sign root; nested exponential calls and unproven branches remain conservative
to keep the finite bound explicit.
Built-in `ln` may map that one exponential when its operand remains rooted in
the bounded sign chain; standalone `ln` and user-declared overrides stay conservative.
Built-in `sqrt` may likewise map that one positive bounded exponential;
nested exponentials and user-declared overrides remain conservative.
Built-in `sqrt` may also map a runtime conditional when every branch retains a
proven nonnegative bounded runtime-real sign root; unrestricted,
non-runtime-real, nested-exponential, and overridden branches remain gated.
Built-in `ln` may map a runtime conditional when every branch is one built-in
exponential over a proven bounded runtime-real sign root; missing, nested,
non-runtime-real, and overridden exponential branches remain gated.
Built-in `ln` may also map a runtime conditional when every branch is exactly
two built-in exponentials over a proven bounded runtime-real sign root; missing,
deeper, non-runtime-real, and overridden branches remain gated.
The same exact two-exponential proof now applies to a direct sign-rooted
operand; unrestricted roots and overrides remain gated.
The direct proof extends to exactly three exponentials, whose complete
sign-rooted tower remains finite. Exactly four exponentials are also accepted
over a proven nonpositive unit sign root, whose narrower tower remains finite;
a positive-capable fourth layer or a fifth nonpositive layer would overflow
binary64 before `ln` and therefore remains gated.
The same bounded proof extends to exactly three built-in exponentials per
branch. It also extends to exactly four built-in exponentials per branch when
every root is proven nonpositive; positive-capable, missing, deeper,
non-runtime-real, and overridden branches remain gated.
Across every bounded conditional family above, branch roots may be unaliased
local real snapshots carrying runtime-real provenance across assignment;
globals, captured locals, and by-name aliases remain gated across a selector
call.
Additional built-in `sqrt` calls may wrap that positive bounded result while
preserving the same finite proof.
Built-in `sqrt` may also map `ln(exp(...))` when the exponential operand is
already nonnegative and bounded; signed and nested-exponential forms stay conservative.
Before cosine and outer `sqrt`, built-in `exp` may map a nonpositive
unit-bounded sign-rooted range surrounded by variable-free exact additive zero
terms; positive, repeated, dynamic, and overridden forms remain conservative.
Multiplication by one variable-free exact `-1`, or division by one such exact
negative unit, may form that nonpositive range; extra factors, positive or
dynamic units, denominator roots, repeated roots, and overrides remain
conservative.
An exact variable-free exponent chain evaluating to one may preserve that
nonpositive range; other or dynamic exponents, sign-rooted exponents, and
overrides remain conservative.
Built-in `sign`, `entier`, `sin`, and `arctan` may preserve that nonpositive
unit range, including nested combinations; non-monotone, unrestricted, and
overridden wrappers remain conservative.
A runtime conditional may select that range when every branch retains a
proven nonpositive unit runtime-real sign root; positive, unrestricted,
non-runtime-real, and overridden branches remain conservative.
A unary-negated runtime conditional may likewise form that range when every
branch retains a proven nonnegative unit runtime-real sign root; negative,
unrestricted, non-runtime-real, and overridden branches remain conservative.
One-sided reassignment remains gated. Unary signs, additive
composition, multiplication, division, and exponentiation over proven
runtime-real or finite static operands preserve runtime-real provenance. The
real-valued standard functions preserve that provenance for a runtime-real
operand while respecting user-declared overrides. Real array-element reads and
real value formals, including nested-procedure captures, also carry runtime-real
provenance through assignment and composition. Specialised read-only real name
formals retain it for runtime-real actual expressions on all seven standard
backends, including assignable real array elements and direct forwarding
through another name formal. Writes still use the existing specialised caller
storage path. Ordinary captured real scalars also retain formatter provenance
through their existing E6 typed-global slots in nested sibling procedures. Real
procedure results also retain it when every name formal is a real scalar bound
by the existing finite specialisation to a proven runtime-real actual. Array
formals reuse their existing concrete typed descriptor paths and require no new
dynamic ABI. Direct procedure formals use the existing finite specialisation
that substitutes a statically known target without an IIR procedure descriptor.
Integer, boolean, and string name formals use that same finite substitution;
string-literal actuals remain call arguments rather than being mistaken for the
whole expression, while unproven real name actuals remain conservative.
Direct value and statement calls preserve runtime-real provenance for
caller-frame real scalar slots that remain unaliased locals after call lowering;
captured or name-promoted storage stays on the conservative shared path.
`for` loops preserve the same proof for caller-frame locals whose values their
bodies leave invariant; controlled, changed, and shared storage stays conservative.

The opt-in CLR integration suite `tests/clr_strict_flow.rs` executes forward-only
conditional control, nested Bool branches and wide values through joins,
including promoted long branches. It refuses skipped definitions. This does not
enable default source input or general loops.


Dartmouth BASIC's 18 purely string-valued matrix rows (literals/variables,
concatenation, comparison, control flow — no numeric `PRINT`/`LET`/`FOR`/
`INPUT`) now declare real BEAM alongside the seven standard backends (VM-040;
see "Dartmouth BASIC pure-string family on BEAM" below). BASIC was the only
non-ALGOL frontend with zero declared BEAM rows before this slice; its
remaining numeric rows need new `iir-to-beam` float lowering, not just
promotion.

COBOL STRING/UNSTRING pointer rows compare receiver text, pointer writeback and
overflow/success markers together, including exact fit, partial transfer,
invalid starts and a trailing delimiter. They declare all seven standard
backends plus real BEAM (VM-040; see "COBOL pointer/overflow on BEAM" below).

COBOL delimiter rows cover STRING first-delimiter behavior and UNSTRING field
fitting, empty fields and exhausted-source receiver preservation. Bracketed
outputs keep all padding visible across the seven standard backends.

COBOL STRING SIZE rows prove full-width source copying, receiver truncation and
untouched tail preservation, including a second write after changing a source.
Visible markers retain spaces in the seven-backend output comparisons.

COBOL reference-modification rows cover ASCII slices with literal/computed
bounds, comparisons, MOVE padding/truncation and invalid-bound traps on the
seven standard backends. Existing byte/character and category limits remain.

Oct's matrix includes while-loop byte wrapping returned through a function call,
conditional loop exit, and nested break targets on the seven standard backends.


FLOW-MATIC's canonical matrix now includes scalar output, equal/otherwise
branches and a jump chain on all seven standard backends. Nonzero input and
EOF-aware record-stream parity remain tracked separately under VM-039.


McCarthy's native corpus runs on Linux, macOS and Windows. Execute it with
`cargo test -p lang-aot --test conformance mccarthy_native_corpus_executes -- --exact --nocapture`.
Windows CI sets `LANG_REQUIRE_WINDOWS_AOT=1` so an absent linker fails the gate.


See the [feature/backend coverage audit](../../../specs/LANG-VM-FEATURE-COVERAGE.md)
for all ten frontends, executable proofs, host gates and remaining work.

GC-linked integration tests use the static archive path reported by Cargo, so
`CARGO_TARGET_DIR` and Cargo-configured artifact directories are respected.
`cargo test -p lang-aot --test cargo_archive_path` checks artifact selection and
builds the archive in an isolated temporary target directory containing spaces.

Multi-language AOT driver — compile **Twig, Nib, Brainfuck, Dartmouth
BASIC, Oct, McCarthy Lisp, ALGOL 60, FLOW-MATIC, COBOL-60, Macsyma, Perl,
Python and JavaScript** to native executables through the shared LANG VM chain.

The language matrix compares text output using LF line endings, accepting the
equivalent CRLF produced by Windows text runtimes. It preserves lone carriage
returns and other content; Brainfuck retains its exact comparison. Compiler and
runtime output are unchanged. The filtered `lang_matrix` set protects the comparison boundary and
three multi-line BASIC cases (real numbers, mixed DATA, and RND):

```sh
code/scripts/lang-matrix-local.sh --only portable_text_stdout_
```

Missing external tools are reported; see [Running the language
matrix](#running-the-language-matrix). This focused command does not replace
full-matrix validation.

The JVM path preserves integer widths in modules that use floating-point values.
This matters for BASIC's RND helper: two small i64 operands can multiply to a
value beyond i32 before modulo reduces it. The integer-only simulator's
compatibility path is kept for modules within its existing scope.

> **macsyma-iir-vm.md Wave 4 + VM-021 — Macsyma runs on NativeAOT + LLVM + WASM + JVM + CLR + JIT (v0.280.0):**
> `tests/macsyma_conformance.rs` proves 21 v0 arithmetic/assignment Macsyma
> programs (`2 + 3$`, `x: 3$\nx + 1$`, exact division, unary `-`/`+`, ...)
> compute the identical integer result on the VM interpreter, universal JIT,
> and all five
> code-gen backends — the first math language on this platform to reach any
> backend beyond the VM. Wiring needed no new codegen (Macsyma's IIR shape is
> byte-identical to McCarthy Lisp's, already proven on all 8 backends), but
> running it for real surfaced two genuine bugs the wiring alone didn't
> predict: `iir-builtin-lowering::lower_dynamic_arith` never rewrote a
> **unary** `call_builtin "-"` (only ever saw binary arithmetic before —
> Macsyma is the first frontend to emit a one-operand arithmetic builtin),
> and `clr-simulator` had no dispatch case for the CIL `neg` opcode at all.
> Both fixed. The JIT extension reuses `lower_dynamic_arith`; its resulting
> `box`/`unbox` operations are identities on generic VM/JIT values, so no
> McCarthy-specific tagged-runtime callbacks are involved. See
> `code/specs/macsyma-aot-backends.md`.

> **LANG-FULL E4 — BASIC, ALGOL, and Twig string footholds run on all 7 backends (v0.133.0):**
> `tests/lang_matrix.rs` now proves `10 PRINT "HELLO"` on native-AOT + LLVM + WASM + JVM + CLR + VM + JIT.
> It also proves `10 LET A$ = "HI"; 20 PRINT A$` produces stdout `HI` on
> the same seven backends, and `LET A$ = "NO"; LET A$ = "OK"; PRINT A$`
> produces `OK`, proving literal reassignment through the same E4 slot.
> BASIC literal string concatenation now runs too: `LET A$ = "O" + "K"; PRINT A$`
> reaches E4 `str_concat` and prints `OK` everywhere.
> Literal-backed scalar string copy also runs everywhere:
> `LET A$ = "OK"; LET B$ = A$; PRINT B$` lowers through `str_concat` with an
> empty suffix.
> Multi-item string `PRINT` runs too:
> `LET A$ = "O"; LET B$ = "K"; PRINT A$; B$` prints `OK` through ordered
> `print_str` calls.
> Comma-separated string `PRINT` composes BA2 separators with BA4 strings:
> `LET A$ = "O"; LET B$ = "K"; PRINT A$, B$` prints `O K` by placing
> `putchar(' ')` between the same ordered `print_str` calls.
> `PRINT A$ + "K"` now proves `PRINT` can consume a temporary E4 string
> expression result directly.
> `IF A$ + "K" = "OK" THEN ...` proves the same expression path can feed
> `str_eq` before line-control branching.
> `LET B$ = A$ + "K"; PRINT B$` proves a variable-backed concat can assign into
> another scalar string slot.
> BASIC string equality now drives control flow too:
> `IF A$ = "Y" THEN ...` routes to `PRINT "OK"` through E4 `str_eq` on every
> backend, and `IF A$ <> "Y" THEN ...` proves the inequality branch by reusing
> `str_eq` with `jmp_if_false`.
> Copied string slots now feed control flow as well:
> `LET A$ = "OK"; LET B$ = A$; IF B$ = A$ THEN ...` prints `OK` everywhere.
> ALGOL 60 now proves `begin print('HI') end`, lowering the implementation-defined
> `print`/`output` output procedures to the same E4 `str_const` + `print_str`
> path and producing stdout `HI` everywhere.
> The next ALGOL row proves literal-backed scalar string variables too:
> `begin string s; s := 'HI'; print(s) end` produces stdout `HI` everywhere,
> and `begin string s; s := 'OK'; output(s) end` proves the `output` alias;
> `begin string s, t; s := 'O'; t := 'K'; output(s, t) end` proves
> multi-argument output preserves ordered scalar string actuals;
> `begin string s, t; s := 'OK'; t := s; print(t) end` now proves
> literal-backed scalar string copy, and `s := 'NO'` after the copy leaves
> `print(t)` at `OK`; captured strings and broader dynamic string storage remain
> follow-up work.
> It also proves Twig `(string-length "HELLO")` returns exit code `5` and
> `(string-ref "ABC" 1)` returns exit code `66`,
> `(string=? "HELLO" "HELLO")` returns exit code `1`, plus
> `(string-length (string-append "AB" "CDE"))` returns exit code `5`, on the same seven backends.
> Named immutable top-level Twig strings now feed the same ops:
> `(define a "AB") (define b "CDE") (string-length (string-append a b))` returns `5`,
> `(define s "HELLO") (if (string=? s "HELLO") 42 0)` returns `42`, and
> `(define s "ABC") (string-ref s 2)` returns `67` everywhere.
> Lexical Twig string locals now feed E4 too:
> `(let ((s "ABC") (i 2)) (string-ref s i))` returns `67` everywhere.
> Sequential lexical Twig string locals also run:
> `(let* ((s "HELLO")) (string-length s))` returns `5` everywhere.
> Lexical local strings can drive equality branches too:
> `(let ((s "OK") (t "OK")) (if (string=? s t) 42 0))` returns `42`
> everywhere.
> Local string concat now runs on the same path:
> `(let ((a "AB") (b "CDE")) (string-length (string-append a b)))` returns
> `5` everywhere.
> Local concat results can feed byte indexing too:
> `(let ((a "AB") (b "CDE") (i 3)) (string-ref (string-append a b) i))`
> returns `68` (`D`) everywhere.
> Local string lengths can compute byte indexes too:
> `(let ((s "ABCDE")) (string-ref s (- (string-length s) 1)))` returns
> `69` (`E`) everywhere.
> The matrix also proves the bounds contract: `(string-ref "ABC" 3)` traps on
> native-AOT + LLVM + WASM + JVM + CLR + VM + JIT.
> Native AOT lowers the literal to `alloc_bytes` + `store_byte` + `print_string`;
> LLVM emits a private `{len,bytes}` constant and calls `@__print_str(payload,len)`;
> WASM stores literal bytes in linear memory and calls `env.__print_str(ptr,len)`;
> JVM maps `str_const` to `ldc` + `CONSTANT_String` and `print_str` to
> `PrintStream.print(String)`; CLR maps them to `ldstr` and `Console.Write(string)`.
> Literal length/index/equality/append metadata is folded/read from metadata on
> native/LLVM/WASM and uses host string APIs on JVM/CLR; the OOB index row proves
> each backend fails closed. Dynamic byte-string ops, broader dynamic string
> copies, and captured string variables stay follow-up E4/BA4 slices.

> **LANG-FULL O2 — Oct bitwise `~` + u8 wrap on all 7 backends (v0.92.0):**
> `tests/lang_matrix.rs` adds `out(1, ~0)` → `255` and `out(1, 200 + 100)` → `44` (wrap).
> `oct-iir-compiler` 0.7.0 emits the `u8` hint on arithmetic/bitwise/`~` (Oct's only integer
> type is u8); `iir-to-jvm-class-file` 0.14.0 masks a narrow op on the JVM **long** model
> (`i2l; land`) since Oct's printing programs keep the i64 model — the int `iand` was
> unverifiable over longs. Completes Oct O2.

> **LANG-FULL N3 — Nib bitwise `~` runs on all 7 backends (v0.91.0):**
> `tests/lang_matrix.rs` adds two executed `~` programs — `~0u8 == 255` and `~15u4 == 0`.
> `nib-iir-compiler` 0.16.0 lowers unary `~` to the IIR `not` op (it had been silently
> dropped) with the narrow width so every backend masks it mod-2ⁿ; `iir-to-cil-bytecode`
> 0.21.0 adds the unary `not` arm to its textual `.il` emitter — the last backend that
> couldn't assemble `~` on CoreCLR. Completes Nib N3 (`& | ^ ~`).

> **LANG-FULL B1-stdin — Brainfuck reads real input on all 7 backends (v0.90.0):**
> `tests/lang_matrix.rs` adds two executed stdin programs — `,+.` (read a byte, `+`,
> print: `"A"` → `"B"`) and `,.,.` (echo two bytes: `"Hi"` → `"Hi"`). The four
> subprocess columns (native/LLVM/JVM/CLR) read real process stdin via the new
> `output_with_stdin` helper; WASM/VM/JIT `getchar` drains a per-program `program_stdin`
> buffer. Harness-only — every backend already compiled `,`→`getchar`. Both programs
> read exactly the supplied bytes (no EOF-gated loop), so they terminate identically
> despite the backends' divergent `getchar`-EOF convention (0 vs -1); normalising EOF
> (so `,[.,]` cat works) is a separate item.

> **LANG-MATRIX Brainfuck — CODE-GEN MATRIX COMPLETE (v0.65.0–v0.68.0):** Brainfuck now
> runs on **every code-gen backend** — LLVM, WASM, JVM, **and CLR** (plus native).
> `lower_brainfuck_for_aot` widens the frontend's narrow cell (`u8`) and pointer (`u32`)
> hints to `i64` — byte width survives only at the `load_byte`/`store_byte` tape boundary
> — and each backend grew the matching byte-tape ops: `iir-to-llvm` 0.9.0
> (`@calloc`/`getelementptr i8`/libc `putchar`), `iir-to-wasm` 0.13.0 (linear-memory
> `i32.load8_u`/`i32.store8`, `env.putchar`/`env.getchar` imports), `iir-to-jvm-class-file`
> 0.11.0 (static `byte[] __tape` via `baload`/`bastore`, `env.BFRuntime`), and
> `iir-to-cil-bytecode` 0.18.0 (`unsigned int8[]` via `newarr Byte`/`ldelem.u1`/`stelem.i1`,
> `Console::Write(char)`). Verified by RUNNING `++++++++[>++++++++<-]>+.` → `A` on real
> `clang`, the in-repo `wasm-runtime`, real `java`, and real `dotnet` (`tests/lang_matrix.rs`).
> The frontend itself is unchanged, so the `vm-core`/`jit-core` Brainfuck paths (which key
> CIR widths off `u8`/`u32`) keep working.

> **LANG-MATRIX — PLATFORM MATRIX COMPLETE (v0.71.0):** every language runs on every
> backend except BEAM, **verified by running**. The two **execution columns** are both
> generic over the shared IIR, so a future Ruby/JS frontend runs on them unchanged:
> - **VM** (`v0.69.0`–`v0.70.0`): `run_vm` does `compile_source_to_iir` → `vm_core::VMCore`,
>   the general register VM — no per-language code. The byte-tape ops live in `vm-core`
>   0.4.0, over its flat `memory`.
> - **JIT** (`v0.71.0`): `run_jit` does `compile_source_to_iir` → `jit_core::JITCore` +
>   the language-agnostic `GenericCirJit`. `execute_with_jit` compiles fully-typed
>   functions to JIT bytecode and interprets the rest, so each program runs *through the
>   JIT pipeline*. (`jit-core` 0.4.0 made compiled functions bind their parameters, so
>   Nib's `double(21)` JITs correctly.)
>
> Both run **all six languages** in-process — Twig→42, Nib→42, Oct→0, ALGOL `17 mod 5`→2,
> BASIC→`42`, Brainfuck→`A` — the I/O languages via registered `print_i64`/`putchar`
> builtin closures.
> (McCarthy Lisp is wired as of L3a — scalar programs run
end-to-end natively; symbol/cons backend support is L3b.)  As of L3b-3a-3c,
`compile_source_to_wasm` also compiles McCarthy **cons** programs to a runnable
WasmGC module — `(CAR (CONS 7 9))` → `7` on the in-repo `wasm-runtime` (integer
atoms boxed as `i31ref`, the cons cell a `$LispyPair` struct) — and the McCarthy
predicates, `COND`, and symbols: `pair?`/`ATOM` (`(ATOM 5)` → 1; L3b-3a-4b),
`EQ` atom equality (`(EQ 5 5)` → 1; L3b-3a-4c), `COND` with lisp-truthiness
(`(COND (0 7) (5 9))` → 7 — `0` is truthy; L3b-3a-4d), and symbols
(`(EQ 'A 'A)` → T, `(EQ 'A 'B)` → nil; W1), and `LAMBDA`/`LABEL`/recursion
(`((LAMBDA (X) X) 5)` → 5; a recursive `LABEL` walks a list; W2). The **full
McCarthy core** — cons, `ATOM`, `EQ`, `COND`, symbols, and lambda/label/recursion
(F1–F7) — now runs on the wasm backend.

`compile_source_to_jvm` is the second managed target: scalar McCarthy runs on the
in-repo `jvm-simulator` (`42` → 42; W3a), **cons** runs on a real JVM —
`(CAR (CONS 7 9))` → 7 (W3b) — and now `ATOM`/`EQ`/`COND` too: `(ATOM 5)` → 1,
`(EQ 5 5)` → 1, `(COND ((EQ 1 1) 7) (5 9))` → 7 (W4). It runs the *same* structural
passes as the wasm path; the JVM backend lowers the backend-agnostic
`box`/`unbox`/`alloc`/`field_*` + `pair?`/`not`/`equal?` to `Integer`/`Object[]` +
`instanceof`/`ixor`/`if_icmpeq` (where wasm uses `i31ref`/`$LispyPair`/`ref.test`).
**Symbols** run too (W5a): `(EQ 'X 'X)` → 1 — their interned ids (`2²⁹`) load via
the JVM `ldc` constant-pool path. And `LAMBDA`/`LABEL`/recursion (W5b):
`((LAMBDA (X) X) 5)` → 5, a recursive `LABEL` → 99. **The JVM backend is now
McCarthy-complete (F1–F7)** — the second managed backend after WASM.

`compile_source_to_cil_artifact` is the third managed target: scalar McCarthy
emits CIL that **runs** on the in-repo `clr-simulator` (`42` → 42; W6a), and
**cons** too — `(CAR (CONS 7 9))` → 7 (W6b, after the simulator gained an
object/reference value model). It runs the *same* structural passes as the
wasm/JVM paths; the CLR backend lowers the backend-agnostic
`box`/`unbox`/`alloc`/`field_*` to `box [int32]`/`unbox.any` + `object[]` cells.
McCarthy's predicates run too (W7, F3–F5): `(ATOM 7)`→1, `(EQ 7 7)`→1,
`(COND …)` — `pair?`→`isinst object[]`, `not`→`x^1`, `equal?`→`unbox; unbox; ceq`.
**Symbols** (W8a, F6) run with *zero new backend code*: the shared
`intern_symbols_structural` pass interns each symbol to an `i32` id
(`SYMBOL_ID_BASE = 1<<29`), so `(QUOTE A)`→536870912 and `(EQ (QUOTE A) (QUOTE A))`
→1 fall out of W6b boxing + W7 `equal?`. **Lambda** (W8b, F7) **completes the CLR
backend (F1–F7):** `((LAMBDA (X) (CAR X)) (CONS 7 9))`→7 — the lambda is hoisted to
its own method, applied via `call <MethodDef>`, and run on `clr-simulator` 0.4.0's
inter-method call-frame model. The CLR is the third managed backend to reach full
McCarthy support after WASM and JVM.

`compile_source_to_cil_text` is the **real-CoreCLR** path (CLR-real C1): the same
lowered program emitted as textual `.il`, assembled by real `ilasm` into a loadable
PE, and run on real `dotnet` — the CLR analog of `compile_source_to_llvm` (`.ll` →
real `clang`). The full McCarthy **F1–F7** set runs today — scalar, **cons/car/cdr**,
**predicates + `COND`**, **symbols**, and **lambda / LABEL / recursion** (`42`→42,
`(CAR (CONS 7 9))`→7, `(ATOM 7)`→1, `(EQ 7 7)`→1, `(COND ((ATOM 7) 11) …)`→11,
`(EQ (QUOTE A) (QUOTE A))`→1, `((LAMBDA (X) (CAR X)) (CONS 7 9))`→7, and a recursive
`LABEL`→7 on real CoreCLR; `tests/clr_real_scalar.rs` + `clr_real_cons.rs` +
`clr_real_predicates.rs` + `clr_real_symbols.rs` + `clr_real_lambda.rs`, gated on
`dotnet`+`ilasm` via the shared `tests/clr_support` harness). The W16 conformance
suite (`tests/conformance.rs`) now carries a ninth **`CLR-real`** column that runs
the same programs on real .NET (19 programs × 9 backends all agree locally), so the
CLR column is verified on real CoreCLR rather than only the in-repo simulator — the
**CLR-real verification chapter (C1–C6) is complete**.

`compile_source_to_beam` targets the **Erlang VM**: scalar McCarthy emits a
`.beam` that **runs** on a real `erl` (OTP), `42` → 42 (W9a), and **cons** too —
`(CAR (CONS 7 9))` → 7, `(CONS 7 9)` → `[7|9]` (W9b). BEAM uses the **native
Erlang-terms** value model, NOT the boxing structural pass: a cons cell is a
native list cell `[H|T]`, `car`/`cdr` are `hd`/`tl`, integers are native.
`lower_heap_builtins` produces `alloc`/`field_*` that `iir-to-beam` maps to
`put_list`/`get_hd`/`get_tl`. Its **predicates** run too (W10, F3–F5):
`(ATOM 7)`→1, `(EQ 7 7)`→1, `(COND …)` — `pair?`→`is_nonempty_list`,
`equal?`→`is_eq_exact` (`=:=`), `not`→`x==0`. **Symbols + lambda** (W11, F6–F7)
**complete the BEAM backend (F1–F7):** `(QUOTE A)`→536870912 (the shared
`intern_symbols_structural` id, same as the other backends), and
`((LAMBDA (X) (CAR X)) (CONS 7 9))`→7 — lambda needed no BEAM-specific work (a
`(LAMBDA …)` application is a method `call`, already lowered as a BEAM fun). The
BEAM is the fifth backend to reach full McCarthy support after VM, WASM, JVM, CLR.

`compile_source_to_llvm` targets **LLVM IR** — the first **tagged-word** backend
(the LLVM/AOT/JIT family that links the shared `lispy_runtime.c`). Scalar McCarthy
emits LLVM IR that **runs**: the test emits host-triple IR (`clang -dumpmachine`),
builds it with `clang -x ir`, and runs the native executable — its exit code is
the result, `42` → 42 (W12a). It uses the `clang` already on the box (no
`lli`/`qemu`), the LLVM analogue of `wasm-runtime`/the `clr-simulator`/real `erl`.
**Cons** runs too (W12b-1, F2): the native lisp pipeline
(`lower_heap_builtins_runtime`→`intern_symbols`→`lower_lisp_repr`) lowers cons/car/cdr
to `call @__twig_lispy_*`, and the test **links `lispy_runtime.c`** into the
clang-built executable — `(CAR (CONS 7 9))` → 7, `(CDR (CONS 7 9))` → 9.
**Predicates** run too (W12b-2, F3–F4): a predicate returns a *tagged* boolean, so
the shared `lower_lisp_repr` coerces a boolean program result with `lispy_truthy`
(→ 0/1) rather than `lispy_unbox_int` — `(ATOM 7)` → 1, `(EQ 7 7)` → 1,
`(EQ 7 8)` → 0. **`COND`** runs too (W12b-3, F5): a clause-result variable assigned
across blocks is promoted to a stack slot (`alloca`/`store`/`load`, a cross-block SSA
merge) — `(COND ((ATOM 7) 11) ((ATOM 8) 22))` → 11, nested `COND` → 44.
**Symbols** run too (W13a, F6): an interned symbol is a tagged `i64` immediate, and a
bare symbol result is returned verbatim (not unboxed) — `(EQ (QUOTE A) (QUOTE A))` →
1, `(EQ (QUOTE A) (QUOTE B))` → 0, `(ATOM (QUOTE A))` → 1.
**Lambda** runs too (W13b, F7): an integer atom argument is boxed before crossing
into the lambda, and the polymorphic result is coerced at the program exit by
`__twig_lispy_to_exit_code` (a runtime tag switch) — `((LAMBDA (X) X) 5)` → 5,
`((LAMBDA (X) (CAR X)) (CONS 7 9))` → 7, `((LAMBDA (X Y) (EQ X Y)) 3 3)` → 1,
lambda-with-`COND`-body → 100/200. **LLVM is now McCarthy-complete (F1–F7)** — the
sixth backend to finish, after VM/WASM/JVM/CLR/BEAM. **Native AOT** completed too
(W14): the macOS Mach-O runtime-link gap closed (W14a — external symbols now carry
the leading-`_` C decoration), and lambda runs via one `lispy_to_exit_code` row in
each native backend's `V1_BUILTINS` (W14b) — the seventh backend.

`run_mccarthy_on_jit(source)` runs McCarthy on the **universal JIT** —
`jit-core::GenericCirJit`, the **eighth and final backend** (W15, **F1–F7**). The JIT
dispatches `call_builtin "lispy_*"` to Rust callbacks backed by the shared
`dynval-runtime` crate (the C runtime's Rust twin), with a `LispyValue` riding inside
the VM's `Value::Int` as its bit pattern — `(CAR (CONS 7 9))` → 7, `(ATOM 7)` → 1,
nested `COND` → 44, `(EQ (QUOTE A) (QUOTE A))` → 1, `((LAMBDA (X) X) 5)` → 5, and a
recursive `LABEL` → 7. **With the JIT, McCarthy 1960 LISP now runs on every LANG VM
backend (F1–F7): VM, native AOT, JIT, WASM, JVM, CLR, BEAM, LLVM.**

`run_macsyma_on_jit(source)` runs Macsyma's v0 integer subset on the same
universal JIT. It applies the shared dynamic-arithmetic lowering, then executes
typed arithmetic with generic identity `box`/`unbox` operations. The full
21-program Macsyma conformance corpus agrees across VM, JIT, WASM, CLR, JVM,
LLVM, and native AOT.

**Macsyma on real CoreCLR (VM-049, `tests/clr_real_macsyma.rs`):** `macsyma_
conformance.rs`'s CLR column runs on the **in-repo** `clr-simulator` — the
always-on conformance floor, with no external dependency. It never proved the
same emitted CIL loads and runs on a **real** .NET host, the gap VM-036 closed
for native execution. `clr_real_macsyma.rs` closes it the same way McCarthy's
`clr_real_scalar.rs` did: `compile_source_to_cil_text(Language::Macsyma, …)` →
real `ilasm` → real `dotnet`, over the identical 21-program corpus
`macsyma_conformance.rs` already agrees on (literals, all four binary ops,
precedence/chains, exact division, unary, assignment/reference, multi-statement
chains). Macsyma's lowerer always routes arithmetic through `call_builtin
"+"/"-"/"*"/"/ "`, which `iir-builtin-lowering::dynamic_arith` expands to
`unbox`/`add`/`box` **before** any backend sees it — ops the CIL text emitter
already supports for McCarthy's cons/predicate paths — so no `iir-to-cil-
bytecode::emit_il` change was needed; the gap was purely a missing test lane
plus (VM-D028, below) a CI wiring gap that silently kept the *existing*
McCarthy `clr_real_*` lane from ever running on a PR that touches only
`lang-aot`. The simulator column in `macsyma_conformance.rs` is unchanged and
remains the required, always-on conformance floor; `clr_real_macsyma.rs` only
adds a real-runtime proof on top of it, gated on `dotnet`+`ilasm` exactly like
McCarthy's real-CLR lane (skips cleanly when absent — confirmed on this
sandbox, which lacks `ilasm`; see VM-047c). A toolchain-independent
`macsyma_emits_valid_cil_text_for_full_corpus` test in the same file compiles
the whole corpus to `.il` text and asserts success unconditionally, so this
lane still exercises the real lowering path even on a host with no CLR
toolchain at all.

**VM-D028 (BUILD toolchain-declaration gap):** `lang-aot`'s BUILD file now
carries `# needs-toolchain: dotnet`. Before this, `lang-aot`'s bucket language
("rust") meant no PR touching only this crate ever set the CI `needs_dotnet`
flag, so `.github/workflows/ci.yml`'s `actions/setup-dotnet` and `ilasm`
NuGet-restore steps — both gated on that flag — never ran for such a PR. Every
CLR-real test still skipped cleanly (the tool gate itself was always correct),
but the skip meant the CLR-real column, McCarthy's included, was never actually
exercised on its own PR merge-gate CI; only a forced main-branch full build
(which sets every toolchain flag) ever proved it. Confirmed by inspecting a
recent merged PR's hosted Linux job log: `needs_dotnet=false`, and the `.NET:
$(dotnet --version)` verification line was generated but its `if` guard was
`false`, so it never ran. This is the same class of gap VM-D022 found for
Windows/Rust; the fix follows the same declarative pattern
`java-to-semantic-ir/BUILD` already uses for its own extra Python dependency.

`tests/conformance.rs` (W16) is the capstone: one shared table of **19** McCarthy
programs (F1–F7) run through **all eight backends**, each asserting the identical
integer result. The four in-process backends (VM/JIT/WASM/CLR) always run; JVM
(`java`), BEAM (`erl`), LLVM (`clang`), and native AOT (`ld`) skip gracefully when
their tool is absent. One source, eight code generators, three value models
(tagged-word / uniform-anyref / object-boxing / Erlang-terms), **one answer** — the
proof the platform is complete and uniform.

`tests/lang_matrix.rs` generalizes that idea from McCarthy to **every** language
(`LANG-PLATFORM-MATRIX`): a per-language program battery run through each non-BEAM
backend, asserted by running. The **native-AOT** column is uniformly green — all six
non-Lisp languages (Twig, Nib, Brainfuck, Dartmouth BASIC, Oct, ALGOL 60) compile to a
host executable and produce the right result (exit code for the expression languages;
stdout for the I/O languages). The **LLVM** column is green for Twig / Nib / Oct /
ALGOL 60 (exit code) and Dartmouth BASIC (stdout, via a generic `__print_i64`
runtime); Brainfuck is deferred. The **WASM** column (in-process `wasm-runtime`) is
green for Twig / Nib / Oct / ALGOL 60 (exit code) and Dartmouth BASIC (stdout — a tiny
`PrintHost` resolves the `env.__print_i64` import and captures the printed value);
Brainfuck (tape ops) is the only WASM follow-up. The **JVM** column runs on **real
`java`** (the W16 wrapper-launcher pattern) and is green for Twig / Nib / Oct / ALGOL 60
(exit code) and Dartmouth BASIC (stdout — `run_jvm` compiles an `env.BasicRuntime` host
class with `javac` and discards the entry result); Brainfuck (tape ops) is the only JVM
follow-up. The **CLR** column runs on the **real CoreCLR** (textual `.il` → `ilasm` →
`dotnet`, the CLR-real path) and is green for Twig / Nib / Oct / ALGOL 60 (exit code —
this needed `iir-to-cil-bytecode` to grow integer arithmetic + comparison opcodes) and
Dartmouth BASIC (stdout — `print_i64` → `Console.WriteLine(int32)` with an I/O-aware
launcher that discards the entry result), and Brainfuck (tape ops, v0.68.0) — the CLR
column is complete. The **VM** and **JIT** columns are generic register interpreters/JITs
over the shared IIR (`vm_core::VMCore`, `jit_core::JITCore` + `GenericCirJit`) and now run
all six languages too — **every column except BEAM is complete.**

## Stack position

```
<lang> source
   │
   ▼ <lang>-iir-compiler                  (per-language frontend)
interpreter_ir::IIRModule                  ← lingua franca
   │
   ▼ twig_aot::compile_module_to_*_executable
       (x86_64-backend / aarch64-backend  →  elf/pe/macho_object  →
        system linker)
   │
   ▼
native executable
```

The point of this crate is the **dispatch layer** at the top: pick the
right frontend based on the input file's extension or an explicit
`--lang` flag, then hand the resulting `IIRModule` to twig-aot for the
rest of the chain.

Besides native executables, `lang-aot` also exposes text/bytecode emit
pipelines — `compile_file_to_llvm_ir`, `compile_file_to_riscv32_bin`, …, and
(LANG77 / McCarthy L3b-3a) **`compile_source_to_wasm` / `compile_file_to_wasm`**.
The wasm path currently handles **scalar** programs (a polymorphic lisp
`"any"` value is concretised to `i64` for functions with no heap ops); a
scalar McCarthy `42` emits a `.wasm` whose `main` returns `i64 42`, verified by
running it on the in-repo `wasm-runtime`. Cons/symbol programs (the
boxed-`anyref` WasmGC value model) are a follow-up.

## CLI

```text
lang-aot <FILE> [-o <OUT>] [--lang <LANG>]
```

| Language | Extensions | Frontend crate | Status |
|---|---|---|---|
| Twig            | `.twig`         | `twig-ir-compiler`       | full |
| Nib             | `.nib`          | `nib-iir-compiler`       | full |
| Brainfuck       | `.bf`, `.b`    | `brainfuck-iir-compiler` + BF07 lowering pass | full — `lang-aot foo.bf` compiles end-to-end (cells live in a 30000-byte `alloc_bytes` tape; `load_mem`/`store_mem` are rewritten to `load_byte`/`store_byte` per LANG76) |
| Dartmouth BASIC | `.bas`, `.basic` | `dartmouth-basic-iir-compiler` | LET / PRINT / INPUT / IF / GOTO / FOR / NEXT / END / REM, GOSUB / RETURN, DEF FN, real and string DIM arrays, mixed numeric/string READ / DATA / RESTORE, real arithmetic and formatting, strings, general `^`, and deterministic seeded/repeatable `RND` compile and run end-to-end through all eight standard matrix backends (including `Beam`, BEAM08) |
| Oct             | `.oct`          | `oct-iir-compiler` (OCT02 phases 1–4) | full — integer subset compiles end-to-end (`fn`/`let`/`if`/`while`/`loop`/`break`, recursion).  8008 hardware intrinsics (`in`, `out`, `adc`, `sbb`, `rlc`, `rrc`, `ral`, `rar`, `carry`, `parity`) rejected cleanly with a pointer to the dedicated Intel-8008 simulator backend |
| MacroOct        | `.macrooct`     | `macrooct-iir-compiler` (PREP01 slices 1–2) | full — **Oct, plus a preprocessor, and nothing else**. `@include` / `@if` / `@else` / `@end` / `@define` (object- and function-like) are consumed by the generic `source-preprocessor` engine *before* parsing; Oct's parser grammar, type checker and `compile_ast` are reused unchanged and no backend learns anything. The 15 matrix rows are therefore not feature proofs: each is paired with the Oct source a human would hand-expand it to, and asserted to lower to **identical IIR** by `macrooct_rows_lower_to_iir_identical_to_hand_expanded_oct`. `@include` is unreachable from this harness by construction — `compile_source_to_iir` takes a source *string*, which has no directory to resolve a relative path against |
| McCarthy Lisp   | `.mcl`, `.lisp` | `mccarthy-lisp-iir-compiler` | **L3a** — the full Lisp 1.0 frontend (literals, `QUOTE`, `CONS`/`CAR`/`CDR`/`ATOM`/`EQ`, `COND`, `LAMBDA`/`LABEL` closures) produces an `IIRModule`, and **scalar** programs run end-to-end on the native AOT pipeline (`echo 42 > p.mcl; lang-aot p.mcl` → exits 42).  Symbol/cons-returning programs (e.g. `(CAR '(A B C))`) are accepted by the frontend but the native backend `BackendRefused`s them until the `dynval-runtime` value model is lowered into each backend (**L3b**) |

If `--lang` is omitted the language is inferred from the file
extension; unknown extensions get a "could not infer language" error
listing the recognised ones.

## Example

```bash
$ echo 'fn main() -> u8 { return 42; }' > hello.nib
$ lang-aot hello.nib
$ ./hello
$ echo $?
42
```

That ran a Nib source file all the way to a native executable on the
host — via the same `x86_64-backend` and `elf_object` / `pe_object` /
`macho_object` packagers Twig uses.

## Adding a new language

1. Build a `<lang>-iir-compiler` crate whose `compile_source(&str, &str)
   -> Result<interpreter_ir::IIRModule, _>` mirrors `nib-iir-compiler`
   or `brainfuck-iir-compiler`.
2. Add a variant to the [`Language`] enum and wire
   `compile_source_to_iir` to call your new frontend.
3. Add the file extension to `detect_language_from_path`.
4. Add a smoke test in `tests/end_to_end_smoke.rs` with a small program
   that compiles to a known exit code.

No backend changes needed — every frontend gets x86-64 Linux, x86-64
Windows, and ARM64 macOS for free.

## Ruby (LANG84 phase 5a)

`--lang ruby` (or `rb`, or a `.rb` file) compiles Ruby's `rb-int-puts`
subset — `puts` of `+ - * / %` integer arithmetic — with `ruby-iir-compiler`
on its default release, `3.3.6`. That frontend walks the parse tree the
generic `GrammarLexer`/`GrammarParser` build from `ruby3.3.6.tokens` and
`.grammar` (no hand-written lexer) and emits only LANG83 registry operations:
`/` is `i64_div_floor`, `%` is `i64_mod_floor`, `puts` is `print_i64`, and
`puts()` is `putchar 10`. So no backend has Ruby-specific code, and a zero
divisor stops the program the LANG83 way: the output so far, then
`Trap.DivZero`.

Twenty-eight `lang_matrix` rows declare all eight executable columns. Each
runs one case of `code/grammars/ruby/corpus/rb-int-puts/` under one release
(`Prog`'s `release` and `case` fields): the fourteen positive cases on the
default 3.3.6, and again on 3.3.5. Since phase 5b slice 2, 3.3.5 is the
representative of the one IIR-identity class `ruby-iir-compiler`'s release
sweep finds (3.3.5, 3.3.6, 3.3.7: `code/grammars/ruby/release_classes.csv`),
so these rows prove stage B for all three releases (`release_inventory.py
check --matrix`). The cases' `StdoutThenTrap` rows were the matrix's first,
which check the output written before the trap *and* the kind each column
reports (stderr on native/LLVM/JVM/CLR, `env.__trap` on WASM,
`VMError::Trap` on the VM and JIT, a caught `erlang:error` on BEAM):

```sh
cargo test -p lang-aot --test lang_matrix ruby_rows_ -- --nocapture
```

`ruby_rows_agree_with_the_host_ruby_oracle` re-checks every expectation
against a host ruby 3.3 (the compiled programs never run on it),
`ruby_rows_are_rb_int_puts_corpus_cases` ties the rows to the corpus,
`ruby_rows_run_their_corpus_case` checks that the rows are exactly the
sweep's boundary set, and
`ruby_rows_pass_the_lang83_check_on_all_nine_backends` compiles each row at
its own release and runs `check_module_for` on all nine backends.

Since phase 5b, `--lang ruby@<release>` selects any profiled release of
`code/grammars/ruby/releases.csv` exactly, through the same release API as
Perl, and the module records it in `IIRModule::release`:

```sh
lang-aot prog.rb --lang ruby@3.3.7 --emit=llvm-ir
```

| Request | Result |
|---|---|
| `ruby`, `ruby@3.3.5`, `ruby@3.3.6`, `ruby@3.3.7` | compiled on that release (`ruby` is `3.3.6`) |
| `ruby@3.3` | `UnknownRelease`, nearest inventory IDs suggested |
| `ruby@3.3.4` | `ReleaseNotAvailable` (no grammar pair: `grammar_stage none`) |
| `ruby@0.49`, `ruby@0.50` | `ReleaseNotAvailable` (a grammar pair, but no IIR profile) |

## Standard operations and compile-time refusal (LANG83)

A frontend that needs a new operation (floor division, output without a
newline, a defined trap, …) does not add a helper function or a runtime
library. It uses an operation from the LANG83 standard registry
(`interpreter_ir::op_registry::STANDARD_OPS`), and each backend lowers that
operation itself. `lang_aot::Backend` names the nine columns (`X86_64`, `Aarch64`,
`Llvm`, `Wasm`, `Jvm`, `Clr`, `Beam`, `Vm`, `Jit`). Each column maps to its
crate's `op_support` declaration.
`check_module_for(backend, &module)` runs first in every code-generation entry
point. A refused operation is therefore a typed
`LangAotError::UnsupportedOps` that names the function, the operation and the
backend's reason. It is never a miscompile:

```rust
use lang_aot::{check_module_for, Backend};

// `module` is any IIRModule. Err(UnsupportedOps) lists each refused (function, op).
check_module_for(Backend::Wasm, &module)?;
```

The IIR-level entry points `compile_iir_to_{llvm,wasm,jvm_class,cil_artifact,
cil_text,beam}` and `compile_iir_to_host_executable` compile an already-built
module. Each `compile_source_to_*` is the frontend followed by one of them.
`tests/op_conformance.rs` builds an IIR case for every registry operation. Each
`Lowered` case compiles on every code-generation backend and runs on WASM, VM,
JIT, LLVM, native and (with a JDK) the JVM. Each `Refused` case is rejected at
compile time. Output is one ordered stream on every column: `print_i64`,
`write_i64`, `putchar` and `print_str` interleave in program order.

Since LANG83 PR1b every backend lowers `write_i64` (no newline),
`i64_div_floor` / `i64_mod_floor` (floor semantics; a zero divisor traps
`Trap.DivZero`, `MIN / -1` traps `Trap.Overflow`, `MIN mod -1` is 0) and
`trap "<kind>"`. A trap flushes the output written so far before reporting its
kind; the conformance suite proves that ("print, then trap") on WASM, VM, JIT,
LLVM, native and JVM. Modules using the PR1b i64 operations keep the wide i64
value model on the JVM (they are never narrowed to `i32`). See
`code/specs/LANG83-iir-standard-operation-registry.md`.

**Perl (LANG84 phases 4a–4c).** `--lang perl` (or `pl`, or a `.pl` file)
compiles the bounded LANG81 integer `print` subset with `perl-iir-compiler` on
its default release, `5.38.0`; `--lang perl@<release>` selects any other
checked row of `code/grammars/perl/releases.csv` exactly. Perl's `print` is `write_i64`, so no backend has Perl-specific
code. Thirty-three `lang_matrix` rows declare all eight executable columns:
each runs one case of the `pl-int-print` corpus under one release (`Prog`'s
`release` and `case` fields), and the releases are the three IIR-identity
class representatives `perl-iir-compiler`'s release sweep finds (5.38.0, 1.000
and 5.003_26), which stand for all 118 checked releases. Four named tests
guard them (`perl_rows_run_their_corpus_case` ties each row to its corpus
files and to the sweep's boundary set):

```sh
cargo test -p lang-aot --test lang_matrix perl_rows_ -- --nocapture
```

`perl_rows_agree_with_the_host_perl_oracle` re-checks every expected output
against a host `perl` (the compiled programs never run on it), and
`perl_rows_pass_the_lang83_check_on_all_nine_backends` runs
`check_module_for` on all nine backends.

Release selection (LANG84 phase 4b) is the same for the library and the CLI:

```rust
use lang_aot::{compile_source_to_iir_at, Language, LanguageRequest};

let m = compile_source_to_iir_at(Language::Perl, Some("5.004_72"), "print(1);", "p")?;
assert_eq!(m.release.as_deref(), Some("5.004_72"));
// Every compile_file_to_* entry point takes a Language or a LanguageRequest.
let request = LanguageRequest::parse("perl@5.004_72")?;
```

```sh
lang-aot prog.pl --lang perl@5.004_72 --emit=llvm-ir
```

An ID outside the inventory (`perl@5.38`) is `LangAotError::UnknownRelease`
with up to five inventory IDs sharing its longest prefix; an inventoried ID
whose pair is still pending (`perl@1.001`) is `ReleaseNotAvailable`; a
release for a language without an inventory (`twig@1`) is `UnknownRelease`.
Nothing falls back to another release.

Since LANG83 PR4 every backend also lowers the overflow-checked
`i64_add_ovf`, `i64_sub_ovf`, `i64_mul_ovf` and `i64_neg_ovf`: the exact
result, or `Trap.Overflow` when it does not fit in an i64 (the hook Python's
and Ruby's integer subsets use to promote to a bignum). The conformance suite
runs them at the i64 bounds and one step past them on every executable column.
The JVM wide-model evidence for ops is now derived from the registry: every Op
with an `i64` operand type keeps its module on `long`.

LANG83 PR6a gave every backend a shortest round-trip digit core:

- the native runtime, LLVM and WASM carry a Burger–Dybvig core;
- the JVM, CLR and BEAM read their host's shortest formatter;
- the VM and JIT use Rust's formatting, with ties corrected to even.

There is no shared helper library. PR6a used the cores in two float writers,
`write_f64_py` and `write_f64_js`, which printed Python's `repr` or
JavaScript's `String(x)` (`1e+16` vs `10000000000000000`, `-0.0` vs `0`,
`inf` vs `Infinity`). LANG83 PR7e removed them: the IIR names no source
language, so each compiler lays a float out itself, in a module-local helper
(python-iir-compiler's `__py_write_float`, javascript-iir-compiler's
`__js_write_number`), and every backend refuses a module that still calls a
writer. The conformance suite keeps PR6a's 90-value table, checked against
host `python3` and `node`, as the oracle: it prints the table through those
two helpers on every executable column (BEAM compiles the finite rows). No
builtin a VM or JIT harness registers may name a language either.

Since LANG83 PR6c the eight IEEE backends lower `f64_add`, `f64_sub`,
`f64_mul`, `f64_div` and `f64_neg`, which never trap (`1/0` is `Infinity`,
`0/0` is `NaN`, `-0` survives), and all nine lower `f64_signbit` (0/1). BEAM
refuses the arithmetic at compile time with `UnsupportedOps`, because an
Erlang float has no infinities or NaN. The conformance suite runs the IEEE
edge table, the sign bit and an aliased-destination case on every executable
column.

Since LANG83 PR7b all nine backends lower the language-neutral float
primitives `f64_class`, `f64_digits` and `f64_exp10`: a float's class and its
shortest round-trip digits as integers, from the per-backend PR6a core. The conformance suite prints all three for the 90-value table
(host `python3`'s `repr` split at the digits) on every executable column; BEAM
runs the finite rows. A registry Op with an `f64` operand also keeps a JVM
module on the wide model.

## Limitations

- **Host-targets-host only.** Same V1 policy as `twig-aot`.  Use the
  `twig-aot --target= --emit-object` workflow for cross-OS object
  emission.
- **BF backend gap.** `brainfuck-iir-compiler` emits IR ops
  (`load_mem`, `store_mem`, `putchar`, `getchar`, …) that the x86_64
  and aarch64 AOT backends don't lower today.  The dispatch layer here
  correctly produces the IIR, but compilation to executable fails at
  the backend step.  Extending the backends to support these ops is a
  separate follow-up.
- **No `--target` / `--emit-object` flags yet.** `lang-aot`'s CLI is
  intentionally minimal in V1.  Cross-OS support will land alongside
  multi-language `--emit-object` once we have a story for cross-host
  runtime archives.

### Non-ALGOL matrix CI coverage (VM-024)

### Running the language matrix

`lang_matrix` is **not** part of per-PR CI
([#22957](https://github.com/adhithyan15/coding-adventures/issues/22957)): the
package BUILD does not run it. Run it locally before pushing a change that could
move a backend's behaviour. From the repository root:

```sh
code/scripts/lang-matrix-local.sh          # the reviewed filtered set
code/scripts/lang-matrix-local.sh --full   # every test in the target
code/scripts/lang-matrix-local.sh --only matrix_every_proven_cell_agrees
```

The script needs `cargo`, `cc`, `clang`, a JDK (Temurin 21 with `JAVA_HOME` set
enables the helper cache), `dotnet` plus `ilasm`, `erl`, and the `node`, `ruby`,
`perl` and `python3` oracles. It lists whatever is missing and stops; pass
`--allow-missing` to run anyway, knowing those columns are skipped.

The same filtered set runs on pushes to `main` (and on demand) in
`.github/workflows/iir-main-reconcile.yml`, which reports a failure on a
tracking issue and blocks nothing. The script holds the filter list, and
`build_filter_inventory_matches_intended_test_set` compares it with libtest's
compiled listing, including tests that match the historical substring
selectors. Add a new matrix test to the script in the same commit.

Each row executes its declared backends, with counts of programs, executed cells,
and absent-tool skips. Compilation, linking, runtime and result errors fail;
a detected toolchain cannot silently skip. The single-cell diagnostics remain
available.

The script enables a narrow
Temurin 21 profile for its JVM host helpers. The harness compiles each of its two
constant helper classes once per test process, then copies immutable class bytes
into each program's private temporary directory. Every program still runs in a
fresh JVM with its own classpath and stdin; custom Java option or classpath
settings keep the original direct per-case compiler path.

On the Linux Temurin 21 comparison recorded 2026-11-29, the same 76 exact
`lang_matrix` tests reported 801.44 seconds before the cache and 368.04 seconds
after it (54.08% less test time). This is one filtered-group measurement, not
the full package or workflow wall time. The accompanying full-matrix run
exercised 5,214 proven cells and skipped 2,472 because this host lacked clang,
.NET/ilasm, and Erlang; it does not establish those optional backend cells.

`tests/lang_matrix.rs`'s `feature_coverage_doc_counts_match_programs_source`
(VM-061) pins `../../specs/LANG-VM-FEATURE-COVERAGE.md`'s per-frontend row
and declared-cell counts against a live count over `PROGRAMS` for every
non-ALGOL language with rows there, plus a zero-rows check for
`McCarthyLisp`/`Macsyma` (dedicated capstones instead). Adding or removing a
row for one of those languages without updating both the test's expected
tuple and the doc's matching row fails this test.


The VM-047a INSPECT tallying corpus compares ALL, CHARACTERS and LEADING with
frontend oracle output and the seven standard LANG matrix backends. It observes
nonzero counters, zero matches, padded field widths and reassigned items.
These ASCII proofs do not establish replacement or BEFORE/AFTER region parity.


VM-047b extends the ASCII INSPECT corpus to replacement: ALL, LEADING,
CHARACTERS, first-match priority and non-rechaining multi-item rules. Five
programs compare complete output with the oracle and seven standard backends;
BEFORE/AFTER regions remain a separate proof slice.


VM-047c promotes the already-implemented single-region BEFORE/AFTER window to
the seven standard backends: TALLYING FOR ALL narrowed BEFORE a delimiter,
TALLYING narrowed AFTER a delimiter, REPLACING ALL narrowed BEFORE a
delimiter, REPLACING narrowed AFTER a delimiter, and BEFORE/AFTER used
together across the independently-regioned TALLYING/REPLACING halves of one
combined `INSPECT` statement. Each pair also observes the ISO not-found
asymmetry: an absent BEFORE delimiter covers the WHOLE source, an absent
AFTER delimiter covers an EMPTY region.


VM-057 adds a seven-backend cell for `STRING S DELIMITED BY SIZE INTO S`: the
sole sending field is also the receiver, so the frontend's own register (not a
temporary) is both source and destination of the truncating reshape. Expects
`S` unchanged; this is the real COBOL construct that reaches WASM
`str_slice`'s destination-aliases-source lowering path.

**Macsyma on BEAM (VM-038):** `macsyma_conformance.rs` now executes the
same 21 integer/assignment programs on real Erlang and compares full signed
results. `macsyma_beam_corpus` also checks compilation without Erlang; runtime
execution explicitly skips only when the tool is absent. Detected-tool failures
fail the test. The BUILD declares the Elixir toolchain because hosted CI installs
Erlang through setup-beam. Symbolic-result parity remains a separate work item.

FLOW-MATIC EOF support (VM-039a): `input_more()` uses a non-consuming stdio
peek alongside `input_i64`. The native/LLVM input stream proof includes empty
input and repeated EOF reads; this does not change existing integer parsing.

FLOW-MATIC WASM EOF (VM-039b): modules using `input_more` import
`env.__input_more() -> i64`. Hosts must return 1 when input remains and 0
at EOF without consuming the next field. The peek and `env.__input_i64`
reader must share the same input stream; repeated peeks must be stable.
The matrix exercises the four native/LLVM input programs on WASM as well.

#### Miri on `gc-core`

The main-only workflow `.github/workflows/iir-main-reconcile.yml` also runs
`gc-core`'s tests under Miri
([#22809](https://github.com/adhithyan15/coding-adventures/issues/22809)), and
reports to the same tracking issue. It is not part of per-PR CI. Run it locally
before pushing a change to `gc-core`:

```sh
code/scripts/miri-gc-core.sh   # set CARGO_TARGET_DIR to build elsewhere
```

It needs the pinned nightly with the `miri` and `rust-src` components, and
prints the install command if any of them is missing.

### Portable input EOF on JVM

`input_more` calls `env.BasicRuntime.inputMore()J`: return 1 when a byte
remains and 0 at EOF, without consuming it. The host must share its stream
with `readLong()J` and `readLine()Ljava/lang/String;`; I/O errors must fail
rather than report EOF. The LANG matrix supplies this host and executes four
FLOW-MATIC input/EOF cases, including a zero-filled partial record.

### Portable input EOF on real CoreCLR

The textual CIL emitter supports `input_more` using the same Console reader
as numeric and string input. Peeks do not consume data; EOF returns zero.
Numeric reads return zero at EOF or for malformed/out-of-range input, using
Int32 or Int64 according to the destination. I/O exceptions propagate.
Four FLOW-MATIC input/EOF cases execute through ilasm and dotnet in the LANG
matrix. This proof does not extend the encoded CIL simulator input surface.

### Portable input EOF on VM and JIT

The LANG matrix registers `input_more` on VMCore and both JIT tiers, sharing
the byte queue consumed by numeric and string input. Peeking returns 1 while
bytes remain and 0 at EOF, without consuming input. The four FLOW-MATIC
input/EOF programs cover all seven standard columns. The JIT matrix uses its
normal interpreter/compiled pipeline; a separate direct test explicitly
compiles and executes the peek callback to prove the compiled path too.

### Twig's value rules on VM and JIT (#18470, #18493)

The LANG matrix runs `iir-builtin-lowering::lower_lisp_for_vm` on every Twig
module before VMCore sees it. TW00 truthiness (only `#f` and nil are false, so
`(if 0 1 2)` is 1), `not`, `number?`, `symbol?`, `boolean?`, `list?`, a
`null?` that is `#f` for 0, and dynamic `/` / `quotient` / `remainder` /
`modulo` are written as IIR over the `dyn_*` primitives vm-core lowers; nil
and symbols are `Value::Null` and `Value::Symbol`, not integers. Other
languages are not touched (their branch on 0 must still jump). A `Null`
result exits 0. NativeAot, LLVM and WASM still take the else branch of
`(if 0 1 2)`, because a raw 0 reaches them untagged (LANG85 §5.5).

### Encoded CLR call validation (VM-060a)

The focused `mccarthy_encoded_clr_corpus_executes` conformance test executes
all 19 McCarthy corpus programs in clr-simulator without external tools. It
protects internal MethodDef call/return behavior while the simulator refuses
unsupported call token tables. No host input execution is claimed.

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

### COBOL signed/algebra on BEAM (VM-040)

Four more COBOL programs execute on real BEAM: signed numeric overpunch
(`SUBTRACT` into `S9(2)`, DISPLAY overpunches the negative units digit),
alphanumeric MOVE + comparison, `COMPUTE` exponentiation and nested `COMPUTE`
division at the scale-12 intermediate precision the oracle uses. Twelve of 58
COBOL rows now declare BEAM, for 418 cells.

This probe found and fixed two `iir-to-beam`/`ir-to-beam` defects, both bounded
to this slice before promotion:

- **`str_slice` was unsupported.** The alphanumeric MOVE's truncating reshape
  is the first COBOL BEAM row to emit `str_slice` (every prior row's DISPLAY
  formatting used only `str_const`/`str_concat`/`putchar`). It now lowers to
  `lists:sublist(List, start+1, end-start)` via `call_ext`, registered with the
  liveness pass and staged through scratch registers exactly like
  `store_byte`/`array_set` (`iir-to-beam` 0.9.0).
- **Large positive `const` literals could silently come back negative.** The
  nested-division row's scale-12 intermediate multiplies a literal by
  `10^12`; `2 * 1_000_000_000_000`'s minimal 5-byte magnitude has its leading
  byte's high bit set, and the compact-term encoder's "Large form" was
  stripping down to that magnitude the same way regardless of the operand's
  signed/unsigned tag — corrupting it into a large negative number when read
  back as two's complement. Fixed in the shared BEAM bytecode encoder
  (`ir-to-beam` 0.3.0); see that crate's changelog for the byte-level
  explanation. All 12 Oct, 26 Nib and the eight already-declared COBOL BEAM
  programs pass again after the fix.

Remaining COBOL features still require individual execution proofs.

### COBOL condition-name/EVALUATE on BEAM (VM-040)

Four more COBOL programs execute on real BEAM: a level-88 condition-name
`IF`, a level-88 multi-value/THRU-range condition-name (folding `cmp_eq`
with `and`/`or`), `SET condition-name TO TRUE`, and a symbolic `>=`
relational. All four reuse `cmp_*`/`const`/branch lowering already proven by
earlier COBOL BEAM rows, so no backend change was needed. Sixteen of 58
COBOL rows now declare BEAM, for 422 cells. Remaining COBOL features
(character/EVALUATE cascades further in the corpus, reference modification,
STRING SIZE/delimiters, pointer/overflow) still require individual
execution proofs.

### Brainfuck on BEAM (VM-042/VM-D031) — correcting a stale exclusion

Three of Brainfuck's six matrix rows now declare BEAM. This was previously
filed as "pin Brainfuck's intentional BEAM exclusion" — but that premise was
stale: `iir-to-beam`'s `:atomics`-backed `alloc_bytes`/`store_byte`/
`load_byte` (added by an earlier, unrelated PR explicitly to unblock
Brainfuck's mutable tape) already made tape mutation and `.` work, and nobody
had gone back to actually try it. A real `erl` probe found the three non-input
rows execute correctly with **no backend code change**, through the exact
same lowering every other byte-tape/array BEAM program already used.

BEAM09 also proves the three STDIN rows (`,+.`, `,.,.`, `,[.,]`) on real
Erlang. All six Brainfuck rows now declare eight columns (48 cells). The
harness starts Brainfuck with `-kernel standard_io_encoding latin1` to preserve
raw bytes on modern OTP. Separate raw-output tests cover every byte 0..255,
repeated EOF returning zero, and live tape state across input calls.

### COBOL boolean/EVALUATE on BEAM (VM-040)

Four more COBOL programs execute on real BEAM: a compound `(N > 1 OR N > 9)
AND N < 8` condition (folding `cmp_*` booleans with bitwise `and`/`or`), a
`NOT (N < 3 OR N > 9)` negated group (the first COBOL BEAM row to emit
`xor`), an `EVALUATE` case statement, and an `EVALUATE` with a multi-value/
THRU-range `WHEN`. All four reuse `cmp_*`/`and`/`or`/`xor`/branch lowering
already proven by earlier COBOL BEAM rows, so no backend change was needed.
Twenty of 58 COBOL rows now declare BEAM, for 426 cells. Remaining COBOL
features (alphanumeric EVALUATE subjects, reference modification, STRING
SIZE/delimiters, pointer/overflow) still require individual execution
proofs.

### COBOL string ops/reference modification on BEAM (VM-040)

Four more COBOL programs execute on real BEAM: an alphanumeric `EVALUATE`
subject with a `THRU`-range `WHEN` (the first COBOL BEAM row to fold a
`str_cmp`-derived range with `and`), and three reference-modification rows —
literal bounds with an omitted length, live computed indices, and computed
slices driving both an `IF` comparison and an `EVALUATE` subject. All four
reuse `str_cmp`/`str_slice`/`and`/branch lowering already proven by earlier
COBOL BEAM rows, so no backend change was needed. Twenty-four of 58 COBOL
rows now declare BEAM, for 430 cells. Remaining COBOL features (STRING
SIZE/delimiters, pointer/overflow) still require individual execution
proofs.

### COBOL reference-modification MOVE and out-of-range trap on BEAM (VM-040)

Four more COBOL programs execute on real BEAM: a constant reference-
modification MOVE that pads and truncates into differently-sized receivers, a
runtime MOVE that refits using a live computed slice length, and two computed
reference modifications that must fail closed (a runtime `end` past the
item's width; a runtime `start` of zero after the 1-based → 0-based
conversion). The two trap rows exposed a real `iir-to-beam` defect: `str_slice`
lowered straight to `lists:sublist/3`, which does not itself enforce the
documented bounds-check contract (trap when `start < 0 || end < start || end
> length(source)`) — an in-range `start` with an out-of-range `end` silently
truncated instead of trapping. `str_slice` now checks all three predicates
explicitly and raises before `sublist` ever runs (see `iir-to-beam`'s
CHANGELOG 0.9.2). This is also the first COBOL BEAM row to reach `Expect::Trap`
on this backend, so `run_beam` (this crate's own matrix runner) gained the
same `Err`/nonzero-exit-means-`Trapped` handling every other backend's runner
already had. Twenty-eight of 58 COBOL rows now declare BEAM, for 434 cells.
Remaining COBOL features (STRING SIZE/delimiters, pointer/overflow) still
require individual execution proofs.

### COBOL STRING SIZE/delimiter on BEAM (VM-040)

Four more COBOL programs execute on real BEAM: three `STRING ... DELIMITED
BY SIZE` rows (item padding/truncation into differently-sized receivers, a
short-receiver truncate paired with an exact-fill receiver, a changed source
re-read by a second `STRING` into the same receiver) and one `STRING ...
DELIMITED BY ","` row — the first COBOL BEAM row to reach a per-character
delimiter scan. That scan (`cobol-iir-compiler::emit_prefix_before_delim`,
shared with `UNSTRING`) reads a field via `str_len`/`str_index`/`str_slice`,
and `str_len`/`str_index` had no BEAM lowering at all before this slice —
added via `erlang:length/1` and `lists:nth(idx+1, source)` respectively (see
`iir-to-beam`'s CHANGELOG 0.9.3). Thirty-two of 58 COBOL rows now declare
BEAM, for 438 cells. Remaining COBOL features (UNSTRING, pointer/overflow,
base INSPECT TALLYING/REPLACING, the VM-047c BEFORE/AFTER region forms, and
the VM-057 STRING self-move edge case) still require individual execution
proofs.

### COBOL UNSTRING/delimiter on BEAM (VM-040)

Four more COBOL programs execute on real BEAM: one more `STRING ...
DELIMITED BY delim` row (an item delimiter stops a sender at its first
match, even when another follows) and three `UNSTRING` rows (truncating/
padding fields with no remainder carried into the last receiver; leading/
consecutive delimiters producing space-filled empty receivers; an item
delimiter with source exhaustion leaving later receivers untouched). All
four compile through the same `emit_prefix_before_delim`/`emit_unstring`
scan loops as the previous slice — `str_len`/`str_index`/`str_slice`/
`str_concat`/`cmp_*`, every one already lowered for BEAM — so no
`iir-to-beam` change was needed; all four passed real `erl` execution on the
first probe. Thirty-six of 58 COBOL rows now declare BEAM, for 442 cells.
Remaining COBOL features (pointer/overflow, base INSPECT TALLYING/REPLACING,
the VM-047c BEFORE/AFTER region forms, and the VM-057 STRING self-move edge
case) still require individual execution proofs.

### COBOL INSPECT TALLYING/REPLACING on BEAM (VM-040)

The remaining 22 undeclared COBOL BEAM rows split into four distinct
families rather than one homogeneous tail: 8 pointer/overflow rows
(`STRING`/`UNSTRING` `WITH POINTER` and `ON OVERFLOW`/`NOT ON OVERFLOW`), 8
base `INSPECT TALLYING`/`REPLACING` rows, 5 VM-047c `BEFORE`/`AFTER` region
rows, and 1 VM-057 STRING self-move edge case. Investigating each found every
family's IIR already compiles through ops long proven on BEAM (`str_len`/
`str_index`/`str_slice`/`str_concat`/`cmp_*`/`and`/`or`/`const`/`add`/`sub`/
`mov`/`jmp*`/`label`), and — specifically checking VM-057's single row for
the WASM-shaped destination-aliases-source hazard that produced the original
VM-057/VM-D032 discoveries — `iir-to-beam`'s `str_slice` lowering already
stages its source operand into a scratch register before ever overwriting
the destination register, so that hazard does not recur here even though
`iir-to-beam` also maps one x-register per variable name.

Selected the base `INSPECT TALLYING`/`REPLACING` family as the lowest-risk of
the four (no op combination here is novel to BEAM, unlike pointer/overflow's
first-time chained `str_slice`/`str_concat` overlay). Four more COBOL
programs execute on real BEAM: `TALLYING FOR ALL`, `TALLYING FOR
CHARACTERS`, `TALLYING FOR LEADING` and `REPLACING ALL`, all compiling
through `emit_inspect_tallying`/`emit_inspect_replacing`/
`emit_inspect_region_window` — every op already lowered for BEAM, so no
`iir-to-beam` change was needed; all four passed real `erl` execution on the
first probe. Forty of 58 COBOL rows now declare BEAM, for 446 cells.
Remaining COBOL features (pointer/overflow, four more base INSPECT
TALLYING/REPLACING rows, the VM-047c BEFORE/AFTER region forms, and the
VM-057 STRING self-move edge case) still require individual execution
proofs.

### COBOL pointer/overflow on BEAM (VM-040)

Re-verified from source (a brace-balanced scan of `PROGRAMS` restricted to
`Language::Cobol60`) that the 8 pointer/overflow rows are exactly indices
36-43, immediately preceding the base `INSPECT TALLYING`/`REPLACING` family
promoted above — the prior slice's count held exactly. Read
`cobol-iir-compiler`'s `emit_string`/`emit_unstring`/
`emit_string_pointer_overlay` end to end before probing: the shared overlay
helper chains THREE `str_slice` calls (the receiver's untouched head, the
overlay content actually placed, and the receiver's untouched tail) and TWO
`str_concat` calls to stitch them back together, with the overlay's start
position, the room remaining to the receiver's end, and how much of the
source actually fits all computed at run time from a live `PIC 9` pointer
item — the first COBOL BEAM row to chain multiple `str_slice`/`str_concat`
calls through one helper over fully run-time-computed bounds, rather than a
single call with a run-time bound (VM-D032's case) or a compile-time-known
one. Confirmed by direct register-flow reading that the receiver register is
only ever written once, at the very end (after both reads of its prior value
have already landed in separate registers), so no VM-057-shaped aliasing
hazard exists here either.

All eight programs — four `STRING ... WITH POINTER` cases (in-range,
exact-fit, partial-transfer-then-overflow, zero-pointer) and four
`UNSTRING ... WITH POINTER` cases (mid-field start, exhaustion, past-end
pointer, trailing-delimiter overflow) — passed real `erl` execution on the
first probe; no `iir-to-beam` defect was found and no production code
changed. Unlike the four-row-at-a-time COBOL BEAM slices, this promotion
covers the full 8-row family in one slice, since it is a naturally
self-contained unit and was the specific family flagged as the best
remaining candidate to expose a real defect. Forty-eight of 58 COBOL rows
now declare BEAM, for 454 cells. Remaining COBOL features (four more base
INSPECT TALLYING/REPLACING rows, the VM-047c BEFORE/AFTER region forms, and
the VM-057 STRING self-move edge case) still require individual execution
proofs.

### Remaining base INSPECT on BEAM

`portable_text_stdout_cobol_beam_inspect_remaining` executes four COBOL
programs on real Erlang: LEADING, CHARACTERS (including field padding),
no replacement rechaining and first matching replacement clause. These
raise COBOL BEAM coverage to 52 of 58 rows, or 458 declared backend cells.
The six remaining rows cover region boundaries and STRING self-move.

## COBOL BEAM region and self-move coverage

Six existing programs now declare BEAM after real Erlang execution: STRING
self-move, BEFORE/AFTER tallying and replacement with absent delimiters,
and independent tally/replace regions in one statement. A focused probe
pins program identities and exact stdout. All 58 COBOL corpus rows now
declare eight backends (464 cells); full language support and single-phrase
BEFORE/AFTER intersection remain outside this coverage claim.

### Dartmouth BASIC pure-string family on BEAM (VM-040)

With COBOL's BEAM tail complete, a reprioritization audit found Dartmouth
BASIC was the only non-ALGOL frontend with zero declared BEAM rows, despite
"BASIC f64/I/O" naming it in VM-040's original scope from the start. The
reason: `iir-to-beam` has no `f64` lowering at all, and BASIC's `BA7-1b`
change routes every scalar numeric value — even an integer-spelled literal —
through the shared `f64` value track, so its `__basic_print_real` family of
helpers (unconditionally emitted into every compiled module) poisons
whole-module BEAM validation for nearly the entire 51-row corpus.

Exactly 18 rows are purely string-valued — string literals/variables, `+`
concatenation, `=`/`<>`/`<`/`>` comparison, `IF`/`GOTO` control flow, and no
numeric `PRINT`/`LET`/`FOR`/`INPUT` anywhere in source — so no float `const`
is ever emitted and they compile through `iir-to-beam` unchanged. All 18 now
declare `Beam` and execute correctly on real Erlang with byte-identical
stdout to every other backend (`portable_text_stdout_dartmouth_basic_beam_strings`,
357 → 375 declared BASIC cells). The remaining ~28 numeric rows need new
`iir-to-beam` float-op lowering — its own properly scoped item, not a
same-day promotion — and the 5 `INPUT` rows need the still-unscoped BEAM
host-input design (VM-060b), shared with FLOW-MATIC's 4 blocked `INPUT`/EOF
rows. See `code/specs/LANG-VM-NON-ALGOL-BACKLOG.md` (VM-D033) for the full
investigation.

### BEAM host input (BEAM07) — VM-060b resolved

The two blockers named above are both closed. `run_beam` never piped a
program's declared stdin to the spawned `erl` process at all before this
slice — every other subprocess backend (native/LLVM/JVM/CLR) already did
via `output_with_stdin`; `run_beam` now does the same. `iir-to-beam` gained
BEAM lowering for `call_builtin "input_i64"`/`"input_str"`/`"input_more"`:
a consuming line read (`io:get_line/1` then `string:to_integer/1`/
`string:trim/3`, confirmed as genuine `call_ext`s on real `erl`, never
guard BIFs) for BASIC `INPUT`/`INPUT A$`, and a one-line lookahead cached
in the process dictionary for FlowMatic `READ-ITEM`'s EOF peek (real `erl`
has no byte-level peek primitive the way C's `ungetc` does). Full research
and the two pre-existing framework bugs found along the way (both
confirmed via genuine real-`erl` access-violation crashes, not assumed):
`code/specs/BEAM07-beam-host-input.md`.

All 5 Dartmouth BASIC `INPUT` rows and all 4 FLOW-MATIC `READ-ITEM`/EOF
rows now declare `Beam`, each proven against real `erl` with its declared
stdin piped through before promotion
(`portable_text_stdout_dartmouth_basic_beam_input`,
`portable_text_stdout_flow_matic_beam_read_item_and_eof`). Dartmouth BASIC
now declares 50 of 51 rows on `Beam` (only `RND`/VM-018 remains).
FLOW-MATIC now declares all 8 of 8 rows on `Beam`. Combined with Twig,
COBOL-60, Nib, Oct and Brainfuck's own fully-proven rows, this closes
every non-ALGOL BEAM gap in `LANG-VM-NON-ALGOL-BACKLOG.md` except `RND`.

### `RND` on BEAM (BEAM08) — VM-018 resolved, non-ALGOL BEAM matrix complete

`RND` turned out not to need a new design at all: its frontend-emitted
`__basic_rnd` helper shares its Park–Miller seed through the same
`global_store`/`global_load` module-global substrate every other
module-level BASIC/COBOL/Twig variable already uses. Its trap
(`{badarith,[{erlang,'*',[undefined,...]}]}`) was caused entirely by
`global_store`'s pre-existing `erlang:put/2`-via-`gc_bif2` bug — the exact
class BEAM07 fixed for its own new `put/2` usage but deliberately left
unfixed in `global_store` itself, filed as
[#15332](https://github.com/adhithyan15/coding-adventures/issues/15332).
Converting `global_store` to `call_ext` (mirroring BEAM07's fix exactly)
closed both the issue and `RND` in one change — no new IIR op, no new
BEAM opcode, no frontend change. Full research and decision:
`code/specs/BEAM08-rnd-beam-support.md`.

`RND` now declares `Beam`, proven against real `erl`
(`portable_text_stdout_dartmouth_basic_beam_rnd`) with the exact
Park–Miller sequence every other standard backend already proves
(`22`, `85032`, `85032`, `601352`). **Dartmouth BASIC now declares all
51 of 51 rows on `Beam`.** Later BEAM09 closed Brainfuck's input rows too.
For current counts, use `LANG-VM-FEATURE-COVERAGE.md`; the older figures in
this section describe BEAM08's merge point.

### Sparse ALGOL arrays on BEAM (BEAM11)

`tests/beam_array_len.rs` executes six existing ALGOL matrix sources that
copy sparse real or string arrays by value on real Erlang. BEAM11 makes an
unwritten in-range source cell read as `0.0` or the empty string; before the
repair, all six copies trapped at that read. ALGOL's BEAM matrix declarations
remain with the separate ALGOL completion track.

## [0.348.0] - 2026-09-19 - VM-058 INSPECT region intersection

Add an INSPECT two-boundary tally row after execution on all eight backends. COBOL now declares 59 rows / 472 cells; non-ALGOL declares 211 rows / 1688 cells.


### Opt-in strict encoded CLR source API (CLR14)

`compile_source_to_typed_cil_artifact(language, source, name)` passes the
frontend's unmodified IIR to strict scalar lowering. Twig `(+ 2147483647 1)`
executes as `Int64(2147483648)` when the complete artifact is loaded into the
CLR simulator. Acceptance depends on the actual IIR: dynamic helper boundaries,
McCarthy `ref<any>` and Nib narrow types remain unsupported, and the CLR01
out-of-i32 literal gate remains in force. No type inference or fallback occurs.
The default encoded API, CLI and textual result ABI retain their behavior.

## Python on every backend (LANG84 phase 7a)

`--lang python` (or `py`, or a `.py` file) compiles the `py-int-print`
subset: `print(<expr>)` and `print()` over decimal integers, parentheses,
unary `+`/`-` and `+ - * // %`. It goes through
`python_iir_compiler::compile_source_at` on the frontend's default release,
3.13.16. The compiler walks the tree that the generic
`GrammarLexer`/`GrammarParser` build from `python3.13.16.tokens` and
`.grammar`, and emits only LANG83 registry ops:

| Python | IIR |
|---|---|
| `a + b`, `a - b`, `a * b`, `-a` | `i64_add_ovf`, `i64_sub_ovf`, `i64_mul_ovf`, `i64_neg_ovf` (PR4) |
| `a // b`, `a % b` | `i64_div_floor`, `i64_mod_floor` |
| `print(a)`, `print()` | `print_i64`, `putchar 10` |

No backend has Python code. Python's ints are unbounded and these are
`i64`. Where CPython would print a bigger int, the program prints what it
has so far and stops with `Trap.Overflow`: a stated divergence, with bignum
promotion left for later. A zero divisor stops it with `Trap.DivZero`, like
`ZeroDivisionError`.

One hundred `lang_matrix` integer Python rows declare all eight executable columns:
every accepted case of `code/grammars/python/corpus/py-int-print/` on the
default 3.13.16 (eighteen), and, since phase 7b slice 2, every case each
IIR-identity class representative of `python-iir-compiler`'s release sweep
accepts: 3.0a1 (seventeen; it refuses `int_underscores`, and its class also
holds 3.5.10) and 3.6.0 (eighteen; its class also holds 3.12.3, 3.13.16,
3.11.17 and 3.16.0a1). Since phase 7c the Python 2 corpus
(`corpus/py2-int-print/`) runs on its two class representatives: 2.2
(twenty-three; its class also holds 2.4) and 2.6 (twenty-four, including
the PEP 3127 `0o`/`0b` case; its class also holds 2.7.18). So they prove
stage B for all eleven releases (`release_inventory.py check --matrix`),
and `python_rows_run_their_corpus_case` checks that they are exactly the
sweep's boundary set in `code/grammars/python/release_classes.csv`. Nine
cases are `StdoutThenTrap` rows, which check the output written before the
trap *and* the kind each column reports. LANG79's
float pilot (`python_iir_compiler::compile_source`) is a separate API and is
not reachable from `lang-aot`.

**Floats (phase 7c slice 3).** On 3.5.10 and later (the `py3` profile) the
same entry point also compiles `py-float-print`: float literals, `/` as true
division and `int`/`float` mixing, printed as Python `repr`:

| Python | IIR |
|---|---|
| `1.5`, `.5`, `1e16` | `const x : f64` |
| an `int` operand of a float op | `int_to_real` |
| `+ - *` with a float, `/` | `f64_add`, `f64_sub`, `f64_mul`, `f64_div` (PR6c, IEEE, never trap) |
| `/` by a known `±0` | `trap "Trap.DivZero"` before the division |
| `-a` (float) | `f64_neg` |
| `print(a)` (float) | `call __py_write_float, a`, `putchar 10` |

38 rows run `code/grammars/python/corpus/py-float-print/` on 3.13.16 and
on its two class representatives, 3.6.0 and 3.5.10 (which refuses `_` in
a float). The five literal-only rows declare all eight columns; the other
33 declare `IEEE_COLUMNS`, because BEAM refuses the `f64_*` arithmetic at
compile time (`UnsupportedOps`).

Since LANG83 PR7c-py, `repr` is a function the compiler writes into the
module, `__py_write_float`, built from the PR7b primitives `f64_class`,
`f64_signbit`, `f64_digits` and `f64_exp10` plus integer helpers and
`putchar`; it replaced the `write_f64_py` builtin, which LANG83 PR7e
removed from every backend. A module that prints no
float carries none of it. BEAM lowers the helpers, so only the arithmetic
decides a row's columns (`python_float_prints_lower_on_beam_once_the_arithmetic_is_gone`).
On the JIT, the two call-free helpers compile and write every significant
digit; `main` calls the helper, and the generic JIT has no `call`
bytecode, so `main` runs on its interpreter tier.

Since phase 7b, `--lang python@<release>` selects any profiled release of
`code/grammars/python/releases.csv` exactly, through the same release API as
Perl and Ruby, and the module records it in `IIRModule::release`:

```sh
lang-aot prog.py --lang python@3.0a1 --emit=llvm-ir
```

| Request | Result |
|---|---|
| `python`, `python@3.0a1`, `python@3.5.10`, `python@3.6.0`, `python@3.11.17`, `python@3.12.3`, `python@3.13.16`, `python@3.16.0a1` | compiled on that release (`python` is `3.13.16`) |
| `python@2.2`, `python@2.4`, `python@2.6`, `python@2.7.18` | compiled on that release as Python 2 (`py2-int-print`: `print 010 / 3`) |
| `python@3.13` | `UnknownRelease`, nearest inventory IDs suggested |
| `python@3.12.2` | `ReleaseNotAvailable` (no grammar pair: `grammar_stage none`) |

## JavaScript on every backend (LANG84 phase 6e)

`--lang javascript` (or `js`, or a `.js` file) compiles the `es-number-log`
subset: `console.log` of up to three numbers, with number literals (decimal,
radix, separators where the edition has them), parentheses, unary `-`,
`+ - * /` and top-level `let`/`const`. It goes through
`javascript_iir_compiler::compile_source_at`, which walks the CST that the
generic `GrammarLexer`/`GrammarParser` build from one edition's
`es<edition>.tokens`/`.grammar`, and emits only LANG83 registry ops:

| JavaScript | IIR |
|---|---|
| number literal | `const` (`f64`) |
| `a + b`, `a - b`, `a * b`, `a / b`, `-a` | `f64_add`, `f64_sub`, `f64_mul`, `f64_div`, `f64_neg` (PR6c, IEEE, never a trap) |
| `console.log(a, b)` | `call __js_write_number, a`, `putchar 32`, `call __js_write_number, b`, `putchar 10` |
| `-0` | `putchar 45` behind `cmp_gt (f64_signbit x) (f64_class x)` |
| reading an undeclared name, or a `let` before its declaration | `trap "Trap.Unbound"` (the neutral kind for an unbound name; LANG83 PR7d) |

No backend has JavaScript code. Since LANG83 PR7c-js, `String(x)` is a
function the compiler writes into the module, `__js_write_number`. It is built
from the PR7b primitives `f64_class`, `f64_signbit`, `f64_digits` and
`f64_exp10`, plus integer helpers and `putchar`; it replaced the
`write_f64_js` builtin, which LANG83 PR7e removed from every backend. `1 / 0` is `Infinity` and `0 * -1` prints `-0` on
every IEEE column. BEAM floats cannot hold an infinity or a NaN, so BEAM
refuses the `f64_*` arithmetic at compile time with `UnsupportedOps`, which
LANG84 stage B allows. Nothing else is refused (the `-0` class test and the
helpers lower there), so a module without arithmetic runs on BEAM too.

Thirty-eight `lang_matrix` rows run every accepted case of
`code/grammars/ecmascript/corpus/es-number-log/` on es2016 and es2021, the two
IIR-identity class representatives of `javascript-iir-compiler`'s release
sweep, and on the default es2020: the 11 literal-only rows on all eight
columns, the 27 with arithmetic on the seven IEEE columns. They prove stage B
for es2016–es2025 (`release_inventory.py check --matrix`) and agree with host
node v22. On the JIT, the two call-free number helpers compile and write
every significant digit. `main` calls the helper, and the generic JIT has no
`call` bytecode, so `main` runs on its interpreter tier.

```sh
lang-aot prog.js --lang javascript@es2016 --emit=llvm-ir
```

| Request | Result |
|---|---|
| `javascript`, `js@es2016` … `js@es2025` | compiled on that edition (`javascript` is `es2020`) |
| `js@es20` | `UnknownRelease`, nearest inventory IDs suggested |
| `js@es5`, `js@es2015` | `ReleaseNotAvailable` (no F10 table yet / no pinned source) |

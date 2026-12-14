# ING02 - Nib on Ingot-4 through the IIR route

**Status:** Proposed. Spec only; no implementation code. Written 2026-12-14
against `origin/main` at `a89a2c28fed`.
**Decisions of record:** section 11.2 (owner, 2026-12-14): statics in registers on
Ingot-4, 256-byte default ROM, `bcd` arithmetic refused on Ingot-4, Nib's
`--emit=intel4004` moves to the module path. Revised 2026-12-14 after review
(revision history in the commit message of the revision).
**Companion spec:** `ING03-nib-on-historical-backends.md` (the other backends;
split out of this file so it can be reviewed separately).
**Closes the design for:** issue #21114 (Route-B `intel4004` cannot compile the
Ingot-4 golden Nib corpus); LANG106 Phase 2 row "`nib-compiler` (4004) ->
`lang-aot --emit=intel4004`" and the Phase 3 deletion that waits on it.
**Related issues:** #21126 (Nib and Oct as canaries for shared backends),
#21021 (per-run proofs of golden Nib programs; needs a stable Route-B image),
#20816 (Ingot epic), #21104 (Route-A freeze gate).
**Depends on (read first):** `LANG106-retire-compiler-ir-route.md`,
`ING01-ingot-scaling-roadmap.md` section 6, `PF46-ingot-4-cpu.md` (sections 3.2,
4.2, 4.3, 5, 7.1, 10.1, 10.3), `NIB00-nib-language.md`,
`NIB04-nib-aot-via-lang-vm.md`, `intel4004-backend.md`,
`nib-u4-compiled-conformance.md`, `LANG29-iir-direct-backends.md`,
`LANG83-iir-standard-operation-registry.md`, `ISA-ingot4-step-model.md`.

---

## 0. The one-paragraph version

Nib already compiles through the IIR route (`nib-iir-compiler` -> `lang-aot` ->
backend) on native, LLVM, WASM, JVM, CLR, VM, JIT, BEAM and RISC-V, because those
machines have 64-bit (or at least 32-bit) registers and the frontend deliberately
turns every Nib integer into an `i64` slot. The Intel 4004 and Ingot-4 are
4-bit machines with no spare registers, no RAM on Ingot-4, a three-deep call
stack and a 21-opcode instruction subset, so the same IIR cannot be lowered to
them. This spec closes that gap in five moves, each independently testable:
(1) an **opt-in narrow-width frontend mode** that keeps Nib's `u4`/`u8`/`bool`
widths in the IIR for 4-bit targets and leaves the default output, and every
wide backend, byte-for-byte unchanged (section 3); (2) **`ingot-legalize`**, a
pure IIR checker that tests a module against the target's *static* limits (widths,
operations, labels, call graph, statics budget) and refuses with a named
diagnostic (section 3.3); register pressure and ROM size are decided later, by the
backend (section 4); (3) a **module-level emitter in
`intel4004-backend`** (labels, branches, calls, comparisons, `u8` register pairs,
a real register allocator, `HLT` termination) (section 4); (4) an
**`ingot4-backend` profile gate** that decodes the finished image and refuses any
byte outside PF46's 21 opcodes (section 5); and (5) an **acceptance procedure**
that compiles the whole golden corpus through the IIR route and checks it
three ways on the two 4004 simulators and the Ingot-4 netlist, after which the
old compiler-IR route for Nib is deleted (section 7). The other
historical machines ("Nib works on all backends") are specified in ING03. The
statics question (the IIR route lowers statics to 4004 RAM, which Ingot-4 does not
have) is decided (section 6, decision of 2026-12-14): statics live in registers
on Ingot-4 and a program that does not fit is refused; RAM stays on the full 4004.

```
 TODAY (Route B, 4004)                      THIS SPEC (Ingot-4 and 4004)

 Nib --nib-iir-compiler--> IIR (all i64)    Nib --nib-iir-compiler [narrow mode]--> IIR (u4/u8/bool)
   --infer/specialise--> CIR                  --ingot-legalize (check, refuse)--> LegalModule
   --intel4004-backend (per function,          --infer/specialise--> CIR
      const/mov/add_u4/ret + RAM statics)      --intel4004-backend::compile_module (profile Ingot4 | Full4004)
   --> bytes ending in JUN 0x000               --ingot4-backend profile gate (decode the image)
                                               --> image + .map, ends in HLT (Ingot4)
```

---

## 1. What exists today (evidence)

All line numbers are at `a89a2c28fed`. "Probe" means a throwaway test run in this
session on 2026-12-14 and then deleted (not committed); its output is quoted so
a reader can reproduce it. The machine's disk filled during the session, so the
Route-B corpus run described in section 1.3 could **not** be re-measured and is
marked as such.

### 1.1 The frontend widens everything

| Fact | Where |
|---|---|
| `widen_nib_type` maps `u4`, `u8`, `bcd` to `"i64"` for function signatures and `let` types. The comment says the narrow width "is a backend-masking concern, deferred". | `nib-iir-compiler/src/lib.rs:1808-1824` |
| `nib_ty_str` does the same for const literals, `ret` values and call results. | `nib-iir-compiler/src/lib.rs:1858-1869` |
| Only **arithmetic/bitwise ops** carry a narrow hint (`"u4"`/`"u8"`), taken from the type checker's per-node type; **comparisons** are hinted `"i64"` on purpose ("emitting `bool`/`u8` here would mis-type the LLVM `icmp`"). | `nib-iir-compiler/src/lib.rs:1207-1226` |
| `+?` (saturating add) is **not one op**: it is a wide `add` (hint `i64`, unmasked), `const MAX`, `cmp_gt`, `mov`, `jmp_if_false`, `mov`, `label`. A nibble machine cannot hold the wide sum. | `nib-iir-compiler/src/lib.rs:1134-1191` |
| `for i in lo..hi` evaluates `hi` once, loops `cmp_lt i, hi; jmp_if_false`, and increments with a wide `add i, 1` (hint `i64`). | `nib-iir-compiler/src/lib.rs:534-636` |
| Statics are `global_load` / `global_store` with `Operand::Str(name)`; initial values are stored at the top of `main`. | `nib-iir-compiler/src/lib.rs:256-283, 405-411, 826-840` |
| A call is `call dest, <callee>, args...` (callee is `srcs[0]` as a `Var`). | `nib-iir-compiler/src/lib.rs:944-961` |
| The type checker's width table is keyed by AST-node **address** (`HashMap<usize, NibType>`); the old compiler documents that the map is "silently invalidated whenever the AST is cloned". A lesson already records a Nib `type_hint` lookup that returned `i64` silently. | `nib-iir-compiler/src/lib.rs:1850-1856`; `nib-ir-compiler/src/lib.rs` (struct `Local` comment); `lessons.d/lang-full-n6-nib-u8-wrap-the-exit-code-matrix-can-t.md` |
| Neither Nib frontend nor the type checker implements NIB00's safety invariants "call depth <= 2", "no recursion", "static RAM <= 160 bytes" (a grep for `depth`, `recurs` finds nothing in `nib-type-checker`, `nib-iir-compiler`, `nib-ir-compiler`). PF46 section 5 says "Nib already refuses call graphs deeper than 2 user levels"; that is **not true today**. | `NIB00-nib-language.md:311-352`; `PF46-ingot-4-cpu.md:332` |

### 1.2 What `intel4004-backend` can do today

| Fact | Where |
|---|---|
| It consumes **monomorphised CIR, one function at a time**: `compile(ctx, cir)` and `compile_with_global_slots`. It has no notion of a label, a branch, a call, a second function, or an address. | `intel4004-backend/src/lib.rs:90-110, 122-273` |
| Supported ops: `const_*` (as `LDM`), `mov_*`, `add_u4` (`LD; CLC; ADD`), `global_store`/`global_load` (RAM via `DCL FIM SRC WRM/RDM` or `WR0-3/RD0-3`), `ret_*`/`ret_void`. Everything else is `Err(UnsupportedOp)`. | `intel4004-backend/src/lib.rs:140-267` |
| Immediates outside `[-8, 15]` are `ImmediateOutOfRange`; there is no `FIM` path for `u8`. | `intel4004-backend/src/lib.rs:389-411` |
| Register allocation is "ACC-first": the accumulator owns the newest value and is evicted into the next free register with `XCH`; `r0/r1` are reserved only if the function touches globals. There is no liveness, no reuse, no pair allocation. | `intel4004-backend/src/lib.rs:114-146, 358-385` |
| Every `ret` emits `JUN 0x000` (`HALT_LOOP`). Address 0 is the start of the image, so this restarts the program; it is not a halt. Real silicon has no `HLT`; the repository's `HLT` (`0x01`) is a simulator convention that Ingot-4 implements (PF46 row 14). | `intel4004-encoder/src/lib.rs:114`; `PF46-ingot-4-cpu.md:255, 175` |
| The encoder has only 13 encode functions: `LDM LD XCH ADD CLC JUN FIM SRC WRM RDM WR-status RD-status DCL`. `SUB IAC CMA CMC TCC JCN JMS BBL HLT CLB RAL RAR NOP TCS` have none. | `intel4004-encoder/src/lib.rs:143-225` |
| The driver compiles each function independently, concatenates the bytes (no addresses, no `_start`), and passes an **empty parameter list** in every `FunctionContext`. Execution therefore begins at the first function emitted, which is not necessarily `main`. | `lang-aot/src/lib.rs:2849-2915` (empty params at 2893-2903) |
| An end-to-end test runs a Nib `static digit: bcd = 9` through the RAM lowering and reads `RAM[0][0][0] = 9` on `intel4004-simulator`; it splices the simulator's `HLT` over the final `JUN 0x000` (`end_to_end_smoke.rs:1524-1540`). **It is rewritten, not preserved** (decision Q5): once Nib's `--emit=intel4004` uses the module path the image has a different layout and ends in a self-loop or `HLT`, not `JUN 0x000`. The rewritten test observes **`R1 = 9`** (the returned value; the `_start` stub's `JMS` returns through `BBL 0`, which leaves `ACC = 0`, so ACC is *not* the observable any more) and `RAM[0][0][0] = 9`. It stops as follows: the test compiles with `Termination::Hlt` and the simulator halts on it, which is what the old byte splice emulated, with no splicing; the default `Full4004` termination stays `SelfLoop`, and a test that uses it stops at a step bound and reads state there. S11a does it. | `lang-aot/tests/end_to_end_smoke.rs:1512-1545` |
| The Twig program `5` must keep producing `D5 40 00`, and Twig and McCarthy `7` must stay byte-identical across six historical backends. These two **do** stay byte-for-byte: the legacy per-function driver remains for every language except Nib. | `lang-aot/tests/end_to_end_smoke.rs:1479-1510`; `lang-aot/tests/historical_round_trip.rs:107-170` |

`intel4004-backend.md` (v0.3.0, Proposed) lists the same op set and states
"No arithmetic, comparison, or branch ops" and "No cross-function `call` support"
as non-goals. This spec lifts those non-goals for the Nib corpus; section 4.9
lists the spec edits that follow.

### 1.3 The Route-B result on the golden corpus (partly stale)

Issue #21114 lists the failures: `add_u4` unsupported (G1, G2, G3), const 100 out
of range (G4), `cmp_eq_i64` unsupported (G5, G5e), `label` unsupported (G6, G7).
`add_u4` has since been added (`intel4004-backend/src/lib.rs:201`), so the G1-G3
rows of that table are probably stale; by reading the code G1 and G2 should now
compile and run (they are straight-line `u4` adds), but **this was not
re-measured** (disk exhausted). The structural failures are not stale and are
independent of `add_u4`:

- `cmp_*`, `label`, `jmp`, `jmp_if_false`, `call`: no lowering at all (section 1.2).
- `u8`: unrepresentable (`ImmediateOutOfRange`) and, in the frontend, indistinguishable
  from `i64` except on arithmetic hints.
- Calls: not lowerable even in principle, because the backend never sees two
  functions (section 1.2, driver row).

### 1.4 What the old route actually does (probes, 2026-12-14)

The old route (`nib-compiler` -> `nib-ir-compiler` -> `ir-to-intel-4004-compiler`)
is the reference the goldens were measured on, so its real behaviour matters. The probes are recorded in issue #21426; the defects are filed as #21422 (calls clobber caller variables, including `f(b, a)`), #21423 (`u8` miscompiled), #21424 (static declarations silently skipped) and #21425 (call depth and recursion not enforced):

| Probe (Nib) | Result | Consequence |
|---|---|---|
| `fn inc(x: u4) -> u4 { return x +% 1; } fn main() { let a: u4 = 9; let y: u4 = inc(5); }` | Assembly: `LDM 9; XCH R2; LDM 5; XCH R2; JMS _fn_inc ...` Final `R2 = 5`, not 9. | **Calls clobber the caller's variables.** Arguments go to `R2..`, and every function's locals also start at `R2` (`nib-ir-compiler/src/lib.rs:7-11, 154-170, 708-730`). Variables live across a call are corrupted. The goldens avoid it by accident (G3's `main` has nothing live across `inc`; G6's `p` is assigned after `mul` returns). |
| `fn main() { let a: u8 = 200; let b: u8 = 100; let c: u8 = a +% b; }` | `FIM P1, 200; FIM P1, 100; CLC; LD R2; ADD R3; XCH R4; ; AND_IMM 255 on a 4-bit register: no-op`. Final `R4 = 10`. | **`u8` is miscompiled.** Both `u8` lets are given pair `P1` (the second `FIM` overwrites the first; this is the "recorded as measured" oddity in PF46 section 3.3 for G4), `+%` adds only the low nibbles, and the wrap mask is dropped as a no-op. The correct value is `(200+100) mod 256 = 44`. PF46's "u8 as register pairs" is true only for `FIM` of literals. |
| `static X: u4 = 3; fn main() { let a: u4 = X; }` | `nib-ir-compiler: cannot resolve name 'X' (static / const reads are not implemented)` | **The old route never supported statics.** PF46 section 3.2 ("Nib `static` variables currently fall back to registers") and section 7.1 ("Nib variables live in R0..R15") are stale. There is no register-statics behaviour to be compatible with. |
| `... let c: u4 = a +? 1;` | `unsupported operator '+?'` | Old route refuses `+?`, `|`, `^`, `~`, `*`, shifts, `while`, `!`, `||` (`nib-ir-compiler/src/lib.rs:20-31, 520-545`). |
| `a() -> b() -> c()` chain under `main` (3 call edges) | Compiles without complaint. | The 3-deep return stack silently wraps on all three machines (PF46 section 5; the oracles agree on the wrong answer), so **lock-step cannot catch a too-deep call graph**. Only a compile-time check can. |
| A call whose arguments are locals in swapped positions, `f(b, a)` with `a` in `R2` and `b` in `R3` | Arguments are emitted one at a time into `R2 + index` (`nib-ir-compiler/src/lib.rs:708-730`), so the first move overwrites `a` before the second move reads it: both parameters become `b`. | The argument moves are a **parallel move** problem; the IIR route must solve it (section 4.2). Reported by review and read in the code; not run by me. |
| `static X: u4 = 3;` declaration | The declaration itself is silently skipped: `function_nodes` visits only function declarations (`nib-ir-compiler/src/lib.rs:759-773`); only a *use* is an error. A program that declares and never reads a static compiles. | Not a refusal but a silent drop, the class of defect principle 1 forbids. Read in the code; not run by me. |
| Each function ends `BBL 0; BBL 0` (the `ret` statement plus the epilogue `Ret`) | Dead second `BBL`. | Cosmetic; the IIR route will not reproduce it. |

Register conventions of the old route, because the IIR route must be able to
replace them: `v1` = `R1` is the return value; variables and parameters start at
`v2`; `v0..v12` map to `R0..R12`; `R13-R15` are scratch (`AND` uses `R13 R14 R15`
and `R1`); `LoadImm > 15` is `FIM P(dest/2)`; comparisons are `CLC; LD a; SUB b;
CMC; TCC` (`<`), operands swapped (`>`), `CLC; LD a; SUB b; CMA; IAC; [CMC]; TCC`
(`==`, `!=`); `<=`/`>=` negate the strict comparison; branches are `LD r; JCN
0x4|0xC, label`; calls are `JMS`, returns `BBL 0`
(`ir-to-intel-4004-compiler/src/lib.rs:59-260`).

---

## 2. Principles

1. **Fail closed.** Anything the target cannot represent is refused at compile
   time with a named diagnostic. Nothing is truncated, wrapped silently or
   turned into a comment (the old route's rule, kept; and OCT00 principle 2,
   cited by ING01 section 6.2).
2. **Wide backends are untouched.** The default `nib_iir_compiler::compile_source`
   output stays byte-identical (as serialised IIR). Narrow information is an
   opt-in mode, selected by the target (section 3.1).
3. **The profile is a hard gate on the bytes** (ING01 section 6.5): the chip
   implements everything the compiler emits and the compiler emits nothing else.
4. **Honest registers.** Ingot-4 has no memory but 16 nibble registers. Programs
   are accepted only if an allocation with no spilling exists.
5. **Source-level acceptance, not byte-level.** The IIR route will generate
   different bytes and different register numbers from the old route. What must
   agree is what the *source* implies (section 7.2).
6. **One slice, one PR, tests included** (section 10).

---

## 3. Width legalisation

### 3.1 Where the type information comes from

The IIR contains no usable Nib widths (section 1.1), and recovering them by
pattern-matching `i64` code would be fragile: `+?` is a wide idiom whose
intermediate value does not fit a nibble, and the `for` increment is a wide add.
So the information has to come from the frontend, which is the only component
that knows the source types.

**Decision: a narrow-width mode in `nib-iir-compiler`, selected by the caller.**

```text
nib_iir_compiler::compile_source(src, name)                     // unchanged: wide, all i64
nib_iir_compiler::compile_source_with(src, name, &CompileOptions {
    widths: Widths::Narrow,   // new; default Widths::Wide
})
```

`lang-aot` selects `Widths::Narrow` when the emit target is `intel4004` or
`ingot4` and the language is Nib (the dispatch point is
`lang-aot/src/lib.rs:736`; a new target entry point, not a change to
`compile_request_to_iir`). Wide targets never see it.

Why not the alternatives:

| Alternative | Why not |
|---|---|
| Emit narrow hints always | Breaks strict backends: it was removed once because LLVM emitted `define i8 @f(i8 %x)` next to `add i64 %x, %x` and WASM trapped on `expected i64, got I32` (comments at `nib-iir-compiler/src/lib.rs:1808-1822, 1858-1869`). The JVM/CLR E2 mask legs are known not to fire for narrow hints over `i64` slots (`lessons.d/lang-full-n6-...`). |
| A side-table (`(function, var) -> width`) next to an unchanged IIR | Cannot fix `+?` (the wide sum), the loop increment, or the comparison suffix; the legaliser would have to pattern-match idioms. A second artefact to keep in sync with the IIR. |
| Re-derive widths in the legaliser by forward dataflow from declared parameter types | Works for straight code but constants have no width until used, and `mov` with hint `any` (assignments, `nib-iir-compiler/src/lib.rs:420`) hides the target. Possible later as a *cross-check*, not as the source of truth. |

### 3.2 The narrow IIR contract

In narrow mode the frontend emits the **same instruction shapes** as wide mode,
with these differences. "Width" means one of `bool`, `u4`, `u8`.

| Construct | Wide mode (today) | Narrow mode |
|---|---|---|
| Function params, `return_type` | `i64` | declared width (`u4`, `u8`, `bool`; `bcd` as `u4`, see below) |
| `let`, assignment `mov` | hint `i64` / `any` | declared width of the variable (read from the source `type` node, **not** from the address-keyed table) |
| `const` | `i64` | width of the consuming context (declared type of the `let`, the sibling operand, the parameter, the return type). A literal that does not fit its width is a compile error `const-range` (frontend), not an IIR value. |
| Arithmetic and bitwise ops (`add sub and or xor not`) | `u4`/`u8` hint on the op when the checker knows, else `i64` | always the result width; `width-unknown` compile error if the checker cannot supply it (never fall back to `i64`) |
| Comparisons (`cmp_*`) | hint `i64` | hint = **operand width** (`cmp_lt` with hint `u4` specialises to `cmp_lt_u4`, unsigned). The result is a 0/1 value of width `bool`. |
| `ret`, `call` result | `i64` | width of the function's return type |
| `for i: T in lo..hi` | `i` is `i64`; increment is a wide `add` | `i` has width `T`; the increment is a wrapping `add` of width `T`; a literal `hi` that does not fit `T` is the compile error `for-bound-range` (the old route has the same rule, `nib-ir-compiler/src/lib.rs:362-367`) |
| `a +? b` | wide add + `cmp_gt MAX` + clamp | `s = add_T a, b` (wrapping); `c = cmp_lt_T s, a`; `jmp_if_false c, L`; `s = const MAX`; `L:`. Overflow of an unsigned add happens exactly when the wrapped sum is below an addend. Equivalent on every width, representable on a nibble machine. |
| `bcd` | `i64` | stored as `u4` (range 0..9 is checked on literals by the type checker; the IIR carries `u4`). Arithmetic whose result type is `bcd` is the compile error `bcd-arith-unspecified` (section 3.5, decision Q3 in section 11.2). Comparisons, `mov`, parameters and returns of `bcd` are allowed. |
| Statics | `global_*` with `i64` | `global_*` with the declared width (`u4`/`u8`/`bool`/`bcd` as `u4`) |
| `print(x)` | `call_builtin print_i64` | unchanged; refused by `ingot-legalize` (`op-unlowerable`, no I/O on Ingot-4) |

#### One register per binding (shadowing, redeclaration, sibling scopes)

Wide mode uses the **source name as the IIR register** (`compile_let` emits
`mov <name>`, `nib-iir-compiler/src/lib.rs:645-658`), and the type checker accepts
redeclaration and shadowing (`nib-type-checker/src/lib.rs:243`). So
`let t: u4 = 1; let t: u8 = 200;`, or two sibling blocks that each declare `t` at
different widths, give **one register with two widths**, and narrow mode has no
consistent answer. (Wide mode probably misbehaves too, for example by retyping the
slot mid-function; I have not verified that. S1b starts with a test that tells.)

Rule: in narrow mode every binding (parameter, `let`, `for` variable) gets a
**unique IIR register name** (`<name>#<n>`, `n` a per-function counter; S1 must
confirm the IIR serialiser and the aot-core passes accept `#`, otherwise pick
another separator). A read or assignment resolves to the innermost visible binding
by ordinary block scoping. The module is accompanied by a `NarrowInfo` value, one
`Binding { register, source_name, width, scope_depth, main_top_level }` per
binding, because IIR has no field for it; the backend copies it into `VarLoc`
(section 4.1), so the sidecar speaks in source names. If an implementer prefers not
to rename, the permitted alternative is a refusal `shadowed-binding` for any
redeclaration visible at the same time; silently sharing a register is not allowed.

Observable locals (section 4.2) are the `main_top_level` bindings. Each top-level
redeclaration is its own observable binding (same source name, ordinal order); a
binding in an inner block that shadows a pinned `main` local does not unpin it.

Hostile tests (S1b and S14a): `let t: u4 = 1; let t: u8 = 200;` in one block; two
sibling blocks reusing `t` at `u4` then `u8`; an inner `let a` shadowing a pinned
top-level `a` of `main` (both must survive to the halt with their own values); a
`for` variable named like an outer local; a parameter shadowed by a `let`.

Locking the wide path (acceptance for slice S0a): a test serialises the IIR
(`interpreter_ir::serialise`) of every Nib program in `code/specs/data/ingot4/golden`,
`lang_matrix.rs` and `nib-iir-compiler`'s own tests under `Widths::Wide` and
compares against a snapshot committed in its **own early PR, before any narrow-mode
code exists** (slice S0a); the snapshot must be byte-identical after S1a and S1b. The `lang_matrix.rs` Nib rows and `end_to_end_smoke.rs` must
still pass unmodified.

Narrow-mode tests must pin the hints **on the emitted instructions** (the lesson
at `lessons.d/a-native-comparison-s-signedness-comes-from-the-cir-suffix-...`:
dump the CIR and assert the suffix), including a negative control that fails if
the checker lookup silently returns `None`.

### 3.3 What `ingot-legalize` is, and is not, in v1

ING01 section 6.3 names `ingot-legalize` as a family of IIR-to-IIR passes
(width chains, helper calls, static frames, constant pools) for *any* frontend.
Slice B-M2 builds those. This spec builds **v0**, whose job is narrower:
**check a narrow IIR module against the target's static limits and name every
violation.** It cannot promise the module fits: register pressure and ROM size
depend on instruction selection and are refused by the backend (`regs-exhausted`,
`rom-overflow`, section 4). It rewrites almost nothing, because on a 4004 the right place
to expand a `u8` add is the backend (`CLC; LD lo; ADD lo; XCH; LD hi; ADD hi; XCH`
uses the hardware carry; expanding in IIR would need an explicit carry op that
IIR does not have and would cost more bytes).

```text
legalize_module(&IIRModule, &TargetLimits) -> Result<LegalModule, Vec<Refusal>>
```

Pure library; no I/O; no dependency on a backend. `TargetLimits` is data:

| Field | Ingot-4 | Full 4004 |
|---|---|---|
| `widths` | `bool u4 u8` | same |
| `max_call_edges_from_entry` | 2 (PF46 section 5; NIB00 section "Call Depth <= 2") | 2 |
| `allocatable_registers` | 11 (`R2..R12`, section 4.2) | 11 |
| `rom_bytes` | 256 (Tiny Tapeout, `W=8`) or 4096 (`W=12`) | 4096 |
| `statics` | `Registers` (default, section 6) / `Refuse` | `Ram` |
| `entry` | `main` | `main` |

Outputs: `LegalModule` = the module plus a width table `(function, vreg) -> width`
(for diagnostics and the sidecar map), the call graph and its longest path, the
statics inventory with widths, and the list of functions reachable from `main`.
Functions not reachable from `main` are **not emitted**, but they are still
checked (widths, ops, labels, calls): findings there, including a call cycle or an
unlowerable op, are reported as `note` diagnostics naming the function, never as
refusals, and the function itself is named in a `note` (never silently dropped).
Reasoning: they cannot miscompile because they are not in the image. A test
covers an unreachable function with an unlowerable op and one with a call cycle.

v0 checks (each is a refusal code in section 3.5):

1. Every value-producing instruction has a concrete width in `{bool,u4,u8}`;
   operand widths equal the op's width (comparison: the operand width; result `bool`).
2. Every `const` fits its width.
3. Only ops in the supported set (section 3.4) appear.
4. `label`/`jmp`/`jmp_if_*` integrity: unique labels, defined targets, no jump
   into another function.
5. Calls: callee exists, user function (not `call_builtin`), argument count and
   widths match, **call graph acyclic, longest path from `main` <= 2 edges**.
6. Statics inventory fits the budget chosen by `TargetLimits.statics`.
7. A `main` exists (`no-entry`) and takes no parameters (`main-signature`).

v1 (later, outside this spec's slices): constant shifts, helper-call rewrites for
`mul`/`div`/`mod`, constant pools. The interface already carries a `rewrites` list
so they land without an API change.

### 3.4 Operation map (the contract between legaliser and backend)

"Lowered" means the backend must produce it for the Nib corpus. "Refused" means
`ingot-legalize` returns `op-unlowerable` naming the function, the IIR op index
and the source line (from `IIRFunction.source_map`). Byte sequences are the
*reference* lowering; an implementation may be shorter, provided the section 7
tests pass. Notation: `lo`/`hi` are the low and high nibble registers of a `u8`
pair (`FIM` puts the high nibble in the even register: `R(2p) <- D[7:4]`,
PF46 row 9); `CY` is carry.

| IIR / CIR op | `u4`, `bool` | `u8` | Status |
|---|---|---|---|
| `const` | `LDM n; XCH d` (`n <= 15`) | `FIM Pd, n` | Lowered |
| `mov` | `LD s; XCH d` | the two nibbles | Lowered |
| `add` (wrapping) | `CLC; LD a; ADD b; XCH d` | `CLC; LD a.lo; ADD b.lo; XCH d.lo; LD a.hi; ADD b.hi; XCH d.hi` (hardware carry flows into the second `ADD`; carry out of `hi` is discarded) | Lowered |
| `sub` (wrapping) | `CLC; LD a; SUB b; XCH d` | `CLC; LD a.lo; SUB b.lo; XCH d.lo; CMC; LD a.hi; SUB b.hi; XCH d.hi` | Lowered; the `CMC` between the two `SUB`s is **required**: all three machines compute `ACC + ~Rn + ~CY` (simulator `lib.rs:931-938`, gate-level `cpu.rs:599`, `ingot4-isa` `step.rs:335-347`; PF46 row 5, output `CY=1` means no borrow), so the carry out of the first `SUB` must be complemented before it becomes the next borrow-in. Only the simulator *comment* at `lib.rs:926-928` ("propagates correctly" for chained subtracts) is wrong; slice S9 corrects it and still runs all 65,536 `u8` pairs on both oracles. |
| `cmp_lt` | `CLC; LD a; SUB b; CMC; TCC; XCH d` | the `sub` chain on `a`,`b` then `CMC; TCC` on the final carry | Lowered |
| `cmp_gt` | `cmp_lt` with operands swapped | same | Lowered |
| `cmp_le`, `cmp_ge` | `1 - cmp_gt`, `1 - cmp_lt` (negate the strict test, as the old route does: swapping operands is wrong when `a == b`) | same | Lowered |
| `cmp_eq`, `cmp_ne` | `CLC; LD a; SUB b; CMA; IAC; [CMC]; TCC; XCH d` (`IAC` carries out only from 15, i.e. only when `a-b == 0`) | both nibbles equal; may use an internal forward branch | Lowered |
| `and` | the rotate-and-add sequence the old route uses (`CLB RAL RAR TCC ADD CLC`, four rounds; the old route accumulates the result in `R1` and uses `R13 R14 R15` as scratch, and the new design accumulates in `R0` instead so `R1` is never disturbed; 88 bytes per nibble: 6 setup + 4 rounds of 20 + 2 to store; `ir-to-intel-4004-compiler/src/lib.rs:184-205, 285-310`) | per nibble | Lowered |
| `or` | `a + b - (a & b)` (exact for nibbles; computed with `and`, `add`, `sub`) | per nibble | Lowered (new; the old route refused `\|`). **Size warning:** each nibble pays an `and` (88 bytes), so a `u8` `\|` or `^` is about 200 bytes and does not fit a 256-byte ROM beside anything else (section 7.1 item 3). |
| `xor` | `a + b - 2*(a & b)` wrapping mod 16 (`a ^ b`) | per nibble | Lowered (new; old route refused `^`) |
| `not` (`u4`, `u8` only) | `LD a; CMA; XCH d` | per nibble | Lowered (new; old route refused `~`). `not` on `bool` would give 14 or 15, not 0 or 1; Nib's `!` lowers through branches (`compile_unary`), so a `bool` `not` is `op-unlowerable`. |
| `label` | (binds an address; no bytes) | | Lowered |
| `jmp L` | `JUN L` | | Lowered |
| `jmp_if_false c, L` | `LD c; JCN 0x4, L` (jump if `ACC == 0`) | `c` is always `bool` | Lowered |
| `jmp_if_true c, L` | `LD c; JCN 0xC, L` | | Lowered |
| `call f, args` | copy args into `f`'s parameter registers; `JMS f`; copy `R1` (or `R0:R1` for `u8`) to `dest` | | Lowered |
| `ret v` | `LD v; XCH R1; BBL 0` (`u8`: both nibbles into `R0:R1`) | | Lowered |
| `ret_void` | `BBL 0` | | Lowered |
| `global_load` / `global_store` | register copy (policy `Registers`) or RAM (`Ram`) | | Section 6 |
| `shl`, `shr` | by a *constant* 1: `x + x` / `CLC; LD x; RAR`; other counts | | **Refused in v0** (`op-unlowerable`); old route also refused; slice S16 |
| `mul`, `div`, `mod` | needs a helper or an expanded loop | | **Refused in v0**; old route refused; B-M2 |
| `call_builtin` (`print`, ...) | no I/O | | Refused |
| anything with `i64`, `u16`, `u32`, `f64`, `str`, heap, `dyn_*` | | | Refused (`width-unsupported`) |

Peephole (optional, after the baseline is green): fuse `cmp_* ; jmp_if_false` so
the boolean is never materialised, e.g. `==` then branch becomes
`CLC; LD a; SUB b; JCN 0xC, L` (jump when `a - b != 0`). Baseline first; the fused
form must pass the same tests.

### 3.5 Refusal diagnostics

Every refusal has a stable code, a one-line message, the function name, the IIR
instruction index, and the source position when `source_map` has one. Messages
quote hostile text only through the existing `printable` escaper
(`programs/rust/ingot4-golden/src/pipeline.rs`, function `printable`).

| Code | Raised by | Meaning |
|---|---|---|
| `const-range` | frontend (narrow) | literal does not fit the declared width (`u4` > 15, `u8` > 255, `bcd` > 9) |
| `for-bound-range` | frontend (narrow) | `for` bound does not fit the loop variable |
| `width-unknown` | frontend / legaliser | a value has no concrete width (never defaulted) |
| `width-mismatch` | legaliser, backend | operand widths differ from the op's width, or (backend) a CIR width suffix disagrees with `LegalModule` or a forbidden suffix reaches the backend (section 4.1a) |
| `width-unsupported` | legaliser, backend | a type outside `{bool,u4,u8}` reaches a narrow target |
| `bcd-arith-unspecified` | frontend (narrow) | arithmetic on `bcd` (needs `DAA`, which is outside the subset; Q3) |
| `op-unlowerable` | legaliser | op not in section 3.4 (`mul`, `shl`, `call_builtin`, ...) |
| `no-entry` | legaliser | no `main` |
| `main-signature` | legaliser | `main` declared with parameters (Nib's `main` takes none; nothing could supply them on a chip with no input) |
| `label-error` | legaliser | duplicate or undefined label, jump out of the function |
| `call-error` | legaliser | unknown callee, wrong arity or width |
| `recursion` | legaliser | call cycle; message names the cycle `a -> b -> a` |
| `call-depth` | legaliser | longest path from `main` has more than 2 edges; message names the path |
| `statics-over-budget` | legaliser | statics do not fit (section 6) |
| `shadowed-binding` | frontend (narrow) | only if the rename alternative of section 3.2 is not taken |
| `regs-exhausted` | backend | no allocation without spilling; names function, instruction, peak pressure, live set |
| `rom-overflow` | backend | image larger than `rom_bytes` |
| `branch-range` | backend | cannot place a `JCN`/`JUN` (should not occur; section 4.3) |
| `profile-violation` | gate | byte outside the 21 opcodes or an illegal operand (section 5) |

---

## 4. Completing `intel4004-backend` for the Nib corpus

### 4.1 A module-level entry point; the existing API is frozen

New API (names are proposals):

```text
compile_module(&[ModuleFn], &ModuleInfo, &Profile) -> Result<Image, BackendError>

ModuleFn   { name, params: [(name, Width)], ret: Width, cir: &[CIRInstr] }
ModuleInfo { entry: "main", statics: [StaticSlot{name, width, init}],
             call_edges: [(caller, callee)], bindings: [Binding], .. }
// ModuleInfo is built by ModuleInfo::from_legal(&LegalModule, &NarrowInfo):
// widths, statics, reachable functions and call edges come from the LegalModule
// (section 3.3); Binding records (source name, ordinal, observable) come from the
// frontend's NarrowInfo (section 3.2). For a module with no NarrowInfo (a
// non-Nib frontend) every binding is named by its IIR register and none is
// observable.
Profile    { Ingot4{ pc_bits: 8|12 } | Full4004,
             termination: Hlt | SelfLoop,
             statics: Registers | Ram | Refuse,
             keep_main_locals: bool }
Image      { bytes, symbols: [(function, address)], vars: [VarLoc], notes }
VarLoc     { function: Option<name>, name, ordinal, width, observable,
             regs: [u8; 1|2], ram: Option<(chip, reg, char)> }   // .map sidecar
// ordinal numbers redeclarations under one source name (`t#0`, `t#1`).
// Statics DO appear in Image.vars: function = None, observable = true; a
// register static has regs, a RAM static (Full4004) has ram instead.
```

`compile`, `compile_function` and `compile_with_global_slots`
(`intel4004-backend/src/lib.rs:90-110, 418-445`) are **not changed**, and their
unit tests plus the Twig end-to-end tests listed in section 1.2 are the
compatibility lock: they must pass byte-for-byte. The one test that does **not**
stay is the Nib `bcd` static test (`end_to_end_smoke.rs:1512`), which is rewritten
by S11a because Nib's `--emit=intel4004` changes path (decision Q5). The `Backend` trait stays per-function (it is
the `jit-core` contract); the module path is a sibling, like `ibm704-backend`'s
`compile_at` (`ibm704-backend` header: "Module emitters call `compile_at` ...").
`lang-aot` gets `--emit=ingot4`; for `--emit=intel4004` with `Language::Nib` it
uses `compile_module` with `Profile::Full4004`; every other language keeps the
legacy per-function driver until a later consolidation slice. The driver must pass
the **real parameter list** (today it passes an empty one, `lang-aot/src/lib.rs:2893`).

### 4.1a Widths in the backend: one derivation, one cross-check

Widths now exist in two places: the legaliser reads IIR hints; the backend reads
**CIR after `aot_core::specialise`**, where a width is an op suffix (`add_u8`,
`cmp_lt_u4`, `mov_u4`). They can disagree: the specialiser turns a `mov` typed
`any` into `mov_u64` (`aot-core/src/specialise.rs:183-189`), and comparisons take
their suffix from the **operand** width while their result is a `bool`. Rules:

1. The backend derives every width from the CIR suffix and nothing else.
2. It cross-checks each value's derived width against the `LegalModule` width
   table; a disagreement is `width-mismatch`, an internal-consistency
   failure that a test must be able to reach with a hand-built CIR.
3. It refuses `call_runtime`, `type_assert`, `any`, and any suffix other than
   `u4`, `u8`, `bool` (`*_u64`, `*_i64`, `*_u16`, ...) with `width-unsupported`.
4. The narrow frontend therefore hints assignment `mov`s with the declared width
   (not `any`), so `mov_u64` never appears for a Nib program.
5. A `bool` result of a comparison occupies one nibble holding 0 or 1.

### 4.2 Image layout, registers and allocation

Layout (profile `Ingot4`; it reproduces the shape of every committed golden):

```text
 0x000  JMS main            ; 2 bytes   (_start, uses stack level 1)
 0x002  HLT                 ; 1 byte    (Full4004: JUN 0x002, a tight self-loop; real silicon has no HLT)
 0x003  function bodies in module order
```

Register map:

| Register | Role |
|---|---|
| `R0` | scratch `S0`; high nibble of a `u8` return pair; accumulator of `and` |
| `R1` | return value (`u4`/`bool`, or low nibble of a `u8`) |
| `R2..R12` | allocatable: parameters, locals, temporaries, and (policy `Registers`) statics. Aligned pairs for `u8`: `P1 (R2,R3)`, `P2 (R4,R5)`, ..., `P5 (R10,R11)`; `R12` takes singles only. |
| `R13 R14 R15` | scratch `S1..S3` (and/or/xor, equality chains) |

That is **11 allocatable nibbles**, the same capacity as the old route's `v2..v12`.
(A smaller scratch set would free registers; non-goal for v1.)

Allocation (deterministic: ties go to the lowest register, so images are reproducible):

1. **Intra-function.** Build basic blocks from `label`/`jmp`/`jmp_if_*`; solve
   backward liveness to a fixpoint; build live intervals on the linear order,
   extended across loop back-edges; linear scan with pair alignment. **No
   spilling** (there is nowhere to spill): failure is `regs-exhausted`.
2. **Inter-function (static frames).** The call graph is acyclic and at most 3
   frames deep (`legalize` guarantees it). Let `need(f)` be the registers `f`
   uses after step 1. Frame base: `base(main) = R2`; `base(g) = max over callers f
   of (base(f) + need(f))`. A callee's window is therefore disjoint from every
   register of every (transitive) caller, so **no variable is clobbered by a
   call and nothing needs saving**; this fixes exactly the defect found in
   section 1.4. Pair alignment is **absolute**, not relative to a frame base:
   `base(g)` is rounded up to the next even register whenever `g`'s frame contains
   a `u8` at its first position, and the allocator numbers pairs by absolute
   register. Parameters sit at `base(g)+0..`; the caller writes arguments
   there before `JMS`. Requirement: `base(g)+need(g) <= R12+1 - statics`. This
   is conservative (a caller's dead registers still reserve space). Counting only
   registers live across the call site is a permitted optimisation, but then the
   caller's argument moves into the callee's parameter registers can overlap the
   caller's own live registers, so the call site must emit those moves as a
   **parallel move** (sequentialised with a scratch register), and the hostile
   tests of section 8.2 must pass. Under plain frame stacking the callee's window
   is disjoint from every caller register, so an argument local can never sit in
   a parameter register of the callee and `f(b, a)` needs no parallel move; the
   old route's `f(b, a)` defect (section 1.4) came from having no frame
   separation. Parallel moves exist only if the optional optimisation is taken.
3. **Observable locals.** Ingot-4 has no I/O; the final register file is the
   program's only output channel (PF46 section 7.4 debug peek). So with
   `keep_main_locals` (default on for `Ingot4`) the registers of `main`'s
   top-level `let`s and of its return value are never reused. Block-scoped
   variables (loop bodies, `if` arms, the `for` variable) are not observable and
   may be reused. Dead-code elimination and copy propagation must **not** remove
   or merge a pinned `main` local.
4. The sidecar `Image.vars` lists, for every function, each source variable with
   its width and registers. It is what lets section 7 state expectations in
   source terms.

### 4.3 Control flow, `JCN` pages, relaxation

- Two passes: size every instruction, assign addresses, then patch operands.
  Operand fixups are 12-bit absolute for `JUN`/`JMS`, 8-bit page offset for `JCN`.
- **`JCN` reaches only the 256-byte page of the *next* instruction** (PF46 row 10).
  If the target is on another page, emit the **relaxed pair**
  `JCN !cond, +4; JUN target` (invert condition bit 3, i.e. `0x4 <-> 0xC`; the
  skip target is `addr + 4`, the byte after the `JUN`).
- **Padding.** The relaxed pair needs its skip target on the page of the `JUN`
  (the instruction after the `JCN`). With the `JCN` at page offset `0xFC` or
  `0xFD` the skip target falls on the next page while the `JUN` is on this one,
  so pad with `NOP` (`0x00`) until the `JCN` starts the next page. At `0xFE` and
  `0xFF` the `JUN` itself is already on the next page, so no pad. This corner is
  the likeliest silent miscompile and has its own hostile tests.
- **Termination.** Padding makes sizes non-monotone (inserting a `NOP` moves later
  code, which can put another `JCN` at a different offset and remove a pad that
  was there), so "sizes only grow" is not an argument. Algorithm: *sticky
  relaxation*. (1) The set `R` of relaxed `JCN`s only grows: a `JCN` once relaxed
  stays relaxed even if a later layout would not need it. (2) Each round does one
  forward sweep from address 0 that lays out code given `R`, inserting pads where
  the rule above requires, and adds to `R` every `JCN` whose target is off-page in
  this layout. (3) Stop when a round adds nothing to `R`; the final layout is the
  last sweep. `R` is bounded by the number of `JCN`s, so there are at most `n + 1`
  rounds; a hard cap of `n + 2` rounds returns `branch-range` if it is ever hit.
  A test builds the oscillation case (a pad inserted for one `JCN` shifts a second
  `JCN` across a page so that its relaxation changes the first one's offset); it
  must converge, and a mutation test (non-sticky `R`) must fail. If S6b cannot
  build a real oscillation case from Nib or IIR source (it must try, by searching
  small generated layouts), the mutation test instead drives the relaxer with a
  synthetic layout function that does oscillate when `R` is not sticky, and S6b
  records that no source program reaches the case; sticky `R` stays as defence.
- With `pc_bits = 8` (Tiny Tapeout) every address must fit one page; `JUN`/`JMS`
  high nibble is 0; an image over 256 bytes is `rom-overflow`. Relaxation never
  arises at `W=8`.
- This reading of the page rule is taken from PF46; slice S6b must pin it with a
  test on **both oracles and the netlist** before the emitter relies on it
  (those machines are the authority; this spec is not). All three machines share
  one page rule, so a wrong-page `JCN` is **not** caught by lock-step; it is caught
  only by the source-level expectations (section 7.2) and the page hostile tests
  (section 8.2).

### 4.4 Calls and the 3-deep stack

`_start` uses stack level 1, `main -> a` level 2, `a -> b` level 3. A fourth
nested `JMS` overwrites the oldest return address on all three machines, which
**agree with each other** (PF46 section 5), so lock-step cannot detect it. The only
protections are the legaliser (`call-depth`, `recursion`) and the image gate
(section 5, which recomputes the depth from the `JMS` targets in the bytes).
A helper routine called from a leaf (future `mul`) counts as one more call edge.

### 4.5 Termination

`Ingot4`: `main`'s `ret` is `BBL 0` back into `_start`, which executes `HLT`
(`0x01`; PF46 row 14: stop, `PC` ends one past the `HLT` byte on all three
machines). `Full4004`: a two-byte self-loop `JUN <own address>`. The existing
`JUN 0x000` "halt loop" is **not** used by the module path (it restarts the program).
Final `ACC` is `0` (from `BBL 0`). The final `CY` is whatever the last arithmetic
left; the corpus table records it per program instead of assuming 0
(`programs/rust/ingot4-golden/src/corpus.rs` currently says "All halt with
`ACC = 0` and `CY = 0`"; slice S13 relaxes that).

### 4.6 Instructions the backend must never use

Anything outside PF46's 21 opcodes, even where it would be shorter:
`INC`, `ISZ`, `DAC`, `STC`, `DAA`, `KBP`, `JIN`, `FIN`, `SRC`, `RDM`, `WRM`, `DCL`,
`WR0-3`, `RD0-3`, `WMP`, `WRR`, `RDR`, `WPM`, `SBM`, `ADM`. Equivalents inside the
subset: `x + 1` is `LD x; IAC`; `x - 1` is `LD x; CMA; IAC; CMA`; carry set is
`CLC; CMC`. The `Full4004` profile with `statics: Ram` is the only configuration
that emits `SRC RDM WRM DCL`.

### 4.7 Reproducibility and tests for the emitter

Every emitted program is run on `intel4004-simulator` and compared with two
independent legs (section 7.2 explains why two): the IIR interpreter (`vm-core`)
on the narrow IIR, and the **same Nib source in `Widths::Wide`** on `vm-core`
or a wide backend. Exhaustive ranges: all 256 `u4` pairs per binary op; all 65,536
`u8` pairs for `add`, `sub` and the six comparisons. To keep that affordable, the
`u8` pairs run as **one compiled function** `fn f(a: u8, b: u8) -> u8` with the
operands **injected into its parameter registers** (named by `Image.vars`) before
each run, starting the simulator at the function's `symbols` address with a
return stub; not 65,536 compilations. `Intel4004Simulator` already exposes public
`registers`, `pc`, `accumulator` and `load_program`
(`intel4004-simulator/src/lib.rs:246-257, 365`), so injection on the simulator
needs no new API; whether the gate-level and netlist adapters of `cpu-lockstep`
allow the same is checked in S9 (section 11.1). A further independent oracle is
arithmetic written in the test (`(a+b)%16`, `a<b`), as
`nib-u4-compiled-conformance.md` does.

### 4.8 `op_support` and LANG83

ING01 section 6.2 requires each backend to publish `op_support` (LANG83 "Backend
contract"). `intel4004-backend` and `ingot4-backend` each get one, returning
`OpSupport::Lowered` for the rows marked Lowered in section 3.4 and
`Refused(reason)` otherwise. Adding the two columns to `lang-aot`'s `Backend` enum
(`lang-aot/src/op_check.rs:65-85`, "the nine lang-aot backend columns") touches the
LANG83 conformance tables, so it is a separate, later slice (S17); until then the
legaliser's own refusals are the gate.

### 4.9 Spec edits that follow

`intel4004-backend.md`: replace the "No cross-function `call`" / "No arithmetic,
comparison, or branch ops" non-goals with a pointer to this section and document
`compile_module`. `PF46-ingot-4-cpu.md`: correct section 3.2 and 7.1 (statics are
not supported by the old route; they are registers on Ingot-4 under the section 6
decision), correct section 5 ("Nib already refuses ..." becomes "the
compiler refuses ... since slice S3"), regenerate the section 10.3 hex block
(section 7.4). `nib-u4-compiled-conformance.md` stays valid (it is the JIT/VM
oracle).

---

## 5. `ingot4-backend`: the profile as a hard gate

### 5.1 Shape

`ingot4-backend` is the thin crate ING01 section 6.2 describes: it wraps
`intel4004-backend::compile_module` with `Profile::Ingot4`, registers the target
name `ingot4` in `lang-aot`, and owns the **image gate**. It implements the
`Backend` trait only for `compile_function` on trivially compilable single
functions (so `jit-core` can still name it); real work goes through the module
path.

### 5.2 The gate

```text
check_image(bytes: &[u8], limits: &ProfileLimits) -> Result<ImageReport, Vec<GateViolation>>
```

It never looks at the compiler's intermediate state: it decodes the **bytes**, so
a code path in the backend that forgets the profile cannot bypass it (ING01
section 6.5). It reuses `ingot4_isa::opcodes::decode` (`ingot4-isa/src/opcodes.rs:52`),
the repository's independent table of the 21 opcodes and their lengths, rather
than a second copy. Algorithm: linear sweep from address 0 by instruction length;
then follow every `JCN`/`JUN`/`JMS` target.

| Rule | Violation if ... | Why |
|---|---|---|
| Opcode | `decode(byte) == None` at an instruction boundary (this covers every Tier C and D opcode: `SRC RDM WRM INC ISZ DAA KBP ...`) | The netlist executes them as `NOP` while the oracles execute or reject them; the machines disagree (PF46 sections 4.3, 10.1) |
| Length | a 2-byte instruction is cut by the end of the image | |
| `JCN` condition | bit 0 (the `TEST` pin) set | both oracles hard-wire `TEST = 0` (PF46 section 10.1), so no oracle can vote |
| Targets | `JUN`/`JMS`/`JCN` target outside the image, or not the first byte of an instruction (a `JCN` operand is an 8-bit offset *on the page of the next instruction*, so it cannot leave that page by construction; only the landing byte is checked) | landing in an operand byte executes it as an opcode |
| ROM size | image longer than `2^pc_bits` | the netlist `PC` wraps at 256 when `W = 8`, while neither oracle wraps there (PF46 section 10.1) |
| Fall-off | any reachable fall-through (the next sequential instruction of a non-terminating instruction) leaves the image | falls into unprogrammed ROM |
| Stack depth | the graph of `JMS` targets reachable from address 0 has a cycle or a path with more than 3 pushes (including the `_start` push) | silent return-address overwrite; the oracles agree, so lock-step is blind |
| Termination | no `HLT` is reachable from address 0 (profile `Ingot4`) | the image could never stop; hand-assembled images such as `U1` end in `HLT` too, so the rule does not require the `_start` shape |

The gate returns an **opcode histogram** (counts for each of the 21), so the
measured subset ING01 section 6.5 asks for is a by-product: the union over all
accepted corpora, with `TCS` expected to stay at zero and `NOP` appearing only as relaxation padding (section 4.3; the B8 program asserts a non-zero count). A new language
that needs an opcode outside the 21 is a recorded chip change (ING01 section 6.5),
and shows up as a gate failure, never as a silent byte.

Two rules that were considered and dropped because they cannot fire: an odd `FIM`
register field (an odd low nibble under `0x2_` is `SRC`, which `decode` already
rejects), and a `JCN` off its page (by construction, above). A `JCN` that jumps to
the *wrong* page under a rule all three machines share is invisible to the gate and
to lock-step; see section 4.3.

**The sidecar is trusted output.** `Image.vars` says where each observable lives,
and a wrong map would make the source-level check read the wrong register and
still agree. So the crate also exports `check_varlocs(&[VarLoc], &[(caller, callee)], &ProfileLimits)`, run by
the harness independently of the allocator: every observable `VarLoc` is in
`R2..R12`, each `u8` is an aligned pair, no two observable `VarLoc`s overlap, none
overlaps the static area or a scratch register, and each function's window lies
above its callers' (the call edges are an input precisely so this can be checked
independently of the allocator). It has negative controls and mutation tests like the gate.

The gate has negative controls: for each rule, a hand-built image that violates
only that rule and nothing else, plus a mutation test that deletes each rule in
turn and requires a test failure (the repository's mutation-control pattern,
`cpu-lockstep/tests/mutation_control.rs`).

`U1` (hand-assembled, `code/specs/data/ingot4/golden/U1.asm`) has no Nib source,
so it can never be "compiled via IIR". It is run through the same gate (it must
pass), and keeps its role as the hand-written carry-instruction case (section 7).
The same goes for the frozen old-route images (section 7.4).

---

## 6. The statics decision (DECIDED 2026-12-14: option A)

**The situation.** The Nib frontend emits statics as `global_load`/`global_store`
(section 1.1). `intel4004-backend` lowers them to 4004 data RAM: `LDM bank; DCL;
FIM P0; SRC P0; WRM/RDM`, or `WR0-3/RD0-3` for status characters, up to 320
nibbles (`intel4004-backend/src/lib.rs:312-352`, PR #13785). Ingot-4 **has no
RAM** and implements none of `SRC RDM WRM DCL` (PF46 section 4.3 Tier C, "Not in
v1"; PF46 section 7.1 "Data RAM: No"; ING01 section 6.4 "Ingot-4 (Nib only: no RAM)").
So an Ingot-4 image containing those bytes would be refused by the gate, and
without the gate it would run as `NOP`s on the netlist and as real RAM accesses on
the oracles, a silent three-way disagreement. A static used in Nib today
works on the full 4004 target and on no Ingot-4 image.

**Not a parity question.** The old route does not support statics at all
(section 1.4), so no committed golden depends on them. The decision is about a
*new capability* for Ingot-4, not about preserving behaviour.

### 6.1 The options

| | **A. Registers** | **B. Add PF46's RAM profile** | **C. RAM only on the full 4004; refuse on Ingot-4** |
|---|---|---|---|
| What | On `Ingot4`, statics live in dedicated registers carved from the top of `R2..R12` for the whole program (`u4`/`bool`/`bcd` one nibble, `u8` one aligned pair); initial values are stored at the top of `main` as today; `global_load`/`global_store` become register copies. Programs whose statics plus frames exceed 11 nibbles are refused (`statics-over-budget`). On `Full4004` the RAM lowering stays. | Add Tier C (`SRC RDM WRM`, at least bank 0 = 64 nibbles; the current lowering also uses `DCL` and `WR0-3/RD0-3`) to the chip. | `Ingot4` profile `statics: Refuse`: any `global_*` is `statics-over-budget` ("needs RAM; Ingot-4 has none"). `Full4004` keeps RAM. |
| Chip change | **None.** | Large. PF46 section 5 counts 129 flops for the whole CPU at `W=12` (113 at `W=8`); 64 RAM nibbles is 256 more flops, roughly tripling state. PF46 section 7.2 estimates 1,500-2,500 cells and says one Tiny Tapeout tile is "*possibly*" enough already; no free pins for external RAM (section 7.3). The ISA step model, decoder miter, whole-CPU refinement (#20806), netlist, golden corpus and the M2 proof work all change. | None. |
| Compiler cost | Allocator reserves a static area (~200 lines); register-copy lowering; tests. | None (existing lowering) plus a gate rule. | One refusal rule. |
| Language cost | Statics usable, but they compete with locals for 11 nibbles: a program with 4 statics has 7 left for the deepest call chain. | Statics fully usable (up to the RAM size). | Nib programs with `static` do not run on Ingot-4 at all. |
| Proofs | Nothing new; the 21-opcode contract and per-run proofs (#21021) are unchanged. | Contract `ingot4.isa.step` changes (VER29); every checked claim is redone. | Nothing new. |
| Risk | A program silently overlapping a static with a callee frame: prevented by allocating the static area first and bounding every frame below it, with a hostile test (section 8). | Scope creep for one language feature the corpus does not use. | Surprises users who read NIB00 ("`static` variables ... allocated at link time"). |
| Matches ING01 | Yes: section 6.3 lists "static frames: every local gets a fixed slot" as the shared pass; here the slot is a register. | No: contradicts ING01 section 6.4 ("no RAM"). | Yes. |

### 6.2 Decision

**Adopt A, with C's refusal as its overflow behaviour, and keep RAM on the full
4004 target.** In other words: on `Ingot4`, statics are registers; if they do not
fit, the compiler says so and names the budget; the existing RAM lowering stays on `Full4004`, and its end-to-end test
(`lang-aot/tests/end_to_end_smoke.rs:1512`) is rewritten by S11a (section 1.2).
Reasons:

1. It needs no chip change, so the verified 21-opcode contract and the Tiny Tapeout
   area estimate are untouched. The principle (ING01 section 1, "the subset
   follows the compiler") is that Ingot-4 is sized to what Nib emits, and Nib on
   Ingot-4 is the register-machine program the language was designed around.
2. Statics are small in practice (NIB00's examples use one or two); 11 shared
   nibbles are enough for the corpus and the examples.
3. It costs about as much as C plus one allocator rule and gives Nib's one
   state-holding feature a home on the one chip we are building.
4. B stays available: if a future corpus genuinely needs more than a handful of
   static nibbles, that is a *recorded chip change* (ING01 section 6.5) and the
   `Registers` policy is the fallback until then.

**Status: decided.** The owner chose **A** on 2026-12-14: statics are registers
on Ingot-4, a program that does not fit is refused, and RAM stays on the full
4004. Slice S11 is split: **S11a** keeps RAM statics working on `Full4004`
through the module path (a prerequisite of S12, because the existing Nib `bcd`
static test depends on it), and **S11b** adds register statics on `Ingot4`.

**Deferred future work (owner note, 2026-12-14).** A full-compatibility
"Ingot-4004" chip (issue #21427), implementing the whole 4004 instruction set (RAM, `DAA`,
`INC`, `ISZ`, I/O, ...), may come later. It would host option B's RAM statics and
`bcd` arithmetic natively and would be a separate chip with its own profile. Nothing
in this spec builds toward it except that `Profile` keeps `Full4004` distinct from
`Ingot4`. No work is scheduled.

---

## 7. Acceptance

### 7.1 Definition of done

The IIR route "compiles the Ingot-4 corpus" when **all** of the following hold for
every program in `{G1, G2, G3, G4, G5, G5e, G6, G7}` (`G5e` is the else-arm
variant of `G5`; PF46 section 10.3 lists it separately) and for the new B-series
programs of section 7.5:

1. `lang-aot --emit=ingot4 <name>.nib` succeeds (narrow frontend, legaliser,
   `compile_module`, gate) and writes `<name>.bin`, `<name>.hex` (Intel HEX via
   `intel-4004-packager`) and `<name>.map.json` (`Image.vars` and `symbols`).
2. The gate passes, and the histogram contains only the 21 opcodes.
3. The image runs to `HLT` on `intel4004-simulator`, on `intel4004-gatelevel`
   and on the Ingot-4 netlist in lock step, under the one shared step bound
   (`programs/rust/ingot4-golden/src/pipeline.rs`, `STEP_BOUND`), at **`W=8` where
   the image fits 256 bytes, otherwise at `W=12` with a recorded `rom-overflow`
   for `W=8`** (a recorded refusal, not a failure). G1-G7 and G5e are expected to
   fit `W=8`. Some B-series programs cannot: `and` costs 88 bytes per nibble, so
   `u8` `\|` or `^` is about 200 bytes and B5 (and probably B1) will not fit 256.
4. The final state agrees with the **source-level expectation** of section 7.2.

`U1` is not part of "compiles via IIR" (it has no Nib source; section 5.2). It
stays in the corpus, assembled by `intel-4004-assembler` (not a Route-A package,
so it survives Phase 3), must pass the gate, and must still agree three ways.
The Nib programs jointly must exercise `CLC CMC TCC` (they will, through
comparisons and `+?`); `CLB RAL RAR` through `&`; `TCS` stays "implemented, not exercised" (PF46 section 4.3). `NOP` appears only as relaxation padding, so it is exercised exactly by B8 at `W=12` (section 4.3); every other Nib program has a `NOP` count of zero.

### 7.2 Source-level expectations (the independent oracle)

`ingot4-golden`'s corpus table records the register file as measured on the old
route and says so: "it guards against drift, it is not independent evidence of
correctness" (`programs/rust/ingot4-golden/src/corpus.rs`, header). The IIR route
changes the register numbers (section 4.2: frame stacking, pairs), so a register
table cannot be the oracle. The oracle becomes **a table of source variables**,
written from the program text, checked through `Image.vars`:

| ID | Source variables of `main` at halt (observable locals + return) | Note |
|---|---|---|
| G1 | `a=5 b=7 c=12` | |
| G2 | `f0..f7 = 0 1 1 2 3 5 8 13` | `f7 = 13` fits `u4` |
| G3 | `y=6` | `inc` returns `5 +% 1` |
| G4 | `x=100 y=27` (`u8`) | **intentionally differs** from the old goldens (old: `R2=1 R3=11`, the second literal overwrote the first; section 1.4) |
| G5 | `a=3 b=9` | then arm |
| G5e | `a=4 b=1` | else arm |
| G6 | `p=12` | `mul(3)` = 4 additions of 3 |
| G7 | `a=13 b=5` | `a = F(7) = 13`, `b = F(8) = 21 mod 16 = 5`; `t` and `i` are block-scoped, not observable |

These values are derived from the source by hand here. Two further legs check
them, because `vm-core` running the *narrow* IIR shares the narrow frontend with
the compiled image and so is not independent of a frontend defect:

1. **Narrow leg:** `vm-core` on the narrow IIR.
2. **Wide leg:** the *same Nib source* compiled with `Widths::Wide` and run on
   `vm-core` or a wide backend (the RISC-V simulator already runs Nib).

`vm-core` returns only a function's return value (`vm-core/src/core.rs:448, 557`);
it has no accessor for `main`'s final locals. Mechanism: a **probe transform** on
the source. For each observable top-level `let x: T` of `main`, the harness builds
`fn main() -> T { <main's body> return x; }`, compiles it both ways, and reads the
return value. One compile per variable; independent of the 4-bit register layout.
A disagreement between the legs is a frontend defect (legs 1 vs 2) or a backend
defect (either leg vs the image). The hand-derived table above is the third check. `acc = 0` at halt is also
checked (from `BBL 0`). Register-level and byte-level numbers (step counts,
image lengths) are *recorded* in the regenerated `expect.json`, but they are
drift guards, not claims.

### 7.3 Three-way lock-step and the oracles' voting rules

The harness is `cpu-lockstep` (`run_lockstep`) with `SimulatorOracle`,
`GateLevelOracle` and `ingot4_oracles::NetlistOracle` (PF46 section 10.1). Places
where the oracles cannot vote, from PF46 section 10.1, and how the gate removes
each from the Route-B corpus:

| Cannot vote on | Removed by |
|---|---|
| Tier-D bytes (oracles reject, netlist runs `NOP`) | gate rule "Opcode" |
| PC wrap at 256 bytes with `W=8` (netlist wraps, oracles do not) | gate rule "ROM size" |
| PC after `HLT` | `HLT` only as the `_start` epilogue; the three agree (one past the byte) |
| `TEST` pin (oracles tie it to 0) | gate rule "`JCN` condition" |
| Equal step bound | one `STEP_BOUND` (10,000) shared by all runs; larger B-series programs get a per-program bound below `MAX_STEP_BOUND` |

Stack overflow is a *fourth* place where the oracles agree on a wrong answer; it
is closed by `call-depth` and the gate's stack rule, not by voting.

### 7.4 Regenerating the corpus (documented differences)

**The old images are kept, frozen** (not overwritten). They are valuable CPU
evidence: three machines agreed on them. They are renamed `OLD-G1 ... OLD-G7,
OLD-G5e` (files `OLD-*.hex` and `OLD-*.expect.json`, no `.nib`), added to
`ingot4-golden` as a `hex` kind (like `U1`'s `asm` kind), and described at
**machine level** only, never as the meaning of a Nib program. For example,
`OLD-G4` is "two `FIM P1` in a row: `R2=1 R3=11`". Which old expectations are
wrong at source level: **only G4** (the two `u8` lets share a pair, so
`x = 100` is lost). G3 and G6 are correct only because nothing is live across
the call. G1, G2, G5, G5e and G7 are unaffected. The old three-way lock-step
results stay valid as evidence about the CPU.

New images take over the names `G1 ... G7, G5e`:

1. The committed `<name>.hex` files for the new names are produced by
   `lang-aot --emit=ingot4`. `ingot4-golden` stays dependency-light (it reads
   committed hex; `programs/rust/ingot4-golden/src/pipeline.rs:1-30`). The
   "committed hex == compiler output" check moves to a `lang-aot` (or
   `ingot4-backend`) test that replaces
   `nib-compiler/tests/ingot4_golden.rs` (`the_ingot4_nib_sources_compile_to_the_committed_images`).
   The issue text calls this test `ingot4_golden_images.rs`; at `a89a2c28fed`
   the file is `ingot4_golden.rs`. The old images stop being compiler output
   once S18 deletes `nib-compiler`, which is why they are frozen as hex entries.
2. `ingot4-golden gen` regenerates `<name>.expect.json` (bytes, steps, registers,
   `pc`, `carry` as recorded). The corpus table gains the source-variable
   expectations and loses the "all halt with `CY = 0`" assumption.
3. `PF46-ingot-4-cpu.md` section 10.3: the table and printed hex block are
   regenerated for the new images; the old table moves to an appendix
   "measured on the old route", with the machine-level descriptions. The test
   `the_pf46_10_3_hex_images_match_the_generated_corpus` covers both.

| What changes | Old route | IIR route | Reason |
|---|---|---|---|
| Image bytes, length, steps | PF46 section 10.3 | regenerated | different instruction selection; no byte parity is claimed or wanted |
| `R1` | return value | return value | convention kept |
| Register numbers of `main`'s locals | `R2..` in declaration order | `R2..` in declaration order while live; callee frames start above `main`'s frame | frame stacking (section 4.2). A test, not this sentence, decides |
| Callee parameters and locals | share `R2..` with the caller | above the caller's frame | fixes the clobbering defect (section 1.4) |
| G4 | `R2=1 R3=11` | `x` in `P1`, `y` in `P2` (`R2=6 R3=4 R4=1 R5=11`) | `u8` is now real |
| Final `CY` | 0 in every golden | recorded per program | section 4.5 |

These rows are predictions until slice S13 measures them; S13 replaces the word
"expected" with measured numbers. Every consumer of the old images is re-run
(`ingot4-netlist`, `ingot4-oracles`, `cpu-lockstep` `tests/integration_golden.rs`,
`ingot4-golden check`, `ingot4-proofs`). #21021 (per-run proofs) should be scheduled
**after** S13 so it is done once, on the final images.

### 7.5 The B-series: Route-B-only programs

The old corpus is also the *old route's reach*; programs the old route could not
compile (or miscompiled) are where the IIR route earns its keep. New programs,
each with a source-variable expectation and all through the same acceptance:

| ID | Exercises | Why it is new |
|---|---|---|
| B1 | `u8` `+%`, `-`, all six comparisons, over boundary values (0, 1, 15, 16, 127, 128, 255); also a `for i: u8` loop crossing 15 to 16 | old route's `u8` was wrong (section 1.4); may exceed 256 bytes (section 7.1 item 3) |
| B2 | A caller with live locals across a call (`let a = 9; let y = inc(5);`, expects `a == 9`) | clobbering defect |
| B3 | Two-edge call chain `main -> a -> b` (the deepest legal) | `call-depth` boundary |
| B4 | `+?` on `u4` and `u8` | old route refused `+?` |
| B5 | `&`, `\|`, `^`, `~` over all 256 `u4` pairs (batch of programs or one looped program) | old route refused three of four |
| B6 | `while` with a `u4` counter, nested `if`/`else` | old route refused `while` |
| B7 | `&&`, `\|\|`, `!` over comparison results | short-circuit lowering through jumps |
| B8 | Branches straddling a 256-byte page (a long loop body) | `JCN` relaxation (section 4.3), only meaningful at `W=12` |
| B9 | Statics in registers (decision A) | new capability |

### 7.6 LANG106 Phase 2 parity rows, then Phase 3

LANG106 Phase 2 (line 191) requires each Route-A wrapper's programs to pass
through `lang-aot` with the matching `--emit`, or be recorded as an
expected-failure row plus an issue (CI-S15 pattern). For `nib-compiler (4004)`:

| Row | Test | Until S12 (rows added by S0b) | After |
|---|---|---|---|
| G1-G7, G5e | `lang-aot` test: compile `--emit=ingot4`, run, compare source-level expectation | expected-failure rows on `--emit=intel4004` naming the exact refusal (the CI-S15 pattern: fails loudly when the gap closes); `--emit=ingot4` does not exist until S12, which moves the rows to it | passing, on `--emit=ingot4` |
| Old-route unit programs in `nib-compiler/tests/{control_flow,expressions,codegen_regressions,wrapping_add,failclosed}.rs` | each becomes a `lang-aot` row, one per program | expected-failure rows with an issue each | passing, or a documented refusal that matches the old route's own fail-closed behaviour (`failclosed.rs`) |
| `nib-compiler/tests/ingot4_golden.rs` | replaced by the "committed hex == IIR-route output" test | stays on Route A until S13 | deleted with `nib-compiler` |
| Documentation | `code/sites/products/docs/compiler-paths.md`, `portfolio-packages.json`, `learning/.../intermediate-representations.md` (LANG106 Phase 2) | | updated |

**Phase 3 for Nib** (slice S18; after S13, S14a, S14b and S15 are green and
#21114 is closed) deletes **only** `nib-compiler`, `ir-to-intel-4004-compiler` and
`intel-4004-ir-validator` (confirm with `cargo tree -i` that nothing else depends
on the last two) with their BUILD/workspace entries and their allowlist entries in
`code/specs/data/compiler-ir-freeze/allowlist.json`. **`nib-ir-compiler` stays:**
`nib-wasm-compiler`, `nib-jvm-compiler`, `nib-clr-compiler` and
`ir-to-jvm-class-file` depend on it, and those wrappers have their own LANG106
Phase 2 rows (`iir-to-wasm`, `iir-to-jvm-class-file`, `iir-to-cil-bytecode`).
`nib-ir-compiler` is deleted by the later Phase 3 PR that removes the last of
them. (An earlier draft of this spec listed it in S18; that was wrong.) The Rust
Nib cell of `code/scripts/compiler_ir_conformance.py` goes only when the last
wrapper does.
Check first that nothing still imports them: `ingot4-golden` and `cpu-lockstep`
read committed hex only (their `Cargo.toml` already avoids Route A);
`intel-4004-assembler` and `intel-4004-packager` are **not** Route A and stay.
Git history keeps everything retrievable.

---

## 8. Hostile tests, limits and the coverage gate

### 8.1 Limits

| Limit | Value | Diagnostic |
|---|---|---|
| Allocatable registers | 11 (`R2..R12`), minus static area | `regs-exhausted` / `statics-over-budget` |
| `u8` pairs | `P1..P5` (aligned), `R12` single only | counted in the above |
| Call edges from `main` | 2 | `call-depth` |
| Recursion | none | `recursion` (names the cycle) |
| Immediate | `u4`/`bool` 0..15, `u8` 0..255 | `const-range` |
| ROM | 256 bytes (`W=8`), 4096 (`W=12`) | `rom-overflow` |
| Image gate | 21 opcodes | `profile-violation` |
| Function count / IIR size | bounded by ROM; compile time bounded (section 8.3) | `rom-overflow` |

### 8.2 Hostile tests (each must have a test that fails if the rule is removed)

| Area | Cases |
|---|---|
| Constants | `u4` literal 16, 255, 2^63; `u8` literal 256, -1; `bcd` 10; `for` bound 16 on `u4`; literal that fits one use and not another |
| Registers | exactly 11 live nibbles (accepted), 12 (refused); 5 `u8` pairs + 1 single (accepted), 6 pairs (refused); pair alignment forcing a refusal that a naive count accepts; a `u8` parameter list longer than the frame |
| Calls | `main->a->b` (accepted), `main->a->b->c` (`call-depth`), self-recursion, mutual recursion, call to an undefined name, wrong arity, wrong argument width, call to a function that is unreachable from `main` (note, not emitted), `call_builtin print` |
| Statics (policy A) | statics filling all 11 nibbles with an empty `main` (accepted) and with one local (refused); a callee frame reaching into the static area; a `u8` static straddling the pair alignment; static written in a callee and read in the caller |
| Unlowerable ops | `mul`, `div`, `mod`, `shl`/`shr` (v0), `i64` arithmetic from a non-narrow module, `u16`, `str`, heap and `dyn_*` ops, `call_builtin` |
| Labels/jumps | duplicate label, jump to undefined label, jump out of the function, empty loop (`label L; jmp L`), a function with no `ret`, a `jmp_if_false` on a non-`bool` |
| Pages | a `JCN` at every offset `0xF0..0xFF` of a page with targets before and after the page boundary; relaxation making a later `JCN` leave its page (cascade); `W=8` image of 257 bytes |
| Hostile images (gate only) | every opcode of Tier C and D; a `JMS` into an operand byte; a `JCN` with the `TEST` bit; a `JMS` cycle; depth 4; a truncated final instruction; an empty image; a 4097-byte image |
| Binding and call shapes (S14a) | the shadowing and redeclaration cases of section 3.2; argument permutation `f(b, a)`; nested call `f(g(x), y)`; one callee reached from two callers at different frame bases; a call inside a loop; `return` inside a loop and inside an `if`; a `u8` destination aliasing a source (`x = y - x`); a `for i: u8` loop crossing 15 to 16; `+?` landing exactly on `MAX` (15 and 255) and one below; `main` declared with parameters (refused: `main-signature`); an unreachable function with an unlowerable op or a call cycle (a `note`, section 3.3) |
| Hostile source text | diagnostics quote source; escape control characters and bidirectional marks via `printable`; cap message length |

### 8.3 Fuzzing and properties

- **Random narrow IIR** (ING01 section 6.7 "random programs"): a generator of
  well-formed IIR modules over `{bool,u4,u8}` with the Lowered ops, bounded
  size, acyclic calls of depth <= 2, and bounded loops. For each module that
  compiles: run on `vm-core` and on `intel4004-simulator` from the image and
  compare `main`'s observable variables on the **narrow leg only** (there is no Nib source, hence no wide-mode leg; the independent second check is the oracle-versus-`vm-core` comparison itself plus the exhaustive tests of section 4.7). The generator builds the `NarrowInfo` itself: every top-level binding of `main` is recorded as observable and named `v0..vn`, and the return value is observed too. Modules the compiler refuses must be
  refused with a code from section 3.5, never a panic. Fixed seeds in CI; a longer
  run nightly.
- **Garbage images** (for the gate): random byte strings and random mutations of
  valid images; the gate must never panic and must accept an image only if a
  reference decoder (`ingot4_isa::opcodes`) agrees byte by byte.
- **Exhaustive**: all 256 `u4` pairs for each binary op; all 65,536 `u8` pairs
  for `add`, `sub` and the comparisons (section 4.7).
- **Bounds on the compiler itself**: IIR size, label count, call-graph size and
  live-range count are capped, each with a typed error (VER00 section 7.4.1
  rule, as the other Ingot crates).

### 8.4 Coverage gate

Line **and** branch coverage of at least 95% (before gating on *branch* coverage,
confirm the tooling reports it on the pinned toolchain; until then the gate is
line coverage plus rules 1-4 below) for each new crate (`ingot-legalize`,
`ingot4-backend`) and for the new modules of `intel4004-backend` (the repository
floor "WELL above 80%, 95%+ for libraries"; ING00's ladder rung 1). In addition:

1. Every refusal code of section 3.5 has at least one test that reaches it from
   source (not only from hand-built IIR).
2. Every gate rule of section 5.2 has a negative control and a mutation test.
3. Every row of section 3.4 marked Lowered has an execution test on
   `intel4004-simulator`, not only a byte-pattern test (a lesson in this repo,
   repeated: "bytes match" proves nothing about behaviour).
4. Wide-path non-regression: the serialised-IIR snapshot of section 3.2.

Order of work inside a slice follows the repository rule: spec text (this file) ->
failing tests -> implementation -> CHANGELOG -> README -> commit.

---

## 9. Nib on the other historical backends

Moved to `ING03-nib-on-historical-backends.md` (what "Nib works on all backends"
means, the subset matrix, the simulators that exist, the priority order and the
H0-H13 slices). Nothing in this file depends on it except that ING03 reuses the
narrow-width frontend mode (section 3.2) and the module-emitter design (section 4).

---

## 10. Slice plan

Rules for every slice: PR-sized (about 300-800 lines including tests); lands green
on its own; tests first; README and CHANGELOG updated (`CHANGELOG.d/` sharding
where the crate uses it); no change to a shared crate without the compatibility
lock named in the slice. "Issue (proposed)" is a title to file later; **none has
been filed**. Closing keywords go in the PR body (`Closes #n`), not in this file.

| Slice | What | Depends on | Size | Issue (proposed title) |
|---|---|---|---|---|
| **S0a** | Commit the **wide-output snapshot**: serialised IIR of every Nib program in the golden corpus, `lang_matrix.rs` and the `nib-iir-compiler` tests, under today's `compile_source`. Own early PR, before any narrow-mode code | none | ~300 (data) | `nib-iir-compiler: snapshot the wide-mode IIR before adding narrow mode` |
| **S0b** | `lang-aot` test: expected-failure rows for G1-G7, G5e on `--emit=intel4004`, one per program naming the exact current refusal (this also re-measures section 1.3); fails loudly when a row starts to pass | none | ~250 | `LANG106 Phase 2: expected-failure rows for the Ingot-4 golden corpus on lang-aot intel4004` |
| **S1a** | `nib-iir-compiler`: `CompileOptions { widths: Narrow }`, `compile_source_with`, the section 3.2 hint table (`u4`/`u8`/`bool` on every op and comparison), narrow `+?` and `for` increment lowerings, `const-range`, `for-bound-range`, `width-unknown`, `bcd-arith-unspecified`; wide output stays byte-identical to the S0a snapshot | S0a | 400-600 | `nib-iir-compiler: opt-in narrow-width IIR (u4/u8/bool hints, narrow +?)` |
| **S1b** | `nib-iir-compiler`: one register per binding (`name#n`), scope resolution, `NarrowInfo`/`Binding` records, `shadowed-binding` if the rename alternative is not taken, and the **wide-mode redeclaration test** (does wide mode share one register for two `let`s of one name; file a bug if so) | S1a | 300-500 | `nib-iir-compiler: unique register per binding and NarrowInfo` |
| **S2** | `intel4004-encoder`: encoders for `SUB IAC CMA CMC TCC JCN JMS BBL HLT CLB RAL RAR NOP TCS` plus operand-range checks; cross-check against `ingot4_isa::opcodes::decode` (dev-dependency) and `intel-4004-assembler` text | none | 300-450 | `intel4004-encoder: complete the PF46 21-opcode encoder set` |
| **S3** | new crate `ingot-legalize` v0: `legalize_module`, `TargetLimits`, `LegalModule`, refusal codes of section 3.5, call-graph depth and recursion, statics inventory, unreachable-function notes | S1a (unit tests can start from hand-built IIR; the `NarrowInfo` input needs S1b) | 500-800 | `ingot-legalize v0: width, op, label, call-graph and budget checks for narrow targets` |
| **S4** | new crate `ingot4-backend`: `ProfileLimits`, `check_image`, `check_varlocs`, opcode histogram; negative controls and mutation tests; accepts every committed `G*.hex` and `U1.hex`; S4 itself copies the current `G*.hex` to frozen `OLD-G*.hex` entries (section 7.4) so it needs nothing from S13 | none (decodes with `ingot4-isa`) | 400-700 | `ingot4-backend: profile image gate and VarLoc check` |
| **S5** | `intel4004-backend::alloc`: liveness, intervals, absolute pair alignment, frame stacking, observable locals, parallel moves only if the optional live-across-call optimisation is taken, `regs-exhausted`; pure, on CIR | none | 500-800 | `intel4004-backend: register allocator (liveness, u8 pairs, static frames)` |
| **S6a** | `compile_module` layout and straight-line ops: `_start`, `Termination`, `const mov add sub ret`, CIR width derivation and cross-check (section 4.1a), `Image.vars` | S2, S5 | 500-700 | `intel4004-backend: module emitter, layout and straight-line ops` |
| **S6b** | branches: `label`, `jmp`, `jmp_if_*`, `JCN` page rule pinned on both oracles and the netlist, sticky relaxation, `NOP` padding, oscillation test | S6a | 400-700 | `intel4004-backend: branches, JCN page relaxation and padding` |
| **S7** | `u4`/`bool` comparisons (six `cmp_*`), boolean normalisation; optional `cmp`+branch fusion behind a flag | S6b | 300-500 | `intel4004-backend: u4 comparisons` |
| **S8** | calls: parameter registers, return in `R1`, `JMS`/`BBL`, frame stacking across functions (parallel argument moves only with the optional live-across-call optimisation). Does not need S7 (tests use `mov`/`add` only) | S5, S6a | 500-800 | `intel4004-backend: calls with static frames` |
| **S9** | `u8`: `const` via `FIM`, `mov`, `add`/`sub` carry chains, six comparisons; the 65,536-pair single-function test; verifies the required `CMC` by the exhaustive check and corrects the wrong simulator comment at `lib.rs:926-928` | S6b, S7 | 500-800 | `intel4004-backend: u8 register pairs (add, sub, compare)` |
| **S10** | `and or xor not` for `u4`/`u8`; `+?` end to end | S6b, S9 | 300-600 | `intel4004-backend: bitwise ops and saturating add` |
| **S11a** | RAM statics on `Full4004` through `compile_module` (moves the existing lowering); rewrites `end_to_end_nib_bcd_static_runs_from_intel4004_ram` (section 1.2) | S6a | 300-500 | `intel4004-backend: RAM statics on the full 4004 through the module path` |
| **S11b** | register statics on `Ingot4`: the static area in the allocator, `statics-over-budget` | S5, S8 | 300-500 | `Ingot-4: statics in registers (decision A)` |
| **S12** | `lang-aot`: `--emit=ingot4`, `--emit=intel4004` for Nib through `compile_module`, `.bin` `.hex` `.map.json`, real parameter lists; end-to-end tests G1-G7, G5e against section 7.2 (both oracle legs); S0b rows flipped | S1a, S1b, S3, S4, S6a, S6b, S7, S8, S9, S10, S11a | 400-700 | `lang-aot: --emit=ingot4 and Nib through the module emitter` |
| **S14a** | hostile and limit suite (section 8.2, including the binding and call shapes) and B-series B1-B9 | S12 (S11b for B9) | 600-900 | `Nib on Ingot-4: B-series programs and hostile/limit tests` |
| **S14b** | random narrow-IIR generator and the two-leg differential (ING01 section 6.7), gate garbage fuzzing | S12 | 500-800 | `ingot-toolchain: random narrow-IIR differential and gate fuzzing` |
| **S13** | corpus regeneration and three-way lock-step: freeze the old images as `OLD-*` hex entries, regenerate `G*.hex`/`expect.json`, source-variable table, relaxed `CY`, PF46 section 10.3 and its appendix, replacement for `nib-compiler/tests/ingot4_golden.rs`; re-run `ingot4-netlist`, `ingot4-oracles`, `cpu-lockstep`, `ingot4-proofs` | S12, **S14a, S14b** | 500-800 (mostly data) | `Ingot-4 golden corpus: regenerate on the IIR route and lock-step three ways` |
| **S15** | LANG106 Phase 2 rows for the other `nib-compiler` tests (`control_flow`, `expressions`, `codegen_regressions`, `wrapping_add`, `failclosed`); doc and page updates (`compiler-paths.md`, `portfolio-packages.json`, `intermediate-representations.md`) | S12 | 300-600 | `LANG106 Phase 2: move nib-compiler tests to lang-aot rows` |
| **S16** | (optional) constant shifts in `ingot-legalize` plus backend | S10 | 300-500 | `Ingot-4: constant shifts` |
| **S17** | `op_support` for `intel4004-backend` and `ingot4-backend`; two new columns in `lang-aot`'s LANG83 check and conformance tables | S12 | 400-700 | `LANG83: intel4004 and ingot4 op_support columns` |
| **S18** | **LANG106 Phase 3 for Nib (narrow)**: delete `nib-compiler`, `ir-to-intel-4004-compiler`, `intel-4004-ir-validator`; allowlist entries. **Not** `nib-ir-compiler` (section 7.6) | S13, S14a, **S14b**, S15; #21114 closed | deletion PR | `LANG106 Phase 3: delete nib-compiler and the 4004 compiler-IR crates` |
| **N-lang** | `nib-type-checker`: enforce NIB00's call-depth (`main -> a -> b` at most) and no-recursion invariants (issue #21425; PF46 line 332 got a one-line note in the revision of this spec). **Step 0:** measure every existing wide-target Nib test and example (wasm, JVM, CLR, RISC-V, and the rest) against the proposed rule before switching it on for all targets; if any exceed depth 2, make the rule target-dependent or relax it, and say so. It must **not** refuse static declarations: statics work on the IIR route; the silent skip is `nib-ir-compiler`'s (issue #21424) and retires with the old route | none | 300-500 | `nib-type-checker: enforce NIB00 call-depth and no-recursion invariants` |

Dependency order:

```text
 S0a --> S1a --> S1b --> S3 ------------------------------+
 S2 ---------> S6a --> S6b --> S7 --> S9 --> S10 -----------+--> S12 --> S14a --+
 S5 ---------> S6a --> S8 ---------------------------------+     |      S14b --+--> S13 --> S18
 S4 ---------------------------------------------------------+    +--> S15 ------^
 S6a --> S11a -----------------------------------------------+
 S5, S8 --> S11b --> (B9 in S14a)          S0b (anytime)      S16, S17 after S12
```

The old section 10.2 (H0-H13) is now ING03 section 2.

---

## 11. What is not known, and decisions of record

### 11.1 Not known (to be measured by the slice named)

| Unknown | Where it is measured |
|---|---|
| The *current* Route-B result for each of G1-G7, G5e (section 1.3; disk exhausted during the first draft, and `add_u4` has landed since the issue was filed) | S0b |
| Whether wide mode misbehaves on redeclaration or shadowing (section 3.2) | S1b |
| Whether `#` is accepted in IIR register names by the serialiser and aot-core | S1b |
| Whether both oracles and the netlist implement `JCN`'s page rule exactly as PF46 row 10 words it | S6b |
| Whether the gate-level and netlist `cpu-lockstep` adapters can inject register values and start at an arbitrary PC (section 4.7; the simulator can) | S9 |
| Whether frame stacking refuses programs the old route "accepted" while miscompiling them (for example 8 nibbles in `main` and a 5-nibble callee needs 13 > 11) | S15 |
| Image sizes of G6, G7 and the B-series at `W=8` (old images are 41 and 37 bytes; limit 256) | S12 |
| Step counts (old goldens run up to 180 steps; B-series loops may need a per-program bound) | S13, S14a |
| Whether `ingot4-isa` and the oracles agree on every encoding the new encoder emits | S2 |
| Nib's own definition of unsigned subtraction on underflow (NIB00: "Borrows propagate for multi-nibble"; both routes wrap modulo `2^n`) | S1a |
| Whether the coverage tooling on the pinned toolchain reports branch coverage (section 8.4) | S3 |

### 11.2 Decisions of record (owner, 2026-12-14)

| # | Question | Decision |
|---|---|---|
| Q1 | Statics on Ingot-4 | **A: registers**; refuse (`statics-over-budget`) when they do not fit; RAM stays on the full 4004. A full-compatibility "Ingot-4004" chip may come later (issue #21427); **deferred future work, nothing scheduled** (section 6) |
| Q2 | Default ROM size for `--emit=ingot4` | **256 bytes** (Tiny Tapeout `W=8`); `--rom-bytes` widens (`W=12` = 4096) |
| Q3 | `bcd` arithmetic on Ingot-4 | **refuse** (`bcd-arith-unspecified`): `DAA` is outside the 21 opcodes |
| Q4 | Enforce NIB00's call-depth and no-recursion invariants in the type checker | **yes (default kept)**, with the caveat that the legaliser still enforces the same limits, because other frontends feed the same backend and the type checker only covers Nib |
| Q5 | `--emit=intel4004` for Nib moves to the module path | **yes**; the Nib `bcd` static end-to-end test is rewritten, not preserved (section 1.2) |
| Q6 | Observable `main` locals pinned by default on `Ingot4` | **on (default kept)**, with the caveat that it spends registers in `main`, and dead-code elimination and copy propagation must never remove a pinned local (section 4.2) |
| Q7 | Unreachable functions | **note (default kept)**, with the caveat that they are still checked and findings are reported as notes (section 3.3) |
| Q8 | Priority of the other backends | **harness, then 8008, then 8086, then the rest**; Z80 only because it is already close (ING03) |

### 11.3 Non-goals

No new Ingot-4 opcode. No RAM, interrupts or I/O on Ingot-4. No `mul`, `div`,
variable shifts or helper routines in v0. No `u16`, `u32` or `i64` on a nibble
target (those are B-M2 width chains). No non-Nib frontend on Ingot-4 in this spec
(the gate and legaliser are frontend-neutral, but Oct and Brainfuck acceptance is
ING01 B-M3). No change to any wide backend, the default Nib IIR, the `Backend`
trait, or the byte output of `compile`/`compile_function`. No deletion of Route A
for any language except the 4004 half of Nib on Rust (LANG106 scope; `nib-ir-compiler`
survives until its wasm, JVM and CLR wrappers move). The "Ingot-4004" chip is future
work, not part of this spec. Filing the issues above.

---

## 12. References

`LANG106-retire-compiler-ir-route.md` (Phases 2 and 3, the parity rule);
`ING01-ingot-scaling-roadmap.md` sections 2, 4.4, 6.2, 6.3, 6.5, 6.7, 6.8;
`ING00-ingot-cpu-family.md` (verification ladder); `PF46-ingot-4-cpu.md` sections
3.2, 3.3, 4.2, 4.3, 5, 7.1, 7.2, 10.1, 10.3, 16; `ISA-ingot4-step-model.md`;
`NIB00-nib-language.md` (types, safety invariants); `NIB04-nib-aot-via-lang-vm.md`;
`intel4004-backend.md`; `HISTORICAL-ARCH-BACKEND-MIGRATION.md`;
`nib-u4-compiled-conformance.md`; `LANG83-iir-standard-operation-registry.md`
(Backend contract); `LANG29-iir-direct-backends.md`; `ING03-nib-on-historical-backends.md`. Issues: #21114, #21126,
#21021, #20816, #21104. Lessons: `lang-full-n6-nib-u8-wrap-the-exit-code-matrix-can-t`,
`a-native-comparison-s-signedness-comes-from-the-cir-suffix-the-specialiser`.

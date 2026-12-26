# nib-conformance

A differential harness: the Nib reference interpreter (`nib-semantics`, an
independent implementation of `code/specs/NIB00-nib-language.md`) against the
compiler and **every backend**: native, LLVM, WASM, JVM, CLR, BEAM, the VM,
the JIT and RV32I on `riscv-simulator`. Issue #21487, part of epic #21471 (*Nib should be provably compiled to
all backends; don't stop at "support exists"*).

It lives in `lang-aot` as `tests/nib_conformance.rs` and this directory. It
answers one question per `(program, column)` cell, from **executed evidence**:
does the backend give the same `(r, S)` as the oracle? The answers are the
committed ledger, `nib-conformance-results.json`, and the human table made from
it, `nib-conformance-features.md`.

## Why a test inside `lang-aot`, and not a crate

* The runners must call `lang_aot::compile_*`, the same functions `lang_matrix.rs`
  uses, and `lang-aot` is where the sixty backend crates are already linked.
  A separate crate would depend on `lang-aot` and the oracle and gain nothing.
* The runners of `lang_matrix.rs` cannot be shared: they are private functions in
  a 32,000 line test file, they `panic!` on any failure (this harness must
  classify failures, not stop at the first), and they return exit codes already
  masked with `& 0xFF`. The toolchain steps are copied into `runners.rs` (same
  entry points, `clang`, `java`, `ilasm`, `dotnet`, `erl` invocations, same JVM
  launcher) and trimmed to what Nib needs.
* A test needs no `BUILD_windows` and no new package; the one new dependency is
  the in-repo, dependency-free `nib-semantics`, as a `[dev-dependencies]` path
  entry.

## What is compared: `(r, S)`

NIB00 N11 defines the observable result as `r`, the 0 to 255 value `main`
returns (0 for a void `main`), and `S`, the final value of every `static`.

* **`r`** is read from the *original* program on the full-width columns
  (WASM, JVM, CLR, BEAM, VM, JIT), so a backend that leaves 300 in a `u8` is
  caught there. Native and LLVM report an exit code, which is `r & 0xFF` and
  hides exactly that, so for them `r` is **also checked in-source**, at full
  width, by the observer program (below). A row with more than 250 statics gets
  several observer programs, one per block of 250, so no static goes unchecked;
  a row that needs an observer and cannot get one is a corpus error
  (`prepare` fails), never a quiet `pass`. `pass-8bit` is reserved for a cell
  that could only be checked modulo 256 and no current row is one, but `gen`
  treats losing evidence (`pass` to `pass-8bit`) as a regression. A void `main`
  is read as 0 (N11), but only for a program that really is void.
* **A known limit of the in-source `r` check:** it compares a local that `main`
  assigned from the `return` expression (`nibc_zz = EXPR; if nibc_zz != W`), not
  the value at the `return` site itself. A backend that wraps on the store to the
  local but returns the unwrapped value would pass it. Comparing `EXPR` directly
  needs parentheses, which trip #21472, so it is not done.
* **`S`** has no output channel on any backend (Nib has no output built-in), so
  the harness appends a function that compares each static with the oracle's
  final value *inside the compiled program* and returns the index of the first
  mismatch (`observe.rs`); `main` also compares its own result with the oracle's
  and returns a distinct code if it differs. One extra run per program, however
  many statics, no checksum collisions, and the comparison is the backend's own
  full-width compare. The original and the observer are **both** always run, so
  a cell with a wrong `r` still reports a wrong static. The rewrite is checked:
  the oracle must run the rewritten program to `r = 0` with the same statics.

The edge-biased bundles (`edge.rs`) put every operator result in its own static,
so the whole operator table is compared at full width.

## The `riscv32` column

The image `compile_file_to_riscv32_bin` writes is loaded at address 0 of
`riscv-simulator` and run until it halts; `r` is register `a0`, unmasked. The
exit service (status 2, a memory or stack fault) is a `crash`, never a result.
An image too large to leave 16 KiB of stack below 64 KiB runs on a 4 MiB
machine whose loader sets `sp`, which the entry stub preserves. The step budget
is 20,000,000: the longest corpus row takes 3,659,051 instructions.

## Classes

`pass`, `pass-8bit`, `wrong-result`, `compile-error`, `crash`, `interpreted` and
`partial-jit` (JIT only), `refused-ok`, `refused-wrong-reason`,
`accepted-but-should-refuse`, and `not-run (tool missing: X)`. See `ledger.rs`.
Failure details are normalised reasons (`timeout`, `signal`, the exception class,
the head of our own diagnostic), never a path or a timestamp.

**JIT honesty (#21482).** `JITCore::execute_with_jit` compiles eagerly but then
interprets `main`; the JIT's handlers only intercept a `call`. So this harness
compiles every function and runs the entry with `JITCore::execute`, which hands a
compiled `main` to the backend, and reads each reached function's `exec_count`
from `cache_stats`. A JIT cell is `pass` only if **every function the run reaches
executed as compiled code**; none is `interpreted`, some is `partial-jit`. Never
"jit ok". (Compiling is not running: an earlier version counted cached functions
and granted `pass` to runs where nothing compiled had executed.)

**Refusal rows.** For a program NIB00 refuses, the frontend must refuse cleanly,
no panic, no acceptance, and **for the rule under test**. Two ways to judge it.
(1) *By id.* If the message carries a NIB00 id token (`nib.E24-nonconst-init`:
`nib.E`, two digits, `-`, then `[a-z0-9-]+`, ending at the first other
character; backtick-quoted spans are ignored so a program's own text cannot
inject one), the **first** id decides: `refused-ok` iff it equals the row's
expected id exactly, else `refused-wrong-reason` ("refused as `<id>`"). The id
is the frontend's own statement of the rule it applied, so it is stronger
evidence than wording, and a wrong id fails even if the wording would have
matched. (2) *By wording*, only when the message has no id (parser errors, or a
frontend that predates the ids): `refused-ok` requires the kind of the message
to be one the row's catalogue id allows. Each
id has its own explicit list (`allowed_kinds` in `ledger.rs`, no catch-all): E08
needs a call/argument diagnostic, E03 a binary-expression one, E10 an unknown
function, and `Unsupported` is never enough. For a rule the frontend does not
implement the list names the message it would be expected to emit; when the
frontend adds the check with other wording, extend the list. Each row must be
refusable only for its own rule: a row is rewritten, not left, if another
(incidental) defect can refuse it (`let y: u4 = f(x)` is refused by the `let`
mismatch whatever `f` takes). A refusal for another reason is `refused-wrong-reason`,
which proves nothing about the rule. Rows must not use `true`/`false` incidentally
(#21479), so each tests only its own rule. One cell per row, in `frontend`.

## The ratchet

```bash
# check (the default): regenerate the ledger and compare it with the committed one
cargo test -p lang-aot --test nib_conformance -- --nocapture

# gen: record the new state (after a fix, or after changing the corpus)
NIB_CONFORMANCE=gen cargo test -p lang-aot --test nib_conformance -- --nocapture

# probe: run only matching rows and print every cell with its diagnostic
NIB_CONFORMANCE=probe NIB_CONFORMANCE_FILTER=issue2147 cargo test -p lang-aot --test nib_conformance -- --nocapture
```

`check` fails on **any** difference, in either direction: a cell that got worse
is a regression, and a cell that got better is also a failure until `gen` records
it, so every fix is written down. There is no `#[ignore]` and no quarantine.

**A missing toolchain is a skip, not a failure** (as in `lang_matrix`, where the
absence of a tool is the only legitimate skip): a cell that is
`not-run (tool missing: X)` on this host is left out of the comparison and
printed as a `SKIP` line; every cell that did run must match exactly. A tool is
*present* if it is on `PATH` (a lookup, not a spawn), and a present tool's cells
must run. To keep an absent toolchain from hiding a whole column, `check` fails
if a **required** column did not run: always `wasm`, `vm`, `jit`, and `native` on
Linux and macOS, plus whatever `NIB_CONFORMANCE_REQUIRE_TOOLS` names (a
comma-separated list of columns, or `all`; set it to `all` on a host that has
every toolchain, as the matrix hosts do). `gen` refuses to record a ledger with a
`not-run` cell, so the committed ledger is always whole.

`gen` also diffs against the committed ledger first, prints every REGRESSED cell
(good to bad, or a changed failure class) and refuses to write unless
`NIB_CONFORMANCE_ACCEPT_REGRESSIONS=1`. And a rule in `defects.rs` attributes a
cell to an issue only if that cell was **already failing in the committed
ledger**: a cell that has just started to fail is `NEW` until a person looks at
it (run `gen` once to record it, add the rule, run `gen` again).

Every failing cell carries the issue that explains it (`defects.rs`), or `NEW`
when none does; the `gen` run prints every `NEW` cell with its diagnostic.

Stages that run in this process (frontend, WASM, VM, JIT, the emitters) run on a
worker thread with a 512 MiB stack and a time limit, so a hang is
`crash: timeout` and deep recursion cannot abort the binary; a child process
that times out is killed with its whole process group (Unix) or tree (Windows,
best effort). A timed-out *thread* cannot be killed: it is abandoned and keeps
running (and holding its temporary directory) until it finishes or the test
binary exits; the directory is removed when the thread's guard drops, so an
endless loop would leave one behind in the OS temp dir. `exit_code` columns fold a negative Windows exit code the way
`lang_matrix` does, and executables carry the host's `EXE_SUFFIX`.

## Toolchains

`cc` (native), `clang`, `java` (with `JAVA_TOOL_OPTIONS` and `_JAVA_OPTIONS` removed for the
child), `dotnet` with a .NET 9 runtime (`dotnet --list-runtimes`) plus `ilasm` (from `~/.nuget/packages`, found by
`tests/clr_support`), `erl`, and the system linker. WASM, the VM and the JIT are
in-process.

## NIB00 N17 rows

`corpus/run/n17-*.nib` and `corpus/refuse/n17-*.nib` (90 rows) cover the four
conversion built-ins (`lo`, `hi`, `widen`, `digit`) and
`nib.E28-mixed-precedence`.  Run rows compare `(r, S)` with the oracle like any
other row, so no expected value is written down anywhere; refusal rows name the
catalogue id.  Two conventions matter when adding to them:

* a row that calls `hi` (lowered to `shr`) or uses `<<`/`>>` carries the `shift`
  feature tag, (the LLVM column had no shifts until #21477, and was attributed to that issue
  then);
* a run row's helper function must not share a name with one of its statics
  (the oracle refuses the program with E11): the rows use `conv` for the
  helper and `a` to `f` for statics.

## Layout

| Path | What |
|------|------|
| `corpus/run/*.nib` | programs the oracle accepts and runs |
| `corpus/refuse/*.nib` | programs the oracle refuses |
| `corpus/edge/*.nib` | the generated operator bundles (mirror of `edge.rs`, checked byte for byte) |
| `corpus/manifest.tsv` | kind, family, features, expected refusal id and origin of each file |
| `nib-conformance-results.json` | the ledger: every cell, its class and issues |
| `nib-conformance-features.md` | the feature-family x backend table |

`while`, `*` and `/` are not in Nib v1 (N13): no run row uses them, and a
program that does is a refusal row (E25).

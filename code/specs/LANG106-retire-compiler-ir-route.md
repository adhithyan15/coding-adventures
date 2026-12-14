# LANG106 — Retire the frontend → compiler-IR route

**Status:** Proposed (spec only; Phase 0 is this document).
**Decision (owner, 2026-12-09):** retire the route in **Rust** now and delete
it once its consumers have moved; **freeze** it in every other language, with
a CI gate against new dependents, and decide those languages later.
**Supersedes:** the one-line deprecation note in
[LANG29](LANG29-iir-direct-backends.md) §Context, which this spec makes
concrete (and corrects; see "What LANG29 got wrong").
**Precedent:** [HISTORICAL-ARCH-BACKEND-MIGRATION](HISTORICAL-ARCH-BACKEND-MIGRATION.md),
which retired the `iir-to-{arch}` crates the same way: deprecate, migrate,
prove parity, delete.

## Why

The repository grew two ways to turn a language into machine code.

```mermaid
flowchart LR
  subgraph A["Route A: compiler-IR (retiring)"]
    FA["brainfuck / nib / basic<br/>*-ir-compiler"] --> CIR1["compiler-ir<br/>IrProgram"]
    CIR1 --> OPT["ir-optimizer"]
    OPT --> BA["ir-to-ge225 / ir-to-intel-4004 /<br/>ir-to-jvm / ir-to-wasm / ..."]
  end
  subgraph B["Route B: IIR (the one route)"]
    FB["every *-iir-compiler"] --> IIR["interpreter-ir<br/>IIRModule"]
    IIR --> AOT["lang-aot / aot-core / jit-core"]
    AOT --> BB["*-backend crates<br/>and iir-to-* host VMs"]
  end
```

Route A couples every frontend to every target. A language that wants a new
target needs a new `<lang>-<target>-compiler` wrapper, and a target that
wants a new language needs that language to emit `IrProgram`. Route B
decouples them: a frontend emits IIR once, and every backend that accepts
IIR serves it. That is why IIR was introduced, and Route A has been harder
to maintain ever since, because each fix has to be made twice.

## Scope

| Language | What happens | Why |
|---|---|---|
| Rust | Decouple, migrate, prove parity, **delete** Route A. | Route B already covers every Route-A target in Rust (GE-225, 4004, 8008, RISC-V, JVM, CLR, BEAM, WASM). |
| Python, Go, TypeScript, Ruby, Perl, Lua, Elixir, Haskell | **Freeze.** Existing packages stay and keep their tests. No new package may depend on `compiler-ir`. | In these languages Route A is still the only compile-to-target path (for example Python BASIC → JVM, Go → RISC-V, Ruby/Perl/Lua → WASM). Retiring it there needs IIR frontends and backends ported first; that is a later, per-language decision. |

**Naming traps** (these are Route B despite the name, and are out of scope):
`twig-ir-compiler` (Rust) and `dartmouth-basic-ir-compiler` in TypeScript,
Ruby, Perl and Lua all emit IIR.

## The Rust inventory (origin/main, 2026-12-09)

Found with `cargo tree -i compiler-ir --workspace -e normal` in
`code/packages/rust`, then each crate's own `Cargo.toml`.

**Route A, to be deleted** (Phase 3): `compiler-ir`, `ir-optimizer`,
`cir-to-compiler-ir`, `intel-4004-ir-validator`, `intel-8008-ir-validator`,
`brainfuck-ir-compiler`, `nib-ir-compiler`, `dartmouth-basic-ir-compiler`,
`brainfuck-{clr,jvm,wasm}-compiler`, `nib-{clr,jvm,wasm}-compiler`,
`nib-compiler`, `dartmouth-basic-ge225-compiler`, `ir-to-ge225-compiler`,
`ir-to-intel-4004-compiler`, `ir-to-intel-8008-compiler`,
`ir-to-jvm-class-file`, `ir-to-wasm-compiler`, `ir-to-wasm-validator`,
and the Route-A remainder of `ir-to-cil-bytecode` and `ir-to-beam`.

**Route B crates that still reach into Route A directly.** Every other IIR
crate (`aot-core`, `lang-aot`, `iir-to-wasm`, `iir-to-jvm-class-file`,
`iir-codegen-adapters`, `twig-*`) reaches Route A only through these:

| Crate | Direct Route-A dependency | What it actually uses |
|---|---|---|
| `codegen-core` | `compiler-ir`, `ir-optimizer` | `optimizer` module: `IrProgramOptimizer`, a wrapper that nothing outside `codegen-core` uses. |
| `iir-to-cil-bytecode`, `twig-to-cil`, `twig-demo`; `lang-aot` (dev) | `ir-to-cil-bytecode` | The **IIR** lowering that lives inside that crate (`lower_iir_to_cil`, `IIRClrCodeGenerator`, `validate_iir_for_clr`, `IIRClrConfig`) and its encoder (`CILBytecodeBuilder`, `CILProgramArtifact`, `SequentialCILTokenProvider`). |
| `iir-to-beam`, `twig-to-beam` | `ir-to-beam` | The **IIR** lowering inside that crate (`lower_iir_to_beam`, `IIRBeamCodeGenerator`, `validate_for_beam`, `IIRBeamConfig`) and its encoder (`BEAMModule`, `encode_beam`, `literal_operand`). |

So `ir-to-cil-bytecode` and `ir-to-beam` are hybrids: each holds Route-A
lowering, Route-B lowering and a target encoder. They must be split, not
deleted outright.

## What LANG29 got wrong

LANG29 says each `iir-to-*` crate "depends on `interpreter-ir` but NOT on
`compiler-ir`". That was never true for BEAM and CLR (direct, through the
hybrids above), and it is false for every IIR crate transitively, through
`codegen-core`. Phase 0 corrects LANG29 to point here.

## Phases

Each phase is its own PR (or a few), lands green, and leaves the tree
working.

### Phase 0: spec and freeze gate

1. This spec, and the LANG29 correction.
2. A ratchet gate, `code/scripts/compiler_ir_freeze.py`, run in the
   "Repo-wide metadata contracts" CI job, with an allowlist
   (`code/specs/data/compiler-ir-freeze/allowlist.json`) of every package,
   in every language, that depends on a Route-A package today. It fails when:
   - a package not on the list gains a dependency on a Route-A package
     (`compiler-ir`, `ir-optimizer`, `ir-to-*`, Route-A `*-ir-compiler`);
   - an allowlisted package no longer depends on Route A (a **stale**
     entry, so the list can only shrink, and must shrink in the PR that
     removes the dependency);
   - with `--base-ref`, the allowlist grows compared with the base branch.

   Dependencies are read from each ecosystem's manifest (`Cargo.toml`,
   `pyproject.toml` including `tool.uv.sources`, `package.json` including
   `file:` deps, `go.mod` including `// indirect` and `replace`,
   `*.gemspec`/`Gemfile`, `Makefile.PL`/`cpanfile`, `*.rockspec`, `mix.exs`,
   `*.cabal`; `pom.xml`, Gradle, `Package.swift`, `*.csproj`/`*.fsproj`,
   `pubspec.yaml` and dune files get a coarse token scan). The gate has
   negative-control tests: a planted new dependent fails it, a planted stale
   entry fails it, allowlist growth against the base ref fails it, and the
   IIR naming traps below are not flagged.

   What the gate decides, as built:
   - **Allowlist shape.** Keyed by package path, each entry records the
     Route-A names the package declares (`depends_on`) and whether the
     package is itself Route A by name (`route_a`). A listed package that
     gains another Route-A dependency fails like a new dependent; a listed
     dependency that disappears is stale. A freshly added `ir-to-foo` with no
     dependencies yet is a new `route_a` entry, so it fails too.
   - **Route-A names.** `compiler-ir`, `ir-optimizer`, `cir-to-compiler-ir`,
     anything starting `ir-to-` (anchored, so `iir-to-*` and
     `semantic-ir-to-*` are Route B), the frontends `brainfuck-`, `nib-`,
     `oct-` and `algol-ir-compiler`, and `dartmouth-basic-ir-compiler` in
     Rust, Python and Go only. Wrapper packages (`nib-compiler`,
     `brainfuck-{clr,jvm,wasm}-compiler`, `intel-{4004,8008}-ir-validator`
     and the like) become Route A in a language only when they themselves
     depend on Route A there, so depending on one is caught too.
   - **`compiler-source-map` is not Route A.** It is a neutral position table;
     it is listed only where its own manifest depends on `compiler-ir`
     (today Python and Perl).
   - **Unclassified frontends fail.** A package named `*-ir-compiler` that is
     neither a Route-A frontend nor a known IIR frontend (`twig-ir-compiler`,
     `dartmouth-basic-ir-compiler`) fails the gate until it is classified.

   Coverage gaps, listed rather than reported as a pass: only **direct**
   dependencies are seen (depending on `codegen-core`, which depends on
   `compiler-ir`, is not flagged); a dependency that exists only as a `BUILD`
   install line or a source `import`, with no manifest entry, is invisible;
   `requirements*.txt`, lockfiles and `go.work` are not read; only packages
   under `code/packages/<lang>/<name>` and `code/programs/<lang>/<name>` are
   scanned, with manifests at most two directories below the package root;
   the generic token scan for other ecosystems is coarse and has never run
   against a real Route-A dependent.

   Fail-closed choices from the security review:
   - Path-like names are resolved with `normpath` before the last segment is taken, so `file:../compiler-ir/.` still names `compiler-ir`.
   - A Go major-version suffix (`/v2`) is dropped, and backticks are stripped.
   - Every npm dependency value is read, not just the key, because an alias key is arbitrary. That covers `file:`, `link:` and bare `../x` paths and `npm:` aliases.
   - `[-_.]+` collapses to one separator, as in PEP 503.
   - Go directives accept tabs and quoted paths or versions.
   - Comments are not stripped from `mix.exs`, rockspecs or Perl manifests, so a commented-out dependency counts.
   - `go.mod` comments are stripped only outside quotes, and Cabal comments only as whole lines.
   - A tracked symlink or submodule under a package root is an error.

   Two limits are accepted, not solved:
   - The gate runs from the PR's own checkout, so a PR can weaken the script or its CI step. That is the same trust model as every other repo gate, and review of `code/scripts/` changes is the backstop.
   - A base ref with no allowlist is treated as the bootstrap. That is safe only while `origin/main` carries the allowlist.

   The seeded allowlist held 145 packages
   (Python 41, Rust 31, Go 19, TypeScript 15, Elixir 9, Haskell 8, Perl 8,
   Lua 7, Ruby 7). Phase 1's first step (#21103) removed
   `rust/codegen-core`'s dependency on `compiler-ir` and `ir-optimizer`, so
   it holds 144 (Rust 30) as the gate lands.

### Phase 1: decouple Rust Route B from Route A

1. `codegen-core`: delete the `optimizer` module and its re-export, and
   drop the `compiler-ir` and `ir-optimizer` dependencies. (Nothing outside
   `codegen-core` uses `IrProgramOptimizer`.)
2. CLR split:
   - move the encoder (`CILBytecodeBuilder`, `CILOpcode`,
     `CILBranchKind`, `CILProgramArtifact`, `CILMethodArtifact`,
     `SequentialCILTokenProvider`, type tokens) into a new crate,
     `cil-bytecode-builder`, with no IR knowledge;
   - move the IIR lowering (`lower_iir_to_cil`, `IIRClrCodeGenerator`,
     `validate_iir_for_clr`, `IIRClrConfig`, `IIRClrError`) into
     `iir-to-cil-bytecode`;
   - point `twig-to-cil`, `twig-demo` and `lang-aot`'s tests at those;
   - `ir-to-cil-bytecode` keeps only the Route-A lowering and depends on
     `cil-bytecode-builder` until Phase 3 deletes it.
3. BEAM split, the same way: a new `beam-module-encoder` crate holds
   `BEAMModule`, `encode_beam` and `literal_operand`; `iir-to-beam` holds
   `lower_iir_to_beam`, `IIRBeamCodeGenerator`, `validate_for_beam` and
   `IIRBeamConfig`; `twig-to-beam` follows.

**Done when:** `cargo tree -i compiler-ir --workspace -e normal` (and
`-e dev`) lists only Route-A crates, and every crate test that ran before
still runs and passes.

### Phase 2: migrate Rust consumers and prove parity

For each Route-A wrapper, its programs and tests must pass through
`lang-aot` with the matching `--emit` target, or the gap must be recorded:

| Route-A wrapper | Route-B replacement |
|---|---|
| `dartmouth-basic-ge225-compiler` | `lang-aot --emit=ge225` (`ge225-backend`) |
| `nib-compiler` (4004) | `lang-aot --emit=intel4004` (`intel4004-backend`) |
| `{brainfuck,nib}-jvm-compiler` | `iir-to-jvm-class-file` |
| `{brainfuck,nib}-clr-compiler` | `iir-to-cil-bytecode` |
| `{brainfuck,nib}-wasm-compiler` | `iir-to-wasm` |

The design, acceptance procedure and slice plan for the `nib-compiler` (4004) row are in
[ING02](ING02-nib-iir-ingot4.md) (issue #21114). Nib on the other historical backends is in [ING03](ING03-nib-on-historical-backends.md).

**Parity rule:** each wrapper's existing test programs become `lang-aot`
tests (one test per language and target pair). A program the IIR route
cannot compile yet becomes an expected-failure row that names the exact
error and fails loudly once the gap closes (the CI-S15 pattern), plus a
GitHub issue. A program is never dropped silently.

Also move docs and pages off the Route-A names:
`code/sites/products/docs/compiler-paths.md` (the "historical GE-225
route"), the Rust entries in `code/sites/data/portfolio-packages.json`,
and `code/learning/language-tooling/intermediate-representations.md`.

### Phase 3: delete Rust Route A

Delete the crates in "Route A, to be deleted", their BUILD files and
workspace entries, and the Rust cell of
`code/scripts/compiler_ir_conformance.py` and its fixtures. Remove their
allowlist entries from the Phase 0 gate in the same PR. Git history keeps
everything retrievable.

**Done when:** no Rust crate in `code/packages/rust` or
`code/programs/rust` matches the Route-A names, the gate's allowlist holds
no Rust entries, and `cargo build --workspace` and the workspace tests
pass.

### Later: other languages

Each frozen language gets its own decision. A language can leave the
freeze only by porting an IIR frontend and the backends its Route-A
packages served, then following Phases 2 and 3 for that language. Known
blockers for Python: its `jit-core` → `codegen-core` → `compiler-ir`
coupling (the Python twin of Phase 1, item 1), and Python having only a
Brainfuck IIR frontend.

## Risks

- **A frozen language silently grows Route A.** The Phase 0 gate fails
  the PR.
- **The splits change public paths** (`ir_to_cil_bytecode::lower_iir_to_cil`
  and the like). Every in-tree caller is listed above; the hybrids re-export
  nothing after the split, so a missed caller fails to compile instead of
  linking to the wrong copy.
- **Parity loss on a historical target.** The Phase 2 parity rule turns
  every gap into an expected-failure row plus an issue before Phase 3
  deletes anything.
- **The compiler-IR conformance suite** (frozen in October 2026, #17738)
  keeps running for the frozen languages; only its Rust cell goes.

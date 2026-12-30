# Coding Adventures

Coding Adventures is a software factory run by AI agents: it builds small,
independently validated building blocks, from logic gates to compilers, build
systems and browsers, across 18 host languages. It is learning-first at the
root: every layer is meant to be inspectable, testable and teachable.

It is a place to experiment with ideas, small and big, and a bit of a wayback
machine: it brings old technology back to life to understand and appreciate the
ingenuity of the people who built it and the constraints they worked within. It
covers everything from silicon to distributed systems, and every piece is a
reusable package, so you can pick up just the part you need.

[**Learn** (live labs)](https://adhithyan15.github.io/coding-adventures/) ·
[**Blog**](https://adhithyan15.github.io/coding-adventures/blog/) ·
[**Agent rules**](./AGENTS.md) ·
[**Lessons**](./lessons.d/_meta.md) ·
[**Specs**](./code/specs/)

## By the numbers

<!-- Generated: do not edit by hand. Regenerate with
     `python3 code/scripts/readme_stats.py --write`; CI runs `--check`.
     Source: code/sites/data/portfolio-stats.json (from portfolio_stats.py). -->
<!-- readme-stats:begin -->
| Measure | Count |
|---|---:|
| Commits on `main` | 19,759 |
| Packages | 6,354 |
| Host language lanes | 18 |
| Programs and apps | 256 |
| Specifications | 3,083 |
| Lesson files (one per recorded mistake) | 3,402 |
| Packages with a capability manifest | 4,464 |
| Grammar families | 66 |

As of `466d81d8cd03` (2026-12-28).
<!-- readme-stats:end -->

Agent platforms are recorded in git: of the merged pull requests, 8,872 came
from `codex/*` branches and 2,200 from `claude/*` branches (GitHub search,
2026-12-01); the rest use other prefixes such as `feat/` and `fix/`. Counts
measure directories and files, not feature completeness.

## If you have ten minutes

Each row is one claim, one command you can run from a checkout, and the page
that explains it. Commands run from the repository root.

| Claim | Run this | Read more |
|---|---|---|
| **The agent factory.** Agents work under specs-first rules, and every mistake becomes a machine-validated lesson file that later agents read. | `python3 code/scripts/lessons.py validate` | [Agent rules](./AGENTS.md), [Lessons](./lessons.d/_meta.md) |
| **The build tool, then Kiln.** A Go build orchestrator over the whole multi-language graph selects only the packages a diff affects, while its successor Kiln is built in parallel. | `cd code/programs/go/build-tool && go build -o /tmp/bt . && /tmp/bt -root ../../.. -dry-run -diff-base HEAD~5` | [Build tool](./code/programs/go/build-tool/README.md), [Kiln](./code/specs/KILN00-kiln-build-system.md) |
| **Supply-chain nesting dolls.** Packages declare capability manifests, and a kernel-enforced sandbox (Landlock, seccomp) checks them at run time. | `cd code/packages/rust/capability-os-sandbox && cargo test --offline` | [Capability security](./code/packages/rust/capability-os-sandbox/README.md) |
| **Warrant and the proof kernel.** Our own checker for Lean 4's type theory validates small theorems from our own proof interchange format; Warrant compiles one claim file into a cross-language corpus. | `cd code/packages/rust && cargo test --locked -p lean-kernel` | [Warrant](./code/packages/rust/warrant-ir/README.md), [Proof kernel](./code/packages/rust/lean-kernel/README.md) |
| **The execution matrix.** Real programs run on up to eight backends, and any disagreement fails the test. | `cd code/packages/rust && cargo test --offline -p lang-aot --test lang_matrix -- --list` | [Language platform](./code/specs/LANG-PLATFORM-VISION.md) |

Expected output, checked 2026-12-01 against `origin/main`: the lesson validator
ends with `0 problem(s)`; the build-tool dry run prints a plan summary of
`packages | skipped | would-build`; the two cargo test commands report passing
tests and the matrix listing names the matrix tests. Cargo commands need a Rust
toolchain; the build tool needs Go.

## Product lines

Every product has a status (`Live`, `Ready`, `Prototype`, `Research` or `Spec`)
and evidence badges (`Tested`, `Conformance`, `Cross-language`, `Cross-backend`,
`Property/Fuzz`, `Kernel-checked`, `Mirror`) on its page, with an explicit
"not done yet" section. Mirror means a port of a reference implementation; its
rigor varies by lane.

| Line | Flagship products |
|---|---|
| **Developer infrastructure** | build tool, Kiln, Forme, CLI Builder, scaffold generator |
| **Trust and security** | Warrant, proof kernel, capability security, SafeX (building blocks), adjudication (research), vault-pm |
| **Languages and compilers** | grammar engine, Lattice, Twig, Nib, language platform (IIR, AOT, JIT) |
| **Interfaces and apps** | Mosaic, Trestle, Engram, Journal, Venture browser |
| **Systems and data** | database from NAND cells up, mini-sqlite, conduit, compression, board VM |
| **Machines** | build-a-computer, Ingot, gate-level vintage CPUs, silicon stack, SPICE, neural lab |
| [**Learn**](https://adhithyan15.github.io/coding-adventures/#paths) | human-language curriculum, books, visualizers |

Forty-four Rust packages model processors at gate level, from the Manchester
Baby and the PDP-8 through the Z80, 6502 and IBM System/360 to ARMv7, AArch64
and x86-64. [Ingot](./code/specs/ING00-ingot-cpu-family.md) is a CPU family of
our own, wired from our own gates: Ingot-4 runs Nib programs as a netlist and is
machine-checked against its instruction-set model (`checked`, not proved), while
[Ingot-8](./code/specs/ING07-ingot-8.md) and a [brick kit](./code/specs/ING05-ingot-brick-kit-v1.md)
of reusable hardware blocks are in progress; nothing has been fabricated.

[SafeX](./code/specs/SAFEX00-checked-pattern-language.md) is a pattern language
designed to be safe by construction: front ends (its own readable syntax, a
bounded regex import, and Pomsky- and Rosie-style subsets) lower to one
[metered pattern VM](./code/specs/SAFEX21-pattern-vm.md) that never backtracks
and runs under explicit budgets. It is a track, not a finished engine: its
safety claims stay `not-live` until their evidence passes.

Scope notes: the JavaScript work is a test262 parse-level gate, not
an engine; the TLS and X.509 packages are a Web PKI foundation and explicitly
not an endpoint; nothing here is published to a package registry; the 18 host
languages are tested ports and mirrors, not 18 independently proved
implementations. See the [language-platform execution matrix](./code/specs/LANG-PLATFORM-MATRIX.md)
for which routes work today.

## Wayback machine

Old machines and software rebuilt from their specifications, to see how they
worked and what their builders had to work around. A few to try:

- **Early computers in the browser:** [ENIAC](https://adhithyan15.github.io/coding-adventures/eniac/), the [Busicom 141-PF calculator on the Intel 4004](https://adhithyan15.github.io/coding-adventures/busicom/), and the [ARM1](https://adhithyan15.github.io/coding-adventures/arm1-web/).
- **A gate-level CPU zoo:** simulators built from logic gates, from EDSAC and the IBM 704 through the CDC 6600, 6502 and 8086 to modern Arm cores (`code/packages/rust/*-gatelevel`).
- **Historical software:** VisiCalc, the Macsyma computer-algebra system, a Unix history simulator, and MYCIN rebuilt on a modern rule engine.
- **Historical languages:** ALGOL 60, COBOL-60, FLOW-MATIC, Dartmouth BASIC and McCarthy's 1960 Lisp, each compiled onto the shared language platform.
- **The early web:** CERN-era HTTP/0.9 and HTML 1992 profiles, and Venture, a browser engine climbing from the Mosaic era one conformant step at a time.


## The big picture

The repository has four reinforcing layers:

```text
specs       define the intended design and contracts
learning    explains why the ideas work
packages    implements the reusable pieces
programs    composes those pieces into tools, demos, and applications
```

Tests, conformance suites and the dependency-aware build system connect all
four. A shared package change is tested in isolation and through the packages
that depend on it. Two shared hubs let a language author supply grammar files
and one frontend, then reuse tooling and backends: the **IIR** is the typed
execution hub (native, LLVM, WASM, JVM, CLR, VM and JIT targets) and the **SIR**
is the semantic hub that emits runnable source. Another thread builds
computation from the bottom up:

```text
transistors --> gates --> arithmetic --> CPU/microarchitecture --> ISA
     --> assembler --> compiler/runtime --> language --> application
```

Rust is the broadest implementation surface; the other lanes mix independent
implementations, conformance mirrors, native bindings and educational ports.
The [package parity report](./code/scripts/package_parity_report.py) gives a
live cross-language view, and the [LANG-VM platform vision](./code/specs/LANG-PLATFORM-VISION.md)
covers the language platform.

```text
code/
  packages/   reusable libraries, grouped by language lane
  programs/   executables, demos, apps and visualizers
  grammars/   canonical .tokens and .grammar sources
  specs/      architecture, package and roadmap specifications
  learning/   plain-language teaching material
  sites/      website source and generated data
  scripts/    repository-wide generation, reporting and safety tools
demo/         multi-framework cross-platform UI showcase apps
CHANGELOG.d/  repository-level changes, one entry per file
lessons.d/    engineering failures and durable fixes, one lesson per file
```

## Learn

Browse the [project and language explainers](./code/specs/project-explainers/)
for runnable examples, a tracked inventory, and a page queue.

Choose a path based on what you want to understand:

| Interest | Start here |
|---|---|
| Whole computing stack | [Architecture overview](./code/specs/00-architecture.md) and [computing-stack guide](./code/learning/computer-architecture/computing-stack.md) |
| Language platform | [LANG-VM platform vision](./code/specs/LANG-PLATFORM-VISION.md) and [Interpreter IR](./code/specs/LANG01-interpreter-ir.md) |
| Building a new language | [Generic language pipeline](./code/specs/LANG00-generic-language-pipeline.md) and [Semantic IR](./code/specs/SIR00-semantic-ir.md) |
| WebAssembly internals | [WebAssembly from bytes to execution](./code/learning/language-tooling/webassembly-from-bytes-to-execution.md) |
| Rules and auditable reasoning | [ADJ overview](./code/specs/ADJ-OVERVIEW.md) |
| SQL and SQLite | [Mini-SQLite conformance roadmap](./code/specs/mini-sqlite-full-conformance.md) |
| UI compilation | [Mosaic](./code/specs/UI00-mosaic.md) |
| Authoring and static sites | [Forme vision](./code/specs/FM00-forme-vision.md) and [documentation-site vision](./code/specs/DOC00-docs-vision.md) |
| Task/project engine | [Trestle / task-app](./code/programs/mosaic/task-app/) |
| Human-language books and practice | [Curriculum index](./code/learning/human-languages/README.md) |
| Circuit simulation and hardware | [SPICE engine](./code/packages/rust/spice-engine/) and [silicon stack](./code/specs/silicon-stack.md) |
| Neural networks and training | [ML Learning Lab](./code/programs/typescript/ml-learning-visualizer/) and [scalar-affine VM lifecycle](./code/programs/python/scalar-affine-vm-experiment/) |
| Native browser pipeline | [Venture browser](./code/specs/BR01-venture-browser.md) |
| Vault and security architecture | [Vault master spec](./code/specs/VLT00-vault-master.md) |
| Dependency planning | [Kahn's algorithm](./code/learning/algorithms/kahns-algorithm.md) and [build-tool README](./code/programs/go/build-tool/README.md) |
| Engineering pitfalls | [Lessons learned](./lessons.d/_meta.md) |

The [learning index](./code/learning/README.md) collects the teaching material
by subject.

### Live pages

Deployed at [adhithyan15.github.io/coding-adventures](https://adhithyan15.github.io/coding-adventures/):
[Arithmetic](https://adhithyan15.github.io/coding-adventures/arithmetic/),
[ARM1](https://adhithyan15.github.io/coding-adventures/arm1-web/),
[Busicom](https://adhithyan15.github.io/coding-adventures/busicom/),
[ENIAC](https://adhithyan15.github.io/coding-adventures/eniac/),
[Transistors](https://adhithyan15.github.io/coding-adventures/transistors/),
[Logic Gates](https://adhithyan15.github.io/coding-adventures/logic-gates/),
[Electronics Visualizers](https://adhithyan15.github.io/coding-adventures/electronics-visualizers/),
[Nib](https://adhithyan15.github.io/coding-adventures/nib-web/),
[Lattice](https://adhithyan15.github.io/coding-adventures/lattice/),
[CommonMark](https://adhithyan15.github.io/coding-adventures/commonmark/),
[Code 39](https://adhithyan15.github.io/coding-adventures/code39/),
[Engram](https://adhithyan15.github.io/coding-adventures/engram/),
[Engram Docs](https://adhithyan15.github.io/coding-adventures/engram-docs/),
[Journal](https://adhithyan15.github.io/coding-adventures/journal/),
[ML Learning Lab](https://adhithyan15.github.io/coding-adventures/ml-learning/),
the [human-language book catalog](https://adhithyan15.github.io/coding-adventures/human-languages/books/)
and [Forme notes](https://adhithyan15.github.io/coding-adventures/blog/2026-05-15-hello-forme.html).
The root page is generated from [the Forme landing-page source](./code/sites/landing-page/);
its Pages workflow builds on pull requests and publishes after merge to `main`.

## Build and CI

- The primary build tool is the Go program in
  [`code/programs/go/build-tool`](./code/programs/go/build-tool/): it discovers
  packages through `BUILD` files, builds the cross-language dependency graph,
  maps a git diff to changed packages and their dependents, and runs the rest in
  parallel.
- Try it: `./build-tool -root . -diff-base origin/main -dry-run` after
  `go build -o ../../../../build-tool .` in that directory (commands, toolchains
  and Windows steps are in the [build-tool README](./code/programs/go/build-tool/README.md)).
- CI runs the same planner on pull requests and pushes, plus a forced sharded
  full build every six hours (the daily run also covers macOS and Windows); the
  [CI workflow](./.github/workflows/ci.yml)
  holds the details.
- Before changing anything, read [`CLAUDE.md`](./CLAUDE.md) and
  [`lessons.d/`](./lessons.d/_meta.md): specs first, feature branches, tests
  alongside code, a changelog entry and a README per package.

## License

Code is [MIT](LICENSE). Books, lessons, blog posts and site prose are
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Third-party
data keeps its upstream licence. [LICENSING.md](LICENSING.md) says which
licence covers what. Copyright © 2026 Adhithya Rajasekaran.

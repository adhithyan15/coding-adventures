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

[**Products**](https://adhithyan15.github.io/coding-adventures/products/) ·
[**How it's built**](https://adhithyan15.github.io/coding-adventures/factory/) ·
[**Blog**](https://adhithyan15.github.io/coding-adventures/blog/) ·
[**Learn** (live labs)](https://adhithyan15.github.io/coding-adventures/)

## By the numbers

<!-- Generated: do not edit by hand. Regenerate with
     `python3 code/scripts/readme_stats.py --write`; CI runs `--check`.
     Source: code/sites/data/portfolio-stats.json (from portfolio_stats.py). -->
<!-- readme-stats:begin -->
| Measure | Count |
|---|---:|
| Commits on `main` | 18,561 |
| Packages | 6,019 |
| Host language lanes | 18 |
| Programs and apps | 228 |
| Specifications | 2,578 |
| Lesson files (one per recorded mistake) | 2,393 |
| Packages with a capability manifest | 4,029 |
| Grammar families | 63 |

As of `43904daec380` (2026-12-01).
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
| **The agent factory.** Agents work under specs-first rules, and every mistake becomes a machine-validated lesson file that later agents read. | `python3 code/scripts/lessons.py validate` | [How it's built](https://adhithyan15.github.io/coding-adventures/factory/) |
| **The build tool, then Kiln.** A Go build orchestrator over the whole multi-language graph selects only the packages a diff affects, while its successor Kiln is built in parallel. | `cd code/programs/go/build-tool && go build -o /tmp/bt . && /tmp/bt -root ../../.. -dry-run -diff-base HEAD~5` | [Build tool](https://adhithyan15.github.io/coding-adventures/products/build-tool/), [Kiln](https://adhithyan15.github.io/coding-adventures/products/kiln/) |
| **Supply-chain nesting dolls.** Packages declare capability manifests, and a kernel-enforced sandbox (Landlock, seccomp) checks them at run time. | `cd code/packages/rust/capability-os-sandbox && cargo test --offline` | [Capability security](https://adhithyan15.github.io/coding-adventures/products/capability-security/) |
| **Warrant and the proof kernel.** Our own checker for Lean 4's type theory validates small theorems from our own proof interchange format; Warrant compiles one claim file into a cross-language corpus. | `cd code/packages/rust && cargo test --locked -p lean-kernel` | [Warrant](https://adhithyan15.github.io/coding-adventures/products/warrant/), [Proof kernel](https://adhithyan15.github.io/coding-adventures/products/proof-kernel/) |
| **The execution matrix.** Real programs run on up to eight backends, and any disagreement fails the test. | `cd code/packages/rust && cargo test --offline -p lang-aot --test lang_matrix -- --list` | [Language platform](https://adhithyan15.github.io/coding-adventures/products/lang-platform/) |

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
| [**Developer infrastructure**](https://adhithyan15.github.io/coding-adventures/products/#line-developer-infrastructure) | build tool, Kiln, Forme, CLI Builder, scaffold generator |
| [**Trust and security**](https://adhithyan15.github.io/coding-adventures/products/#line-trust-security) | Warrant, proof kernel, capability security, adjudication (research), vault-pm |
| [**Languages and compilers**](https://adhithyan15.github.io/coding-adventures/products/#line-languages-compilers) | grammar engine, Lattice, Twig, Nib, language platform (IIR, AOT, JIT) |
| [**Interfaces and apps**](https://adhithyan15.github.io/coding-adventures/products/#line-interfaces-apps) | Mosaic, Trestle, Engram, Journal, Venture browser |
| [**Systems and data**](https://adhithyan15.github.io/coding-adventures/products/#line-systems-data) | database from NAND cells up, mini-sqlite, conduit, compression, board VM |
| [**Machines**](https://adhithyan15.github.io/coding-adventures/products/#line-machines) | build-a-computer, gate-level vintage CPUs, silicon stack, SPICE, neural lab |
| [**Learn**](https://adhithyan15.github.io/coding-adventures/#paths) | human-language curriculum, Language Ladder, books, visualizers |

Thirty-four Rust packages model processors at gate level, from the Manchester
Baby and the PDP-8 through the Z80, 6502 and IBM System/360 to ARMv7, AArch64
and x86-64. Scope notes: the JavaScript work is a test262 parse-level gate, not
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

The [Wayback machine collection](https://adhithyan15.github.io/coding-adventures/products/wayback/) lists every reconstruction with its status.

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
| Neural networks and training | [ML Learning Lab](./code/programs/typescript/ml-learning-visualizer/) |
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
[Language Ladder](https://adhithyan15.github.io/coding-adventures/language-ladder/),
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
  and Windows steps are in the [build-tool README](./code/programs/go/build-tool/README.md#repository-build-workflow)).
- CI runs the same planner on pull requests and pushes, plus a forced sharded
  full build every six hours; the [CI and quality gates](./code/programs/go/build-tool/README.md#ci-and-quality-gates)
  are summarised there and on the [How it's built](https://adhithyan15.github.io/coding-adventures/factory/) page.
- Before changing anything, read [`CLAUDE.md`](./CLAUDE.md) and
  [`lessons.d/`](./lessons.d/_meta.md): specs first, feature branches, tests
  alongside code, a changelog entry and a README per package.

## License

Code is [MIT](LICENSE). Books, lessons, blog posts and site prose are
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Third-party
data keeps its upstream licence. [LICENSING.md](LICENSING.md) says which
licence covers what. Copyright © 2026 Adhithya Rajasekaran.

# PF00 — Portfolio Refresh: Specification and Backlog

- **Status:** Approved for execution by the owner (chat, 2026-11-30). Produced from a read-only audit of the repository at the snapshot below.
- **Snapshot:** `origin/main` at `c4b6c10cded`, 2026-11-30.
- **Method:** Eleven parallel audit agents (README/site/Forme, Warrant/PIF, Kiln/build tool, agent workflow, compilers, supply chain, product inventory, and four agents covering every commit subject from 2026-03-18 to 2026-11-30), plus a CPU/tapeout gap analysis. I re-ran the key numbers myself (§A).
- **Backlog:** §7 is the queue. As rows start, per-row status moves into `code/specs/PF-BACKLOG.d/`, one shard per wave, so concurrent PRs never edit the same file.

---

## 0. One-screen summary

**The story.** Coding Adventures is a software factory run by AI agents. It has merged about 18,500 pull requests since 18 March 2026. It builds a stack of small, independently validated components ("lego bricks"): logic gates, CPUs, grammars, compilers, runtimes, databases, UI and browsers. Those bricks compose into products. What makes the factory credible is the machinery that keeps the agents honest: specs first, fail-closed gates, cross-language and cross-backend conformance, a lesson file for every mistake, and supply-chain defence nested in layers.

**What is wrong today.** The evidence exists, but a reviewer cannot find it.

- The repo description is "My coding adventures for fun".
- The GitHub profile has no bio, no README and no pinned repos.
- The root README opens as a learning curriculum. Its rigor evidence (gates, Miri, matrices) is at lines 450–563.
- About 40 products have no product page. Only Lattice has one.
- Several documents overclaim (§4.6). A careful reviewer will catch these, and that would undermine everything else.

**The three changes that matter most.**

1. **A front door built with Forme.** It has three doors:
   - **Products:** a catalog organised by product line.
   - **How it's built:** the factory, the agent workflow, lessons, gates and the build story.
   - **Learn:** the existing curriculum and labs, unchanged.

   Every product gets a page with a status badge and an honest "not done yet" section.
2. **One truth pass.** Generate the numbers from the repo, fix the overclaims, and adopt one closed vocabulary for status and evidence.
3. **Four flagship end-to-end demos.** They amplify the portfolio themes:
   - **Build engine swap:** the build tool → Kiln, including "an undeclared read fails the build".
   - **Supply chain:** a sandboxed install script cannot read your SSH key.
   - **Warrant, write once:** one definition gives idiomatic code in four languages, all checked against one corpus.
   - **NAND to Nib:** our own 4-bit CPU, simulated from our gates, running Nib, with a path to fabrication.

---

## 1. Positioning (what the site and README should make a reviewer believe)

| Theme | Claim we can defend today | Primary evidence |
|---|---|---|
| Agentic software engineering, sustained for months | About 18,500 merged PRs in 8.5 months (5,072 in the last 12 weeks, about 423 a week). Two agent platforms at scale: 8,872 merged PRs came from Codex `codex/*` branches and 2,200 from Claude Code `claude/*` branches (GitHub search, 2026-12-01). The rest used other prefixes such as `feat/` and `fix/`. 2,392 machine-validated lesson files that agents read and apply. | git history, `lessons.d/`, `code/scripts/lessons.py validate` |
| Developer infrastructure and performance | A Go build orchestrator over a 6,160-package, 18-lane graph: git-diff selection (6 changed packages → 84 affected), goroutine parallelism, duration-weighted sharding into 15 shards. Its successor, Kiln, is being built in parallel while the old tool keeps running CI. | `code/programs/go/build-tool`, `code/programs/go/kiln`, KILN00, CI time series (§A) |
| Software correctness | Execution matrix: 589 tests run programs on up to 8 backends and fail on any disagreement. Warrant: one claim file gives a portable corpus that Python, TypeScript and Go each re-enumerate (572,109 cases), with byte-equal digests. Our own proof kernel implementing Lean 4's type theory checks small theorems from our own Proof Interchange Format (PIF). | `lang-aot/tests/lang_matrix.rs`, `VER-BACKLOG.d/portable-warrant.md`, `rust/lean-kernel`, `rust/pif-check` |
| Security and supply chain | Capability manifests in 4,032 packages since day 2 (spec #21, 2026-03-19). Kernel-enforced runtime gate (Landlock, seccomp and strace). A hardened release pipeline: signed tags, a token-less gate job, provenance attestation, OIDC trusted publishing. Read/Write Separation for agents. | `13-capability-security.md`, VER08b, `publish.yml`, #2246 |
| Systems breadth | From transistors to a browser engine, a database built from NAND cells up, TLS 1.3 assembled from about 190 crates, and a WASM runtime driven by the spec testsuite. | catalog (§2) |

**Never say:** "verified" without its class; "proved" for anything that is not kernel-checked on main; "JS engine" (it is a parse-level test262 gate); "TLS implementation" (the repo itself says it is not an endpoint); "published" (nothing is on a package registry); "18 languages verified" (they are tested mirrors). §4.6 lists every overclaim to fix.

---

## 2. Classification: the factory and its product lines

### 2.1 Vocabulary (closed sets, linted, used on every page)

**Status, one per product:**
- `Live`: a deployed page or app, or a tagged release, that anyone can run now.
- `Ready`: works end to end and is tested in CI, but is not packaged or published.
- `Prototype`: the core works, with documented gaps.
- `Research`: experiments with recorded results, including negative ones.
- `Spec`: design only.

**Evidence badges, any number per product, each with a path:**
- `Tested`: unit or integration tests in CI.
- `Conformance`: checked against an external corpus or upstream suite.
- `Cross-language`: identical behaviour across N lanes, proven by a shared corpus.
- `Cross-backend`: the execution matrix.
- `Property/Fuzz`: property-based or fuzz testing.
- `Kernel-checked`: a machine-checked proof by `lean-kernel`/`pif-check`, on main only.
- `Mirror`: a port of a reference implementation; its rigour varies by lane.
- `Planned`: not built yet.

### 2.2 The lines

The **Factory** is not a product line. It is the "how it's built" story (§3, S1 and S2) and gets its own page.

| Line | Products (slug → status → strongest evidence) |
|---|---|
| **1. Developer Infrastructure** | `build-tool` → Live (runs all CI) → Tested (963). `kiln` → Prototype → Tested (1,739 tests; golden key vectors; required sandbox gate). `forme` → Ready (builds the live site and blog) → Tested, with Lighthouse, CSP and no-JS gates. `cli-builder` → Ready → Mirror (12 langs; mature since April). `polyglot-testing` (property-based test (PBT) and fuzz engines, TF01 harness) → Prototype. `scaffold-generator` → Ready. `release-pipeline` (VER31 `publish.yml`) → Ready but never used. |
| **2. Trust & Security** | `warrant` → Prototype → Cross-language (572,109 cases × 3 lanes; 461-case lane conformance kit). `proof-kernel` (PIF, lean-kernel, pif-check) → Prototype → Tested (about 247 kernel tests); kernel-checked small Nat theorems; gate proofs pending (G-M1). `capability-security` (manifests, analyzers, VER08b runtime gate, sandboxes) → Ready on Linux CI. `adjudication` (+ `mycin-2026`) → Research (about 3,000 tests; pre-registered evaluations including honest nulls). `vault-pm` → Prototype (about 1,500 tests). `tls-x509` → Prototype (explicitly not an endpoint). `crypto-primitives` → Ready → Mirror (15+ langs). `vos` → Spec/early. |
| **3. Languages & Compilers** | `grammar-engine` (.tokens/.grammar → generated lexers and parsers in every lane) → Live (it powers everything). `lattice` → Live → Tested and Mirror. `twig` (refinement types and a constraint VM, on every backend) → Ready (about 1,400 tests; VS Code extension). `nib` → Live (nib-web). `lang-platform` (IIR, AOT, JIT, GC) → Ready → Cross-backend (589 tests). `semantic-ir` (translators) → Prototype → Conformance harness. `closurec` → Prototype → Conformance (upstream JUnit as a byte-identical contract). `wasm-runtime` → Prototype → Conformance (spec testsuite). `historical-languages` (ALGOL 60, COBOL-60, BASIC, McCarthy Lisp, Prolog, Perl) → Prototype. `cas` (Macsyma, R/S) → Ready, with an undeployed REPL. `js-engine` → Spec plus a test262 parse gate. |
| **4. Interfaces & Apps** | `mosaic` (one UI language → 9 native hosts) → Ready. `trestle` → Live (v0.5.x releases; web host). `engram` → Live. `journal` → Live. `visicalc` → Ready (the HTML build is undeployed). `venture` (browser engine) → Prototype (1 release). `mermaid` → Prototype → Conformance (C4 complete against the upstream corpus). `documents` (CommonMark, GFM, AsciiDoc, LaTeX, PDF) → Live → Conformance (CommonMark 652/652). `paint-text-fonts` → Prototype. `barcodes` → Live (Code39). |
| **5. Systems & Data** | `database` (from NAND physics up to WAL and B+tree; Go) → Prototype. `sql` (mini-sqlite) → Ready, with a conformance number pending. `mini-redis` → Prototype (C10K exploratory benchmark). `compression` → Ready → Mirror (17 langs). `conduit` (one web framework API over a shared core, 16 langs) → Ready. `unix-tools-irc` → Ready. `chief-of-staff` (secure agent daemon) → Prototype. `board-vm` → Prototype. `smart-home` → Prototype. |
| **6. Machines** | `build-a-computer` (transistor → gates → ALU → ARM1/4004/ENIAC visualizers) → Live. `vintage-cpus` (gate-level 6502, 8086, IBM 704, CDC 6600, …) → Ready. `ingot-cpu` (Ingot-4, our own 4-bit CPU and the first of the Ingot family, ING00) → Spec, a proposed flagship (S9). `spice` → Ready (in electronics-visualizers). `silicon` (HDL → netlist → FPGA/ASIC) → Prototype. `gpu-matrix` → Prototype (macOS Metal). `neural` (+ ML lab) → Live lab, with the framework at Prototype. |
| **7. Learn** (unchanged, featured as such) | Human-language curriculum (23 tracks; 186 book releases), Language Ladder, Books, visualizers, `code/learning`. |

**Status caveat.** The statuses above are a first pass from the inventory audit. Each product-page PR must re-verify its status against the acceptance criteria in §7, W2, and may lower it.

**Lego-brick framing.** Each product page ends with "Built from" and "Used by" lists. Examples:
- Trestle ← Mosaic + directed-graph + datetime-core + constraint VM.
- Vault-pm ← VLT00–15 crypto bricks.
- Lattice ← grammar-engine.
- closurec ← cli-builder + javascript-parser.

These lists are generated from package dependency edges, so the composition claim proves itself.

---

## 3. Flagship showcases (each gets a product page plus a demo)

Each showcase uses the same eight fields: problem, decisions and trade-offs, implemented functionality, paths, validation commands, evidence, limitations, and demo.

### S1. The Agent Factory: agents run at scale, kept honest
1. **Problem.** Run many concurrent AI coding agents on one fast-moving, 18-lane monorepo without merge conflicts, silent regressions or repeated mistakes.
2. **Decisions and trade-offs.**
   - Shard every shared file. `lessons.d`, `CHANGELOG.d`, `quirks.d` and `VER-BACKLOG.d` use one file per entry, and the filename is the identity. The rationale is in `lessons.d/_meta.md`: a single 640 KB lessons file collided on every PR. The cost is 2,392 small files, mitigated by `lessons.py render`.
   - Specs come first and are numbered contracts (ADJ, CLOC, LANG, KILN, VER …).
   - One worktree per agent.
   - `AGENTS.md` defers to `CLAUDE.md`, so the rules are agent-agnostic.
   - Fail-closed gates replace conventions. Examples: the `-validate-build-files` check plus `BUILD-EXEMPTIONS`, and `ci-gate`, which aggregates 26 jobs.
   - Loops are cut into 100–400-line PR rows.
   - Every failure becomes a lesson within the same PR.
3. **Implemented.**
   - `lessons.py` (`new`, `index`, `render`, `validate`), with validation in CI.
   - Skills: `security-review` and `babysit-pr`.
   - 52 workflows. `ci.yml`'s `ci-gate` aggregates 26 jobs.
   - Loop-state files.
4. **Paths.** `CLAUDE.md`, `AGENTS.md`, `lessons.d/_meta.md`, `code/scripts/lessons.py`, `.claude/skills/*/SKILL.md`, `.github/workflows/ci.yml` (`ci-gate`, about line 6764), `code/BUILD-EXEMPTIONS`.
5. **Validate.** `python3 code/scripts/lessons.py validate` prints "lessons: 2392 shards, 0 problem(s)". Then `python3 -m unittest discover -s code/scripts/tests -p 'test_lessons.py'`.
6. **Evidence (measured).**
   - 18,557 commits on main.
   - Merged PRs per week over the last 12 weeks: 630, 483, 294, 417, 532, 358, 393, 414, 246, 391, 380, 534.
   - Lesson categories: Testing 493, Repo policy 366, Rust 224, CI 201, Compiler 156, Windows BUILD 111, BUILD/deps 83, Security boundaries 78.
   - Growth by month end:

     | Month end | BUILD files | Specs |
     |---|---|---|
     | 03-31 | 1,014 | 156 |
     | 04-30 | 3,588 | 651 |
     | 08-31 | 5,156 | 1,516 |
     | 11-30 | 6,191 | 2,577 |
7. **Limitations, stated on the page.**
   - PR count measures throughput, not value.
   - 328 lessons are uncategorised, and many are narrow.
   - Pre-push security review is a convention, not a CI gate.
   - CI cost and queueing grew (S2).
   - Committed loop-state files are noisy.
8. **Demo (3 min).** Open the `_meta.md` rationale, then run `lessons.py validate`. Then follow one lesson end to end, from mistake to rule to code. Example: `a-package-with-no-build-file-is-invisible-to-ci…` led to 84 untested crates, which led to a fail-closed gate (#12153). Finish with the `ci-gate` block.

### S2. The build tool → Kiln: swapping the engine while the car is running
1. **Problem.** Every package exists in up to 18 languages, and every shared change ripples outward. CI must build only what a change affects, in parallel, on Linux, macOS and Windows. The language mix rules out Bazel-style adoption without rewriting everything.
2. **Decisions and trade-offs (build tool, from #9 on 2026-03-18 onward).**
   - Git is the source of truth: `git diff base...HEAD` maps to packages, then `affected_nodes()` over a directed graph. There is no cache file.
   - Goroutines run independent packages in parallel.
   - Shell `BUILD` files keep every language native, at the cost of no hermeticity.
   - The plan is JSON, sharded into 15 duration-weighted shards that keep prerequisite closures together (#20413 adaptive PR shards).
   - Strict BUILD validation is on by default (#366). A missing-BUILD gate was added after 84 crates were found silently untested (#12153).
   - Trade-offs, listed honestly in KILN00 §2:
     - no isolation;
     - 658 BUILD files `cd ../sibling`;
     - inputs are guessed from file extensions;
     - about 2,900 lines of per-language resolver code;
     - `BUILD` and `BUILD_windows` drift apart;
     - no result cache.
3. **Kiln (KILN00, #19218, 2026-11-11), designed to make those failures impossible:**

   | Failure class (lessons.d evidence) | Kiln design that removes it |
   |---|---|
   | A step that `cd`s into a sibling package has undeclared inputs (`a-build-step-that-cds-into-or-names-another-package-needs-a`) | Declared inputs plus isolated work roots. KILN04 traced read sets show what a step actually read. |
   | A package with no BUILD file is invisible to CI (`a-package-with-no-build-file-is-invisible-to-ci…`) | Whole-graph planning from declarations, so nothing is orphaned. |
   | POSIX syntax breaks under `cmd /c` on Windows (111 Windows-BUILD lessons, e.g. `a-posix-env-assignment-prefix-in-a-build-line-breaks-on-windows`) | argv steps with no shell, and one platform-neutral file. |
   | One hung child consumes the job (`a-build-step-with-no-timeout…`) | Supervised actions with deadlines. |
   | A test that walks the whole repo is never scheduled by diff | Read-set tracing: the planner knows what a step reads. |
   | A cache keyed on a workspace-wide `hashFiles` glob (`an-action-cache-keyed-on-a-workspace-wide-hashfiles-glob-can-fail`) | SHA-256 action keys over a canonical, length-framed preimage, checked against golden vectors. The encoder refuses non-canonical input. B02 sorted command arguments, "which was a bug". |
   | Secrets leak into child processes; PRs poison the cache | `envscrub`; only default-branch push, schedule or dispatch runs may write the ledger. |
   | Third-party tool risk | Zero third-party Go dependencies, enforced by `TestNoThirdPartyDependencies`. |

   **Not solved by Kiln, and said so:** two green PRs that squash-merge into red (`a-squash-merge-can-combine-two-prs-that-each-passed-ci-into`). That is a merge-queue problem.
4. **Engine swap in practice.** Kiln is developed while the build tool keeps CI running:
   - `legacy-plan` reads today's BUILD files.
   - `record` and `record-merge` shadow real legacy builds into a ledger (#19280, #19337).
   - The seccomp and strace sandbox is a required CI gate (`kiln-sandbox.yml`, #20453).
   - The native `kiln plan` handles a single `kiln 1` package (#20397).
   - Next: N2 isolation, N3 migration of `go/bitset`, C0 hybrid CI, X0 retiring BUILD files.
5. **Paths.** `code/programs/go/build-tool/{main.go,internal/*}`, `code/programs/go/kiln/{main.go,nativeplan.go,internal/{key,host,envscrub,ledger,sandbox,trace}}`, `code/specs/{12-build-system,build-plan-sharding,KILN00..KILN05,KILN-BACKLOG}.md`, `code/specs/fixtures/kiln/key-vectors-v1.json`.
6. **Validate.**
   - `cd code/programs/go/build-tool && go build -o /tmp/bt . && /tmp/bt -root ../../../.. -dry-run -diff-base HEAD~5` prints "6160 packages | 84 would-build" (about 51 s).
   - `cd code/programs/go/kiln && go test ./internal/key ./internal/envscrub ./internal/host ./internal/ledger && go test -run Plan .`
7. **Evidence.** Median PR CI wall clock, first-attempt successes, including queueing:

   | Date | p50 (min) | p90 (min) |
   |---|---|---|
   | May 15 | 5 | 7 |
   | Jun 15 | 5 | 7 |
   | Jul 15 | 9 | 11 |
   | Aug 15 | 11 | 17 |
   | Sep 15 | 21 | 49 |
   | Oct 15 | 53 | 111 |
   | Nov 25 | 120 | 184 |

   - BUILD files grew 1,014 → 6,191 over the same period.
   - #13854 measured 70% of one run's wall clock as queueing. The fix was planner-gated jobs.
   - KILN-BACKLOG target: required PR checks under 10 minutes (in progress).
   - **Honest framing:** the tool kept CI at about 5 minutes through June. Growth, cross-OS lanes and runner queueing are what Kiln and the CI-capacity work target.
8. **Limitations.**
   - Kiln has no native `build` yet.
   - No package has migrated.
   - There is no cache-savings data.
   - The sandbox is Linux/amd64 only and needs an AppArmor sysctl on runners.
9. **Demo (4 min).**
   1. Touch one file in a low-level package and run the dry run: N changed → M affected.
   2. Emit the 15-shard plan and show the build-graph explorer (W3).
   3. Show the CI time-series chart.
   4. Show the lessons-to-design table.
   5. Run `go test ./internal/key` against the golden vectors.
   6. After PF-040: show `kiln build` failing on an undeclared read of a fixture `~/.ssh/id_rsa`.

### S3. Nesting dolls: supply-chain defence since day two
1. **Problem.** A repo meant to publish to registries in 18 lanes is an ideal supply-chain target. The threat model (spec 13, 2026-03-19) is a compromised maintainer account or dependency. The design goal is "friction engineering": make attacks slow, loud and expensive.
2. **The dolls, from the outside in.** Each layer assumes the one inside it has already failed.

   | Doll | What it does | Paths |
   |---|---|---|
   | **1. Fewer strangers** | Build bricks ourselves. Third-party dependencies count as debt: Kiln has none (`TestNoThirdPartyDependencies`), the Warrant runners use only standard libraries, and the ADJ numeric substrate avoids `num-bigint`. Toolchain and dependency pins: `npm_lockfiles.py` requires integrity hashes and bans `npm install` in BUILD; `cargo_lockfiles.py`, `python_pins.py`, `toolchain_pins.py`; 557 package-locks and 168 Cargo.locks. | `code/scripts/*_pins*.py`, `*_lockfiles.py` |
   | **2. Declared capabilities** | `required_capabilities.json` in 4,032 packages. Static analyzers flag undeclared file, network, unsafe or FFI use (Go `ca-capability-analyzer`, plus Rust and grammar-driven analyzers in specs). The capability cage bakes the manifest in at build time. | `13-capability-security.md`, `go/ca-capability-analyzer`, `go/capability-cage` |
   | **3. Runtime enforcement** | VER08b gate: `no_new_privs` + Landlock + seccomp (kill by default), observed by `strace -f`, plus a container arm (`--network none --read-only --cap-drop ALL`). 18 negative controls in each of 3 modes. Writes `capability_runtime_evidence.json`. `capability-os-sandbox` lowers one manifest to Landlock/seccomp, Seatbelt, Windows or BSD plans (26 tests). | `rust/capability-runtime-conformance`, `rust/capability-os-sandbox`, VER08b |
   | **4. Isolated builds** | Kiln sandbox: hand-written cBPF seccomp, mount isolation, env scrub, read-set tracing; skip counts as fail (`KILN_REQUIRE_SANDBOX=1`). Trusted-only cache writes. | `programs/go/kiln/internal/sandbox`, `kiln-sandbox.yml` |
   | **5. CI posture** | Every third-party action is SHA-pinned (262 `uses:`). Least-privilege `permissions:` in all 52 workflows. No `pull_request_target`. `persist-credentials: false`. The latexmk RCE in the books workflow was found and fixed (#12758), as were a path-containment bypass (#12543) and a `memory.grow` cap (#11881). | `.github/workflows/*` |
   | **6. Release** | Hardware-key-signed tags checked against `.github/release-signers`. A token-less `gate` job runs all package code. `attest-build-provenance`, OIDC trusted publishing, `npm --provenance --ignore-scripts`, owner approval environment, and CODEOWNERS on the release surface. | `.github/workflows/publish.yml`, VER31 |
   | **7. The agents themselves** | Read/Write Separation (#2246): no agent may both ingest untrusted input and act externally. Chief-of-Staff and Forme plugin sandboxes are Seatbelt deny-default (#3344: plugin host for "potentially malicious" authors). Signed tool surface (#14061). Security review before every push. | `D18S`, `forme-sandbox-macos`, `rust/chief-of-staff-macos-sandbox` |

   **The innermost doll: no standard library, then bare metal.** The long-term end state, in the owner's words (2026-11-30), is that the small bricks replace every dependency outside the language and, in many cases, the standard library too, so that components run on bare metal. VOS, the verified OS program (VOS00 #19485), is where that converges: replaceable components behind Warrant contracts, booted on an owned, verified emulator. Board VM's firmware and the 4-bit CPU are the same idea at microcontroller and silicon scale.

   **The page shows this as a dependency ladder.** Each brick is tagged by what it depends on:
   1. third-party dependencies;
   2. standard library only;
   3. `no_std` / freestanding;
   4. bare-metal proven.

   **PF-049b:** generate the ladder tag per Rust crate from `Cargo.toml` and `#![no_std]`, and per Go module from `go.mod`. The page shows the counts and the trend over time, so "getting rid of dependencies" is a measured direction rather than a slogan. **Baseline measured 2026-11-30.**
- 1,571 Rust crates in total.
- 1,298 (83%) declare no non-path dependencies at all.
- 273 declare at least one registry dependency, counting dev and build dependencies. Examples include the adjudication, chief-of-staff and closure-pass families.
- Explicit `no_std` (plain or `cfg_attr`) is declared in 34 crates' `lib.rs`.

So the bare-metal rung is almost entirely ahead of us. The page must say that plainly.

3. **Gaps, stated on the page and in the backlog.**
   - Nothing yet runs a third-party install script inside these sandboxes (PF-041).
   - Kiln observes undeclared reads but does not fail on them (PF-040).
   - macOS has enforcement but no detection.
   - CI's `npm ci` runs without `--ignore-scripts`.
   - No advisory scanning: no cargo-deny or OSV.
   - No SBOM.
   - CodeQL does not scan Rust, which is the dominant language.
   - First-party actions are pinned by tag, not SHA.
   - Dependabot covers Actions only, by design.
4. **Validate.**
   - `cd code/packages/rust/capability-os-sandbox && cargo test --offline` gives 26 passed.
   - `cd code/packages/go/capability-cage && go test ./...`
   - `git ls-files | grep -c required_capabilities.json` gives 4032.
5. **Demo, after PF-041.** A package whose `postinstall` reads a fixture `~/.ssh/id_rsa`, calls `curl`, and reads `$AWS_SECRET_ACCESS_KEY`. Under the runner, each attempt is denied with the exact path or host. A negative control shows the same script succeeding without the sandbox.

### S4. Warrant: evidence that computes itself, and a proof checker we wrote ourselves
1. **Problem.** Unit tests, property tests, fuzzing and proofs drift apart. An audit of ct-compare found a hand-written assurance report and a property test that compared `a==b` with `a==b` (#19054).
2. **Decisions and trade-offs.**
   - Write a claim once in Warrant and derive every evidence kind from it. Reports are computed from manifests, never hand-written, and fail closed on unverified ids.
   - An independent Python oracle (#19499) checks the Rust generator.
   - A portable corpus is replayed by each language lane, and a 461-case conformance kit (#19489) gates new lanes.
   - Proofs use the repo's own PIF (VER32), checked by a small kernel implementing Lean 4's type theory. Both use `#![forbid(unsafe_code)]` and have no third-party dependencies. Converters sit outside the trusted base.
3. **Implemented.**
   - The Python, TypeScript and Go lanes each enumerate 572,109 cases with byte-equal digests and 8 negative controls (#19354, #19368, #19493).
   - Python and TypeScript `ir.fixed`/`ir.tuple` lanes pass all 1,452 kit cases (#20204, #20205).
   - `lean-kernel` and `pif-check`: "our kernel checks a theorem from PIF" (#20032). Nat equality generation (#20530). Strict dependency-closure diagnostics (#20562).
   - `typescript/warrant-compiler` is a zero-dependency parser, type checker, evaluator and claim verifier that can run in a browser (used by the W3 playground).
4. **Paths.** `code/specs/VER04*.md`, `VER32`, `VER33`, `code/specs/VER-BACKLOG.d/{portable-warrant,warrant-adl}.md`, `rust/{warrant-grammar,warrant-ir,warrant-corpus-gen,ca-assurance-report,lean-kernel,pif-check}`, `{python,typescript,go}/warrant-corpus`, `python/warrant-oracle`, `typescript/warrant-compiler`, `code/assumptions/*.json`.
5. **Validate.**
   - `cd code/packages/rust && cargo test --locked -p lean-kernel` gives about 247 passed (35 s).
   - `cargo test --locked -p pif-check --test control_binding_diagnostic` gives 11 passed.
   - In `rust/logic-gates`, run `ca-assurance-report --check` with no flags. It fails closed: "9 evidence id(s) are static attestations no tool checks".
6. **Evidence.**
   - 56 `assurance_report.json` files and about 270 claims: 265 unlabelled, 3 `bounded`, and 1 `proved`. The proved one is `ct_eq_u64_soundness`, a narrow DRAT certificate at rung R0 with 53 assumptions.
   - Logic gates are tested in 18 lanes, with the Rust report at report-only.
7. **Limitations (must be on the page).**
   - Gate proofs (G-M1, 89 goals) are not on main and use a test-fixture sign-off.
   - The kernel is tested, not proved, and not cross-checked against the official Lean kernel.
   - Warrant generates evidence today, not implementations. "Algorithm → idiomatic code in 18 lanes" is VER33 (draft) and the owner-authorized `warrant-adl` queue.
   - `logic-gates/BUILD:94` passes `--allow-unverified`.
8. **Demo (3 min).** In the browser playground (W3): write a model and a claim, see the counterexample, then fix it. Then show the three-lane corpus digest table. Then run `pif-check` refusing a tampered chain.
9. **Flagship slice (PF-043, run through the existing warrant-adl queue, not a fork).** One small algorithm (e.g. FNV-1a, gcd or binary search) → idiomatic Rust, Python, TypeScript and Go. Each output passes its own linter (clippy, ruff, `tsc --strict`, `go vet`), imports no runtime helper, and is checked against the same corpus. The product page shows the four outputs side by side.

### S5. Eight backends, one answer: the execution matrix
1. **Problem.** Prove that one shared IR (IIR) produces identical observable behaviour when lowered to very different targets, for many frontends.
2. **Decisions and trade-offs.**
   - IIR is the narrow waist.
   - Each matrix row declares the backends it is proven on. A cell counts only when it actually runs and its output is asserted.
   - A missing external tool means skip; a real error means fail.
   - A guard test keeps the coverage document's counts in sync with the source.
3. **Implemented.**
   - 15 frontends.
   - Backends: NativeAOT, LLVM, WASM, JVM, CLR, VM, JIT, and BEAM on selected rows.
   - Miri blocks PRs on the runtime substrate crates, and a geiger unsafe budget applies.
4. **Paths.** `code/packages/rust/lang-aot/{src/lib.rs,tests/lang_matrix.rs,BUILD}`, `code/specs/{LANG00,LANG01,LANG-PLATFORM-MATRIX,LANG-VM-FEATURE-COVERAGE}.md`, `.github/workflows/lang-runtime-safety*.yml`.
5. **Validate.**
   - `cargo test --offline -p lang-aot --test lang_matrix -- --list` lists 589 tests.
   - `… lang_matrix twig_` gives 9 passed (51 s).
   - `cargo test -p lang-runtime-core -p dynval-runtime` gives 187 + 70 passed.
6. **Evidence.**
   - About 1,077 rows. Algol60 accounts for 558, so lead with the language spread rather than the total.
   - Cited full run: 163 programs, 1,161 cells, 0 skips (#14317).
7. **Limitations.**
   - The full unfiltered matrix is not in normal CI (VM-025).
   - The `LANG-PLATFORM-MATRIX.md` header is stale.
   - There are no compiler performance benchmarks.
8. **Demo.** Show one `Prog` row, run the twig subset, and show the JIT-versus-VM agreement test.

### S6. Lego bricks: grammar files that became a language factory (Lattice, CLI Builder)
1. **Problem.** Write a lexer and parser once and get them in every lane.
2. **Decisions and trade-offs.**
   - Declarative `.tokens`/`.grammar` files are compiled into checked-in, readable code (#345, #356) rather than interpreted at runtime.
   - The engine was hardened against JSON, CSS3, TOML, XML, SQL, Excel, Verilog/VHDL, ES1–ES2025, Python, ALGOL 60, Prolog, HTML5 and Kiln's own syntax. Each one forced a real feature: pattern groups (#112), layout lexing (#770), soft keywords (#549).
3. **Products built on it.**
   - **Lattice** (#169, a pure CSS superset): a live playground, 15 lanes, and 5 bugs found by dogfooding it in Engram (#303).
   - **CLI Builder** (#59): a CLI's shape lives in JSON; one spec drives 12 language implementations and the 56-tool Unix suite (#114).
   - **Mermaid** (grammar-first pivot #10137).
4. **Paths.** `code/grammars/*`, `{lang}/grammar-tools`, `{lang}/lexer`, `{lang}/parser`, `programs/typescript/lattice-docs`, `{lang}/cli-builder`.
5. **Demo.** The grammar playground (W3): pick a grammar, type input, and watch tokens and the tree. Then the Lattice playground, then the CLI Builder playground.

### S6b. Forme: the authoring pipeline that builds this site
1. **Problem.** Blogs, docs sites, books, landing pages and terminal output are usually separate tools. FM00 (#1153, 2026-04-23) argues they are configurations of one typed DAG of capability-aware stages.
2. **Decisions.**
   - Typed stages: source → parse → transform → render → emit → deploy.
   - Content-hashed assets.
   - A plugin host that sandboxes "potentially malicious" authors (#3344; Seatbelt/Linux/Windows sandbox packages).
   - A style IR with AOT CSS slicing; an interactivity IR, so pages are no-JS by default and add islands only where needed.
   - Atomic deploy with rollback (#15797).
   - Exact affected-stage scheduling (#13827).
3. **Evidence.**
   - It builds the live landing page and blog.
   - Fail-closed release gates: Lighthouse median of 5, accessibility 1.0, performance ≥ 0.95, byte ceilings, no-JS fallback, strict CSP (#16667, #19154).
   - A 1,000-page incremental benchmark: 999 parser-cache reuses after a one-page edit.
   - A three-OS release verdict job in CI.
   - About 81 TypeScript packages.
4. **The site is the demo.** The Forme product page links to its own source and build report. Every page of the portfolio carries a "Built with Forme, build report" footer link: the build ID, the stage timings, and the content hashes.
5. **Limitations.**
   - No npm release or `npx` install story yet.
   - The shipped configs set `reproducibleBuild: false`. PF-010 turns it on for the new site.
   - FM00's "vision" header contradicts its status table (overclaim #2).

### S6c. Venture: a browser engine climbing the web's history one conformant era at a time
**Thesis (owner, 2026-11-30).** Build a small, embeddable, verifiable engine out of small pieces:
- Rust for memory safety;
- the VER backlog for the evidence bar;
- Warrant-style claims for each small piece: tokenizer, tree builder, URL, HTTP, image decoders, layout contexts.

The composed result is a simple browser engine that does not try to rival Chromium's breadth. It aims to be a trustworthy embedding target (help viewers, kiosks, in-app documentation, constrained devices). The JS engine follows the same rule: a small, test262-gated engine on the LANG VM, aimed at embedding rather than at V8 parity. The product page says this in its first paragraph, which turns the gaps into scope decisions.

**Origin motive: replace Electron, a supply-chain liability.**

Measured on 2026-12-01 with the GitHub alerts API, across all states:
- **Dependabot:** 6,543 alerts. 6,055 of them (92.5%) are in the JavaScript dev/build toolchain that web and Electron apps pull in: vite, vitest, postcss, esbuild, nanoid and others.
- **The `electron` package itself:** 169 alerts (2.6%).
- **Per app:** the Electron-bearing apps are the worst, because they bundle the whole toolchain. Journal 130, Todo 132, Engram's Electron host 114, Checklist 90 (counted by exact manifest path).
- **CodeQL:** 244 alerts, none in Electron paths. CodeQL flags our own code.

So the precise claim is "third-party JavaScript tooling produced about 92% of dependency alerts". It is not "Electron caused most alerts". The commit evidence:
- #11876: Electron's own `extract-zip` dependency carried an unpatched symlink path-traversal CVE with no upstream fix, which forced an Electron major bump across all 5 Electron apps.
- #5693: 55 Dependabot alerts (9 critical) in build-tool dependencies.
- #15839: clearing every npm advisory.

The response combines Venture (our own engine) with Mosaic native hosts: SwiftUI, Compose, Qt, WinUI and others, each with a shared Rust core. Electron releases are being retired. Examples:
- the Journal Electron release was replaced by the Mosaic Journal (#18368);
- the standalone checklist app was retired (#16000).

This is a supply-chain story as much as a UI story. It also belongs in S3 as doll 1, "fewer strangers", and in blog post B7. It gets its own post, B18, "Why we're replacing Electron". Its measurable claims:
- the dependency count per app, before and after;
- the alert count per app, before and after.

PF-049 computes both from the lockfiles at the before and after commits.

**Framing approved by the owner.** Venture began as an evolution of the Mosaic-era browser. The goal is a highly conformant, exhaustively validated, safe engine. It deliberately does not jump from 1993 to modern compatibility; it climbs era by era, and each rung is gated by conformance evidence.

1. **Ladder for the page.** Each era rung shows its own status:
   - **Rung 1, the Mosaic era:** HTTP/0.9–1.0, HTML 1.0–2.0, GIF/XBM images, forms.
   - **Rung 2:** HTML 3.2, tables, CSS1.
   - **Rung 3:** HTTPS, PNG.
   - **Rung 4:** CSS 2.1 and the modern parsing algorithms.
   - **Rung 5 onward:** JavaScript on the LANG VM, gated by test262.
2. **Evidence today.**
   - The WHATWG html5lib tokenizer passes 6,806/6,806 cases, and there are 2,654 local WPT tree-construction cases.
   - Grid and table formatting contexts.
   - Browser chrome authored once in Mosaic and emitted to each host.
   - Historical-web profiles (CERN HTTP/0.9, HTML 1992, HTML 2.0) ported to 8+ lanes, each with a Warrant wire contract (#20229–#20571).
   - Safety posture: Rust, a capability-scoped design, and fail-closed parsers.
3. **Honest gaps.**
   - HTTPS is not wired: `tls-platform` exists but is not connected.
   - No PNG, WebP or SVG decoding; no cookies; no cache; no JavaScript.
   - `venture-v0.9.1` ships libraries, not a runnable browser.
   - The visual fixtures use a synthetic font.
4. **Slices.**
   - **PF-048a: Runnable browser bundle.**
     - What: a macOS/Qt app in the release, with a loader for local and plain-HTTP pages.
     - Done when: it launches and renders a bundled 1993-era page set, with screenshots captured in CI using a real font.
   - **PF-048b: Mosaic-era conformance page.**
     - What: one page listing the HTML 2.0 / HTTP 1.0 profile test results, generated from the existing suites.
   - **PF-048c: Image decoding.**
     - What: GIF/XBM decoding (rung 1), then PNG using the existing `image-codec-png`.
     - Done when: decoding is fuzz-tested.
   - **PF-048d: HTTPS (rung 3).**
     - What: wire `tls-platform` (OS TLS) into `http1-client`.
     - Done when: it fetches an HTTPS page in CI against a local TLS server.
   - **PF-048e: Recorded demo.**
     - What: browse a bundled replica of the first website.

### S7. One UI language, nine native hosts: Mosaic → Trestle, Engram, Journal
1. **Problem.** Ship native apps on 9 platforms from one component description and one Rust core.
2. **Decisions and trade-offs.**
   - UI00 (#498) compiles to readable code for each target.
   - Kernel primitives were split from userland components (#3619, #3700).
   - The UI33-S2 review asked whether to abandon the single IR (#4666, #4671). The answer was native UI per platform, not pixel-perfect sameness.
   - The core is shared via WASM and a C ABI.
3. **Evidence.**
   - Trestle releases up to v0.5.14 (#18551).
   - Dogfooding found an absolute WASM URL bug (#14484).
   - "215 green emit tests, none built the output" led to a relocatability gate (#13926).
   - Accessibility and RTL table gate (#4136).
4. **Demo.** A generated gallery: one component with its React, SwiftUI, Compose, Qt and XAML source panes. Then the live Trestle and Engram.
5. **Limitations.** Startup failure recovery is still in progress on Compose, Qt, WinUI and Flutter. Releases are unsigned.

### S8. The LLM decomposes, the engine decides: Adjudication (research)
1. **Problem.** Get trustworthy answers when the model only turns text into a typed, byte-provenanced intermediate form. A deterministic engine (logic, constraints, CAS) adjudicates, with no model calls at answer time.
2. **Why it is a strong story.** The research record shows honest negatives:
   - ADJ25's foundational reset (#3087): "the central guarantee is not enforced".
   - Falsified specs.
   - ADJ55 (#4978): plain Claude and the ungrounded framework both missed a real case; only the grounded corpus caught it.
   - Pre-registered evaluations (#5268–#5316), including an "honest null".
   - The format-confound lesson about blind LLM judges (#5264).
   - The adj-loop's own audit of fabricated citations (#14047, #13934).
3. **Status.** Research. adj-lang 0.1.0, the constraint solver with dimensional types and IIS certificates, and MYCIN-2026 recall libraries. Show it as research with results, not as a product.
4. **Measured results** (reproduced during the 2026-11-30 audit).
   - **Ladder** (Gemma-3-4b, n = 20 per rung, 7 real-model scorecards):

     | Rung | Model alone | Model + engine |
     |---|---|---|
     | Rung 0 | 60% | 95% |
     | Optimisation witness | 30% | 100% |
     | Linear systems | 10% | 70% |

     The engine arm made zero fabrications across all 7. Rungs 4–157 are engine-only gold programs and must be labelled that way.
   - **Paper 1:**
     - E2 localisation is a clean null: pooled Δ −0.097, CI (−0.31, 0.10).
     - The ADJ99 "defensibility" metric turned out to be a format detector (a regex identified the arm 100% of the time), and rescoring reversed the sign.
     - On the 200-item, 20-domain benchmark: byte-accounting 100/100 and 98/100; no hallucinated rules 100/100.
5. **Demo, 60 seconds, reproducible today.**
   - `adj-lang-cli` on Cockcroft-Gault returns the exact value 80, with citations and a derivation tree.
   - `adj-verify` passes the axle-fatigue proof against its pinned source. Change one quoted number and it fails with `quote_missing` at byte 141.
   - The LP solver returns its optimum (620) and an UNSAT core for an infeasible case.
6. **Chief of Staff (Ready core, Prototype product).**
   - 705 commits.
   - Passing test suites: cli 43, daemon 60, read-write-separation 13, weather e2e 13, host 6.
   - Signed manifests that include the tool surface, per-agent brokers, and sandbox appliers on Linux, macOS and Windows. Channel cryptography is conformance-tested in 6 languages.
   - Gaps: no prompt-injection evaluation, no performance numbers, and one reference pipeline (weather).
   - Demo: a recorded terminal run of the weather end-to-end flow, plus a rejected manifest that both reads untrusted input and writes externally.
   - **PF-050:** add a prompt-injection fixture suite. It must show that a planted instruction in fetched content cannot reach an external action.
7. **Do not publish.**
   - Humanity's Last Exam items, which are in the adj99 and e2 data.
   - The NEJM/PMC vignettes and the SimpleQA, TruthfulQA and MedQA outputs, until their licences are checked.
   - "Passes the board" wording. It rests on 27 self-authored stems and 4 meningitis vignettes.
   - Medical pages carry a "not medical advice" banner.
   - The privacy lint gets these dataset names as deny patterns for published pages.

### S9. From NAND to Nib: our own 4-bit CPU, on a path to fabrication
Today a Nib program already produces identical results on the behavioural and gate-level 4004 simulators (verified). The critical missing brick is sequential logic (flip-flops) in the HDL, netlist and synthesis chain. Full gap analysis and slices: Appendix C.
- **Problem.** Prove the bricks compose all the way down: our gates → our 4-bit CPU (4004-class ISA, our own name and design) → our gate-level simulator → our Nib compiler → a running program. Then publish a design someone could fabricate.
- **Existing bricks.** Transistor/CMOS models, logic gates (18 lanes), arithmetic, the 4004 behavioural and gate-level simulators, Busicom, the Nib→4004 compiler (#687+), and the silicon chain (hdl-ir, elaboration, hardware-vm, gate-netlist, tech-mapping, iCE40 bitstream, asic-floorplan, fab-process-sim, #1292–#1355).
- **Slice.** §7 PF-046.

### S10. Board VM: a REPL for hardware, then eject
**Owner's vision:** ship a very small VM to a microcontroller board; driving the hardware becomes a REPL loop; when the program is ready, "eject" it into a standalone native/AOT artifact. History so far:
- spec #2081 (2026-05);
- about 150 commits;
- Uno R4 firmware with USB CDC;
- ESP32/Pico targets;
- Ruby, Python and Lua bridges;
- an eject-to-AOT artifact.

**Status: Prototype.** Detail comes from the 2026-11-30 audit.

**What works.**
- 31 Rust crates, a Ruby gem, a Python native extension, and C/C++ protocol ports: about 67k lines of Rust with 613 test functions.
- Specs BVM00–07 and BVM10. The core landed on 2026-05-04 (#2081–#2085), and fixes continued through #20421.
- Verified test runs: ir 89, protocol 14, runtime 54, loopback 3, eject 7, CLI 48. The CLI tests drive HELLO, capabilities, upload, run, PING and STOP against an in-memory fake board, over loopback TCP and over fake BLE.
- `board-vm eject blink` emits a 36-byte program with a CRC and its required capabilities.

**Gaps.**
1. No hardware-free entry point: the fake board is test-only, there is no `loopback://` or `sim` endpoint, and there is no WASM build.
2. Eject is hard-coded to blink and cannot capture a REPL session. "Eject to native/AOT" exists only in the spec; today eject embeds bytecode for the VM.
3. There is no commit-bound real-board smoke receipt for Uno R4, ESP32 or Pico. This needs the owner's hardware.

**Slices.**
- **PF-047a: Simulated-board endpoint.**
  - Status: done (#20589).
  - What: `board-vm sim` or a `loopback://` endpoint, about 200 lines.
  - Done when: `repl`, `caps`, `blink` and `eject` run in a terminal with no hardware, and a scripted session is checked in CI.
- **PF-047b: In-browser demo.**
  - What: compile loopback, protocol and ir to WASM and animate an LED in the page.
  - Done when: the demo works with no network calls and under the strict CSP.
- **PF-047c: Eject a REPL session.**
  - What: eject captures the session transcript as a program.
  - Done when: the ejected artifact replays the session byte-for-byte on the fake board.
- **PF-047d: Real-board receipt** (owner-run).
  - Done when: a commit-bound log from a physical Uno R4 or Pico blinking an LED is committed.
- **PF-047e: True AOT eject** (later). The bytecode is lowered through the LANG AOT path to native firmware.

### S11. Systems and data: buried highlights
None of the Systems & Data products has a web demo today. Each item below gives its evidence and then the demo to build.

**1. mini-sqlite differential oracle.**
- Evidence: `rust/mini-sqlite/tests/differential_oracle.rs` runs about 250 cases against real SQLite, and the divergence ledger is empty.
- Demo, PF-051: a WASM SQL playground with an "oracle-checked" badge. A sqllogictest percentage is the next conformance number to produce.

**2. Database from the physics up (Go).**
- Evidence: about 170 packages (100 `storage-*`, 53 `ftl-*`, 14 `nand-*`, 11 `hdd-*`), roughly 139k lines, started 2026-11-25. Tests pass for WAL recovery, the FTL page map and B+ leaf splits. There is no SQL layer or integrated `Open()` yet.
- Demo, PF-052: a crash-cut demo page that shows power loss mid-write followed by recovery, with the evidence trail.

**3. Gate-level vintage CPU zoo.**
- Evidence: IBM 704, CDC 6600, System/360 and /370, 6502, 8086, VAX and more. Only ARM1 is live today. No external test vectors are used yet (Dormann, SingleStepTests).
- Demo, PF-053: a CPU zoo page that reuses arm1-web.
- Follow-up, PF-054: external-vector conformance for the 6502, Z80 and 8086.

**4. mini-redis C10K.**
- Evidence: 10k held connections with 0 failures and PING p99 of 27 ms. Mixed operations at 10k have p99 of 2.9 s on one saturated core.
- Demo, PF-055: a results page that is honest about methodology.

**5. Compression lab and SPICE playground** (PF-056, PF-057).
- SPICE found a compatibility bug: a first line that is not a comment is parsed as a card rather than the title, unlike Berkeley. Fix it with a regression test.

**6. Conduit.**
- Non-Rust lanes need a prebuilt `libconduit_capi.a`. The Go lane fails to link otherwise. PF-058 documents and automates this.

### S12. Verify before showcasing
**PF-009: the build tool's own tests.** `go test ./internal/...` in build-tool ran over 2 minutes and failed during the audit, and `-dry-run -diff-base HEAD` on a clean tree reports all 6,160 packages as would-build. Investigate both before featuring the build tool. Each is either fixed with a lesson or explained on the page.

---

## 4. Specific moves: what changes, where, and what moves out

### 4.1 Root README (`README.md`, 665 lines → about 220)
Keep the learning orientation, but put the reviewer path first.

1. **Lines 1–16 → a new top section.**
   - Title.
   - A two-sentence pitch (§1).
   - One link row: Products · How it's built · Blog · Learn · Live labs.
   - A generated evidence strip: merged PRs, lanes, packages, lessons, and the "as of" SHA.
2. **New section "If you have ten minutes".** Five rows (S1–S5). Each row has one sentence, one command, and one link to its product page.
3. **New section "Product lines".** The §2.2 table, one row per line, with links to `/products/#line`.
4. **Keep "The Big Picture" (L18–36),** condensed. Delete the hand-written snapshot (L38–66) and replace it with the generated strip.
5. **Move "Major Project Tracks" (L169–415)** into the generated product catalog (site plus `code/PRODUCTS.md`, generated from the same `.product` data). Leave one paragraph per line in the README.
6. **Move "Build System" (L450–535)** into `code/programs/go/build-tool/README.md` and the Kiln page. Keep three lines and a link.
7. **Move "CI and Quality Gates" (L536–563)** onto the "How it's built" page. Keep a five-bullet summary.
8. **"Where to Start" (L593) and "Live Pages" (L623–661)** become the "Learn" section, unchanged in content.
9. **License section.** Requires an owner decision (§8).

### 4.2 Repository metadata (needs owner OK; one `gh repo edit`)
- **Description:** "An AI-agent-run software factory: validated building blocks, from logic gates to compilers, build systems and browsers, in 18 languages."
- **Homepage:** `https://adhithyan15.github.io/coding-adventures/`
- **Topics:** `ai-agents`, `agentic-engineering`, `build-systems`, `compilers`, `formal-verification`, `supply-chain-security`, `monorepo`, `polyglot`, `programming-languages`, `webassembly`.
- **`LICENSE`:** the README says "copyrighted" while the site package.json files say MIT. Pick one (§8).
- **`.gitattributes`:** mark generated content `linguist-generated` (loop-state JSON, generated corpora, compiled grammars) so the language bar and diffs show real source.

### 4.3 Profile and personal surfaces
Personal and professional profile changes are owner actions. They are kept in a private note outside this repository.

### 4.5 Move out of the spotlight (do not delete)
- **Not featured on the front door:**
  - Raw PR counts on their own; always pair them with gates and reverts.
  - The human-language loop's commit volume. Present it under Learn as a content pipeline.
  - The adj-loop and curriculum churn.
  - smart-home, until it has a demo.
  - `vos`; describe it as a research direction only.
- **`.claude/*-loop-state.json`** (for example the 14.9k-line package-parity state): leave in place, since loops depend on it, but mark it `linguist-generated` and never link to it.
- **`lessons.d`:** do not prune. Add a curated "Top 25" and categorise the 328 uncategorised lessons (PF-014).

### 4.6 Overclaim fixes (one docs-only PR, PF-004)

| # | Location | Fix |
|---|---|---|
| 1 | README L38–66 (stale snapshot dated 2026-10-25; 47 workflows, now 52) | Replace with the generated strip |
| 2 | README L312–339 (Forme) and `FM00-forme-vision.md` (header says "Vision, not build-ready"; the status table says Implemented) | Reconcile, and use the §2.1 vocabulary |
| 3 | `code/specs/LANG-PLATFORM-MATRIX.md` header ("ten languages", 2026-09-05) | 15 frontends, regenerated date |
| 4 | `VER00` §1 policy written as if in force | Add "target policy; not yet enforced" |
| 5 | `rust/ct-compare` "proved" | Always cite the rung (R0), the 53 assumptions and the trivial-miter certificate |
| 6 | Any "gates verified in 18 lanes" | "Tested in 18 lanes; Rust report-only"; surface `logic-gates/BUILD:94 --allow-unverified` |
| 7 | "JS engine" anywhere public | "test262 parse-level gate (83,741/102,955)" |
| 8 | TLS pages | Keep "not an endpoint" prominent |
| 9 | `CLAUDE.md`'s security review | Describe it as a pre-push convention, not a CI gate (or make it one) |
| 10 | CodeQL claims | Note that Rust is not scanned until PF-042 |

---

## 5. Site design on Forme

### 5.1 Information architecture
New routes:

| Route | Content |
|---|---|
| `/` | Redesigned front door: hero, evidence strip, three doors, product lines, featured demos, then the existing "Pick a thread" and "Live labs" sections, unchanged and lower on the page |
| `/products/` | Catalog grouped by line, with filters for status and evidence (CSS-only, so no JS is needed) |
| `/products/<slug>/` | One page per product |
| `/factory/` | How it's built: workflow diagram, gates table, growth and CI charts, the engine-swap story, supply-chain dolls |
| `/factory/lessons/` | Curated Top 25 plus category counts generated from `lessons.d` |
| `/factory/timeline/` | Generated from git history, by month and thread |
| `/blog/<slug>.html` | Existing pattern |

**Preserved routes (gated by PF-011):** `/`, `transistors/`, `logic-gates/`, `arithmetic/`, `arm1-web/`, `busicom/`, `eniac/`, `electronics-visualizers/`, `nib-web/`, `lattice/`, `commonmark/`, `code39/`, `engram/`, `engram-docs/`, `journal/`, `ml-learning/`, `human-languages/books/`, `mosaic-docs/`, the task-app path, `blog/index.html`, `blog/rss.xml`, and the three existing posts. Root anchors `#paths`, `#labs` and `#forme` are kept. (`language-ladder/` was dropped from this list when the app was retired.)

### 5.2 Build architecture
- **New site** `code/sites/products`, a sibling of `landing-page` and `blog`. It reuses their stage DAG: source → parse → resolve-assets → route → render → load-assets → emit. It is multi-route, so `landing-page/verify.ts`'s single-route rule stays untouched.
- **Data model.** One file per product, `data/<slug>.product`, in the `.landing`-style declarative format. Fields: `name`, `line`, `status`, `evidence[] {badge, path, note}`, `pitch`, `why`, `how` (diagram asset), `demo {kind: live|recording|commands|playground, href}`, `paths[]`, `commands[] {cmd, expected}`, `limitations[]`, `timeline[] {pr, date, note}`, `builtFrom[]`/`usedBy[]` (generated), and `posts[]`.
- **Generated inputs** (`code/scripts/portfolio_stats.py` → `code/sites/data/portfolio-stats.json`, stamped with the SHA):
  - counts;
  - monthly growth series;
  - CI time series (from a committed snapshot, since the GitHub API is not reproducible);
  - `builtFrom`/`usedBy` edges from the build-tool plan.
- **Landing page.** Redesigned in `data/index.landing`. It keeps the single route and adds the generated evidence strip and the product lines.
- **Deploy.** `deploy-products.yml`, modelled on `deploy-blog.yml`: build:clean → tests → dry-run → checksum → deploy into `products/` and `factory/` while preserving sibling directories. It joins the shared `gh-pages-deployment` concurrency group.

### 5.3 Product page template
Adapted from the Lattice page's sections:
1. Hero: name, one-line pitch, status badge, evidence badges.
2. Why we built it.
3. How it works: diagram and key decisions.
4. Try it: a live link, a playground link or a recording, plus copyable commands with expected output.
5. Evidence: each badge with its path and measured number, stamped "as of SHA".
6. What's not done yet (required, never empty for anything below `Live`).
7. Built from / used by.
8. Timeline (key PRs).
9. Source paths.
10. Related posts.

The page uses no JavaScript by default. Interactive demos are separate apps that the page links to, which keeps the strict CSP intact.

The first incremental CLI Builder docs improvement is a source-backed Unix-tools
walkthrough: show the actual `head` contract, generated help, a successful
invocation, an invalid flag with its exit status, and `wc` as a second consumer.
Include source-checkout prerequisites without implying an npm release exists.
Render the walkthrough from the TypeScript package README, link it from the
product page, and verify the documented commands against the real programs.
The broader sandbox, hostile-input, property, recorded-fuzz and quality gates
remain separate delivery slices; they do not block this documentation change.

### 5.4 Gates, all fail-closed in CI
1. **Accessibility and performance.** Extend `code/sites/blog/web-quality.ts` to cover `/`, `/products/`, one product page and `/factory/`. Accessibility must be 1.0 and performance at least 0.95 (median of 5), with per-resource byte ceilings, a no-JS fallback and the strict CSP.
2. **Reproducibility.** `reproducibleBuild: true` for the products site. A two-build byte-identical check runs in CI, and a sha256 manifest is verified as in `verify.ts`.
3. **Claims lint** (`code/scripts/portfolio_claims_lint.py`):
   - status and evidence values come from the closed sets;
   - every path exists at HEAD;
   - `Kernel-checked` requires a `.pif` claim chain on main;
   - `Live` requires a URL in the preserved or deployed list;
   - anything below `Live` must have at least one `limitations` entry;
   - numbers in README, landing and product pages must equal `portfolio-stats.json`.
4. **Route preservation.** A build-time list check, plus a post-deploy HEAD request for every preserved route.
5. **Privacy lint.** Refuses absolute home paths, email addresses, private repository names and a private wordlist. The wordlist is supplied through an env var or untracked file, so the deny-list itself does not disclose anything.
6. **Command check.** Every `commands[]` entry is run in CI on the product's lane, or is marked `manual` with a recorded output and date.

---

## 6. Blog series (Forme, one post per PR, sourced from git history)

| # | Title | Sources | Line |
|---|---|---|---|
| B1 | Why we wrote our own build tool, and how goroutines kept CI around five minutes | #9, #16, #17, #146, #366; CI series | Dev infra |
| B2 | 212 ways a build tool failed us, and what each one taught | `lessons.d` (BUILD and Windows categories) | Dev infra |
| B3 | Swapping the engine while the car is running: Kiln | #19218, #19280, #19337, #19887, #20397, #20453 | Dev infra |
| B4 | One lesson per file: how 2,392 agent mistakes became rules | `_meta.md`, #1621 | Factory |
| B5 | Gates that fail closed, and the ones that didn't | bare-grep lesson, #12153, #19054, #15407 | Factory |
| B6 | A green PR is not a mergeable PR; 70% of our CI was queueing | #13815, #13929, #13854 | Factory |
| B7 | Nesting dolls: supply-chain defence since day two | #21, #339, VER08b, #2246, publish.yml | Security |
| B8 | We found an RCE in our own books workflow | #12758, #12543 | Security |
| B9 | Evidence that computes itself | #19054 → #19499 → #19489 → #20204 | Trust |
| B10 | A proof checker small enough to trust | #20032, #20530, #20562 | Trust |
| B11 | Eight backends, one answer | #5403, #5899, #5956, #14317 | Languages |
| B12 | Grammar files as lego bricks | #42, #49, #112, #345, #303 | Languages |
| B13 | One UI language, nine hosts | #498, #3700, #4671, #13971, #14484, #13926 | Interfaces |
| B14 | The LLM decomposes, the engine decides, and the honest nulls | #2652, #3087, #4978, #5311, #5264, #13934 | Trust |
| B15 | Post-mortem: the loop that stalled for eight days | #17288, #19029 | Factory |
| B16 | From NAND to Nib on our own 4-bit CPU | after PF-046 | Machines |
| B17 | When a spec testsuite beats 500 green unit tests | #11366 | Languages |

**Rule for every post:** every number cites a PR or a command, and every claim uses the §2.1 vocabulary. The privacy lint runs on each post, and I fact-check against the commits before merge.

---

## 7. Implementation backlog (dependency-ordered)

**Conventions.**
- Every row is one PR of about 100–400 lines, in its own worktree, with a CHANGELOG.d entry.
- Run security review before push, babysit the PR, and auto-merge per the repo rules.
- **Models:** Haiku for mechanical work (data files, categorisation, deploy-workflow clones); Sonnet for implementation and drafting; Opus to coordinate and review every PR for accuracy and privacy before it is marked ready.
- **CI load:** site PRs touch only `code/sites/**`, `code/scripts/portfolio_*` and one workflow, so their CI footprint is small. Flagship slices follow the "hold queue when CI is overwhelmed" rule.

### W0. Truth and hygiene (start immediately)

**PF-001: Land the spec and backlog.**
- Depends on: owner approval.
- What: land PF00 and `PF-BACKLOG.d/` with this content, sanitised.
- Done when:
  - the spec merges;
  - the privacy lint is clean;
  - no other spec is changed.

**PF-002: Status/evidence vocabulary and claims lint.**

Status: done (#20596).

- Depends on: PF-001.
- What: a PF01 spec with the §2.1 vocabulary, plus `portfolio_claims_lint.py` with tests.
- Done when:
  - the lint rejects an unknown badge;
  - it rejects a `Kernel-checked` claim with no chain on main;
  - it rejects a missing path;
  - it rejects anything below `Live` with no limitations;
  - test coverage is at least 95%.

**PF-003: Generated statistics.**

Status: done (#20591).

- Depends on: PF-001.
- What: `portfolio_stats.py` and `portfolio-stats.json`, with tests.
- Done when:
  - output is deterministic for a given SHA;
  - it includes the monthly growth series and lane count;
  - the CI-series snapshot is committed with the commands that produced it.

**PF-004: Overclaim fixes (docs only).**

Status: done (#20593).

- Depends on: PF-002.
- What: the ten §4.6 fixes.
- Done when: all ten are fixed and the claims lint passes on the touched documents.

**PF-005: `.gitattributes`.**

Status: done (#20595).

- Depends on: nothing.
- What: mark loop state, generated corpora and compiled grammars `linguist-generated`.
- Done when: the GitHub language bar is checked after merge and loop-state files collapse in diffs.

**PF-006: Repository metadata.**

Status: done (owner, verified 2026-12-09): description, homepage, topics and MIT licence are set on the repository.

- Depends on: owner OK.
- What: one `gh repo edit` (§4.2).
- Done when: the description, homepage and topics are set.

**PF-007: LICENSE.**

Status: done (#20662).

- Depends on: an owner decision. Decided 2026-12-01: all code is MIT; books and other released content keep CC BY-SA 4.0 or the licence they already carry.
- What: add the file and fix the README. The root `LICENSE` (MIT) and `LICENSING.md` (which content is under which licence) record the decision.
- Done when: GitHub detects the license, and the package metadata is consistent or its exceptions are documented.

**PF-008: Privacy lint.**

Status: done (#20598).

- Depends on: PF-001.
- What: the lint script, wired into the site build.
- Done when: it refuses seeded fixtures for each pattern and the private wordlist is never committed.

### W1. Front door

**PF-010: `code/sites/products` scaffolding.**

Status: done (#20600).

- Depends on: PF-002, PF-003, PF-008.
- What: the `.product` parser and renderer, the catalog, three seed pages (build-tool, kiln, lattice), and `deploy-products.yml`.
- Done when:
  - the §5.4 gates 1, 2, 3 and 5 pass;
  - the build is byte-identical across two builds;
  - no JS is shipped;
  - sibling gh-pages directories are preserved (verified by a dry-run listing).

**PF-011: Route-preservation gate.**

Status: done (#20600), preserved-route deploy check.

- Depends on: PF-010.
- What: the build-time and post-deploy check.
- Done when:
  - every §5.1 preserved route returns 200 after deploy;
  - removing any one of them fails CI in a test fixture.

**PF-012: Landing redesign.**

Status: done (#20709).

- Depends on: PF-003 and PF-010.
- What: the front door.
- Done when:
  - `verify.ts` passes, including the single-route rule;
  - the anchors are kept;
  - every statistic comes from the JSON;
  - Lighthouse accessibility is 1.0;
  - there is one-click navigation to the three doors.

**PF-013: `/factory/`.**

Status: done (#20893).

- Depends on: PF-003 and PF-010.
- What: the "How it's built" page.
- Done when:
  - it includes the workflow diagram, gates table, growth and CI charts as SVG with tables as fallback, the engine-swap and nesting-doll sections, and the limitations;
  - every number is generated;
  - it passes the gates.

**PF-014: `/factory/lessons/`.**

Status: done (#20893); categorisation done (#20781). The last 14 uncategorised lessons were filed in the commit that records this status.

- Depends on: PF-010.
- What: the curated Top 25, generated counts, and the categorisation of the 328 uncategorised lessons. The categorisation is a separate Haiku-batched PR that touches only frontmatter.
- Done when:
  - `lessons.py validate` reports 0 problems;
  - the uncategorised count is 0 or each remaining case is justified;
  - each Top-25 entry links lesson → PR → fix.

**PF-015: README rewrite.**

Status: done (#20635).

- Depends on: PF-003 and PF-012.
- What: the §4.1 rewrite.
- Done when:
  - it is at most 250 lines;
  - every command in "ten minutes" was run, with its output recorded in the PR;
  - the numbers equal the JSON;
  - no route or doc link is broken (checked by a link checker).

**PF-016: Profile README and pins.**
- Depends on: owner OK.
- What: §4.3.
- Done when: the profile renders, the repo is pinned, and the privacy lint is clean.

**PF-019: "Now building", an auto-updating activity feed on `/factory/`** (owner request, 2026-12-01).

Status: done (#20893).

**What.** A section on `/factory/`, plus a per-product "Recent activity" block on each product page. It shows what the factory is working on right now and which product, spec and backlog item each change belongs to. Generated, never hand-written.

**Data sources, all from the repository, no network at build time:**
- **Recently shipped:** commits on `main` in the last 14 days. Squash subjects carry PR numbers (`(#NNNNN)`), so a subject maps to a PR link.
- **Spec and backlog IDs:** extracted from each commit's subject and body. Patterns:
  - spec prefixes as they appear in `code/specs/` file names (e.g. `KILN04`, `VER33`, `PF-046`, `ADL-061`, `BVM04`, `LANG84`, `TW05`);
  - backlog row IDs that appear in `code/specs/*BACKLOG*` files.

  An ID resolves only if a spec file or backlog row with that ID exists, so the feed never invents a link.
- **Product mapping:** each product's `.product` `paths` and spec prefixes (PF01). A commit belongs to a product when it touches one of the product's paths or names one of its specs.
- **In progress:** backlog rows whose status cell says in progress / PR pending / open in the `*BACKLOG*` files and `VER-BACKLOG.d/*`.

**Open PRs.** A snapshot from the GitHub API, taken by the deploy workflow with its read-only `GITHUB_TOKEN` and written as a data file before the build. It is labelled with its timestamp and shown only if present, so local and test builds stay reproducible from a fixture. Open-PR titles and branch names are untrusted input: they are rendered as escaped text only, never as HTML, and run through the privacy lint.

**Freshness.** The products/factory deploy gets a `schedule` trigger (daily) in addition to push, so the feed updates even when no products-site file changes.

**Size (added 2026-12-13).** The full feed at `/factory/now-building/` has a byte bound that holds for any input the parsers accept, so its page-weight ceiling never has to follow activity upward. Count caps alone (8 changes per product line, 25 backlog rows, 30 open PRs) did not bound it: one change naming 26 specs cost 3.5 KB, and the ceiling was raised from 48 to 64 KiB, with 80 KiB proposed next. The renderer now applies three layers (`code/sites/products/now-building-budget.ts`): count caps (the 10 most active product lines, 8 newest changes each, 3 product and 3 spec links per change); text clips (titles and backlog text to 120 code points, labels to 40, the full text one click away in the linked PR or backlog file); and byte budgets (a row over 1 KiB falls back to its bare form, and each list takes rows newest first until its budget, 20 + 5 + 7 KiB, is spent, so the oldest drop first). The document bound is 44 KiB, proved by `now-building-size.test.ts` on hostile input; the gate ceiling is 48 KiB.

**Privacy.**
- Commit subjects are already public, but the feed passes every rendered string through the privacy lint.
- Bot commits (dependabot) are grouped, not itemised.
- Author names are not shown; agent platform is shown only via branch prefix.

**Done when:**
- the generator is a tested script with a fixture repository history;
- the IDs → spec links resolve, with an unknown ID rendered as plain text;
- product pages show their last 5 items;
- `/factory/` shows the last 14 days grouped by product line, plus "in progress" backlog rows;
- the daily scheduled deploy works;
- the Lighthouse and no-JS gates still pass;
- the build is byte-identical for a fixed `--as-of` commit.

**PF-020: The wayback machine: a collection page, then a landing page for every package** (owner request, 2026-12-01).

**Framing.** The repository is "a bit of a wayback machine": it brings old technology back to life, to understand and appreciate the ingenuity of the people who built it and the constraints they worked within.

**PF-020a: Collection page** at `/products/wayback/`. It lists every historical reconstruction from a declarative data file, grouped as follows:

Status: done (#20893).

- early computers;
- the gate-level CPU zoo (every `*-gatelevel` package);
- historical languages;
- historical software (VisiCalc, Macsyma, Unix history, MYCIN, games, the historical OS);
- the early web (HTTP/0.9, HTML 1992/2.0, Venture).

Each entry has: era, what was rebuilt, the constraint or ingenuity it shows, status (§2.1), source paths, live demo and spec. The README, landing page and `/about/` link to it.

**PF-020b: A landing page for every package, with honest completeness against the VER ladder** (owner clarification, 2026-12-01: all packages, not only simulators).

Status: done (#20893).

**Scale and shape.** One page per package name at `/products/packages/<name>/`: 2,320 distinct names across 6,063 `code/packages/<lane>/<name>` directories (2026-12-01). Each page has a per-lane table for its mirrors. There is also an index at `/products/packages/`, searchable without JavaScript: grouped by product line and first letter, and linked from each product page's "built from" list. Everything is generated from the repository at build time, and nothing is hand-written per package.

**Each page shows:**
- what the package is, taken from its README's first paragraph;
- the product it belongs to;
- its lanes and their status;
- how to use it on its own (install line, minimal example from the README, dependencies);
- built from / used by;
- recent activity (PF-019);
- links to its spec, specs and backlog rows.

**Honest completeness, computed per lane.** Three parts:
1. **VER31 floor checks F1–F12**, each shown as `met`, `not met` or `not computed yet`, and never guessed:
   - computable statically from the tree:
     - F7: README and CHANGELOG present;
     - F8: zero third-party runtime dependencies, by parsing the manifest;
     - F9: licence and `LICENSE` file;
     - F4: `security-review.json` present;
     - F6: bench manifest present;
     - F5 and F10: assurance report present;
     - tests present;
   - shown as `not computed yet` until a CI job records them:
     - F1: tests pass;
     - F2: coverage;
     - F3: lint;
     - F11 and F12: release only.
2. **Claim ladder rung (VER31 §4).** Read from the package's `assurance_report.json` where one exists; there are 57 today. The rungs are tested, bounded(N), checked, proved, and proved with baseline discharged, and the page shows the report's verdict. A package with no report says "not on the ladder yet". It never implies a rung.
3. **What's pending:**
   - the floor checks not met;
   - open VER-BACKLOG rows that name the package;
   - for a lane missing relative to the 18 host lanes, "no <lane> implementation".

**Rollout.**
1. The generator, the index, and one product line end to end.
2. All packages.
3. A CI job that records F1–F3 per package from the existing build, so "not computed yet" turns into facts over time.

**Done when:**
- every package directory maps to exactly one page;
- no page states a rung or floor result that the repository doesn't compute;
- the claims lint and privacy lint pass on the generated pages;
- build time and page weight stay within the site's budgets: incremental builds reuse unchanged pages, and Lighthouse passes on a sampled set;
- adding a package needs no hand-written page.

**PF-020c: Package pages are the published documentation, kept current by agents** (owner direction, 2026-12-01).

Status: done (#20893).

**Goal.** Every package can eventually be published to its own registry on its own (crates.io, npm, PyPI, RubyGems, Hex, pub.dev, NuGet, Maven Central, Go modules, …). It must have no third-party dependencies (VER31 F8). Any in-repository dependencies are either published first, leaf to root, or packaged into the artifact as source. Its landing page then tells a user exactly how to use it.

**Content comes from text in the package.** The page is generated from plain-text files inside the package directory, never from text in the site:
- the README sections `## What it is`, `## Install`, `## Usage` and `## Limitations`;
- optional `docs/*.md`.

So the agent that changes or fixes a package updates its README or docs in the same PR, and the page rebuilds from it. Missing sections render as "not documented yet", which is itself a pending item on the page.

**Install instructions per lane, computed, never hand-typed.**
- **Published:** the registry name and version come from the package manifest. The install command comes from a per-ecosystem template. The page shows it only when the version is actually on the registry, which a CI job records, with a link to the registry page and the provenance attestation.
- **Not published yet:** "Not published yet", plus how to use it from source. Show the in-repository path and its local dependencies, leaf to root, from the build graph. State which VER31 floor checks still block publishing.
- **Dependency shape:** whether the package is self-contained (zero third-party dependencies), and which in-repository packages it needs published or vendored first.

**Agent rule.** Add a rule to `CLAUDE.md` and `AGENTS.md`: a change to a package's public behaviour updates that package's README usage and limitations in the same PR. A lint (PF-020d) flags a package whose public API files changed while its README did not, so the page never drifts from the code.

**Done when:**
- pages render install-from-source for every package and registry install for published ones;
- usage text comes only from package files;
- the drift lint runs in CI;
- the first published package shows a working install command with a provenance link.

**PF-021: Full documentation sites for flagship products, built with Forme** (owner request, 2026-12-01). This is also a deliberate Forme stress test.

Status: done (#20893).

**What.** A flagship product gets a multi-page docs section under its product page, rendered by Forme from markdown that already lives in the repository. The section has a landing page, a persistent sidebar, previous/next links, per-page tables of contents, and code samples in each lane's language. It is no-JS by default; search is a later island.

**First two sites.**
- **CLI Builder**, `/products/cli-builder/docs/`. Pages:
  - "Why a JSON-shaped CLI";
  - getting started in each of its lanes;
  - the spec format reference, from `code/specs/cli-builder-spec.md` and the v1.1 spec;
  - help, errors and "did you mean";
  - testing a CLI.
  - **"Used across the repository"**, generated: every program that depends on cli-builder (about 20) and the CLI spec JSON files (about 340, e.g. the Unix tools, grammar-tools and closurec's 100-flag CLI), each linked to its source.
- **Forme**, `/products/forme/docs/`. Pages:
  - what Forme is (FM00);
  - the stage DAG and capabilities (FM01–FM03);
  - style IR and interactivity IR (FM04–FM05);
  - AOT, CLI and deploy (FM06–FM08);
  - the authoring shell (FM09);
  - gates (Lighthouse, CSP, no-JS, reproducibility).
  - **"Built with Forme"**, generated: the landing page, blog, products site, these docs, and every `forme-*` package with its role.
  - A live build report.

**Mechanism (generic, reusable for any product).** A product's `.product` data gains an optional `docs` list. Each entry names a repository markdown file or a generated section. The site renders them through Forme's markdown parse stage with stable anchors and link rewriting, so repository-relative links resolve to GitHub. Adding a docs page means adding a list entry; there is no new template.

**Stress-test goals, recorded in the PR.**
- Build time and incremental reuse when one doc changes (the release-benchmark style).
- Page weight.
- Lighthouse on a sample of docs pages.
- No broken internal links: a link checker over the whole products site.
- Byte-identical rebuilds.

**Done when:**
- both docs sites render from the repository sources;
- the generated usage pages match the repository: the generator is tested against a fixture, and counts come from git;
- the link checker, Lighthouse, no-JS and reproducibility gates pass;
- any Forme bugs or gaps the stress test finds are filed as lessons and backlog rows, and fixed when they are small.

**PF-017: `/about/`, the maintainer's page.**

Status: done (#20893).

- Depends on: PF-010.
- What: a short personal landing page inside the site, owner-approved (2026-11-30). It tells how the project grew:
  - **Origin:** wanting to teach computer science and computer architecture from first principles (transistors → gates → CPUs → languages). This grew out of years of volunteer CS teaching.
  - **Then:** it became an experimental lab for ideas: product lines, agentic engineering, correctness and supply-chain work.
  - **Links:** the three doors and the playbook (PF-018).
- Done when:
  - the page is owner-reviewed before merge;
  - the privacy lint is clean, with no employment, immigration or contact details beyond what the owner supplies;
  - the §5.4 gates pass.

**PF-018: The agentic engineering playbook (`/factory/playbook/`).** This is the "how" behind S1, written so another team can adopt it. Its sections:

Status: page done (#20893). Open: the agent-platform independence section is not on the playbook page (it links to /factory/#platforms), and PF-018b and PF-018c are not done.

- specs first;
- one-file-per-entry sharding;
- worktree isolation and its costs (full checkouts of this repo take minutes, hence sparse worktrees);
- PR slicing (100–400 lines);
- fail-closed gates;
- mistakes → lessons → rules;
- security review before push;
- babysitting and auto-merge;
- loop state and backlogs;
- coordinator/worker model tiers;
- holding PRs when CI is saturated;
- what went wrong (B6, B15).

**Agent-platform independence.**
- **The claim:** the workflow is platform-agnostic. `AGENTS.md` defers to `CLAUDE.md`; rules live in the repository, not in a vendor's configuration.
- **Recorded evidence:**
  - Claude models across Sonnet 4.6 through Opus 5.5 (commit trailers);
  - OpenAI Codex: 8,872 merged PRs from `codex/*` head branches; 904 merged PRs titled `[codex] …` (GitHub search, 2026-12-01). An earlier figure of 68 counted only squash subjects and is superseded.
  - Claude Code: 2,200 merged PRs from `claude/*` head branches, plus Claude co-author trailers on thousands of commits.
- **Not yet recorded:** the owner reports also using Gemini and Muse, but commit metadata does not record them.
- **The fix:** PF-018b adds an `Agent:` commit trailer convention, so every platform is counted from now on.
- **Done when:**
  - every claim on the page carries a commit or command;
  - the platform table is generated from trailers and branch prefixes;
  - unrecorded platforms are labelled "reported, not yet recorded".

**PF-018c: Open-model trial.**
- What: run 5 backlog rows (spec, docs, small code) end to end with an open-weight model (e.g. DeepSeek or Qwen via a local or hosted endpoint), using only the repository's instructions.
- Measure:
  - PR merged yes/no;
  - CI attempts;
  - human interventions;
  - lessons created.
- Done when: results are published honestly on the playbook page, including failures.

**PF-059: Remove unpublishable benchmark content from the tree** (owner-directed, 2026-11-30).

Status: done (#20603); follow-up PF-059b done (#20823).

Scope:
- Humanity's Last Exam (HLE) item text and answers under `code/specs/data/{adj99-hle100-run,adj72/hle-*,adj88-hle-run10,adj100-defensible-hle-reruns,adj57}` and any HLE text in `e2-correctability`. HLE asks that its items not appear in training corpora, and a public repository is exactly that.
- Third-party content whose licence does not clearly permit redistribution: NEJM/PMC vignettes, and MedQA, SimpleQA and TruthfulQA items or outputs. Check each licence and remove anything unclear.

Method:
- Replace item text with the official item IDs.
- Keep our own measurements: aggregates, findings and code.
- Each findings document says the text was removed and how to re-fetch it by ID.

Gates:
- Extend PF-008's deny list to these dataset markers.
- Add a CI guard that fails if benchmark canary or item text reappears.
- Record a lesson.

**History caveat.** Removal from HEAD stops further distribution in the current tree, but the content remains in public git history. Rewriting `main`'s history is a separate owner decision, with a large blast radius: every open branch and worktree.

Done when:
- the guard is green;
- the findings still reproduce from IDs;
- no HLE or unlicensed item text is in the tree (grep-verified).

### W2. Product pages
These run in parallel, one PR per 2–3 products. Haiku drafts each page from the template and the audit notes; Sonnet verifies it.

**PF-020…PF-05x: one row per product, in this order:**
- build-tool, kiln, warrant, proof-kernel, capability-security, lang-platform, grammar-engine;
- lattice (re-homes the existing page and links to the playground), mosaic, trestle, engram, twig, forme;
- cli-builder, adjudication, nib, venture, closurec, wasm-runtime;
- conduit, vault-pm, tls-x509, database, mermaid, visicalc, cas, spice, neural, build-a-computer;
- the rest.

**Done when (every page):**
- all eight showcase fields are present;
- every path exists at HEAD;
- every command was run by the agent, with its exit code and an output excerpt in the PR description;
- status and badges are justified;
- the limitations entry is non-empty below `Live`;
- the §5.4 gates pass;
- Opus review signs off on accuracy.

### W3. Cheap completions and demos

| ID | Item | Depends on | Done when |
|---|---|---|---|
| PF-030 | Deploy `macsyma-browser-repl` Status: done (#20590). | — | `deploy-*.yml` cloned from Lattice; page 200; landing card; tests pass in CI |
| PF-031 | Deploy `visicalc-html` Status: done (#20599). | — | same |
| PF-032 | Deploy `unix-history-simulator` Status: done (#20594). | — | same |
| PF-033 | Link `mosaic-docs` and the Trestle web host from the landing page and product pages | PF-012 | links live; route gate updated |
| PF-034 | Warrant playground: `typescript/warrant-compiler` in the browser, with examples, claim results and counterexamples | PF-010 | zero network calls; strict CSP satisfied (script-src 'self'); tests cover 3 examples including a failing claim |
| PF-035 | CLI Builder playground: JSON spec → parse argv live, with help output | PF-010 | uses the real TypeScript cli-builder; 3 example specs |
| PF-036 | Grammar playground: pick a grammar → tokens and tree | PF-010 | uses the real grammar-tools; JSON, CSS, Lattice, ALGOL and Kiln grammars |
| PF-037 | Build-graph explorer: static SVG and HTML from a real `-emit-plan` JSON at a SHA, showing changed → affected → shards | PF-010 | reproducible from a committed plan and command; no JS required for the static view |
| PF-038 | Mosaic gallery: one component → generated React, SwiftUI, Compose, Qt and XAML source panes Status: done (#20592). | PF-010 | generated by the real emitters in CI; snapshot-tested |
| PF-039 | Twig playground spike: can twig-vm, or the TypeScript Twig interpreter, run in WASM cheaply? | — | a one-page go/no-go note; build only on "go" |

### W4. Flagship vertical slices

**PF-040: Kiln, "an undeclared read fails the build".**
- Run through the KILN backlog (N2 isolation, N3 `go/bitset`), coordinated with its loop. Add a strict mode in which a recorded read outside the declared inputs fails the action and names the path.
- Done when:
  - a fixture step reading `$HOME/.ssh/id_rsa` (fixture HOME) fails with that path on Linux CI;
  - the same step with the input declared passes;
  - a negative control proves the check is live (skip counts as fail);
  - the result is shown on the Kiln page.

**PF-041: Sandboxed install-script runner.**

Status: partly done (#20610), slice 1 of 2: the macOS Seatbelt profile and allowlist policy only.

- Built on `capability-os-sandbox` plus the VER08b observer. Linux first, then macOS Seatbelt.
- Done when:
  - a benign package exits 0;
  - a malicious `postinstall` exits non-zero within a fixed timeout, and its JSON report names the script, the operation class (`fs.read`, `net.connect`, `proc.exec`) and the exact path or host;
  - the environment is scrubbed, with passed-through variable names listed;
  - an unsandboxed negative control succeeds inside a throwaway HOME;
  - the run refuses to proceed if the primitive is unavailable;
  - no real credentials are touched.

**PF-042: CI supply-chain quick wins.**
- What: add `--ignore-scripts` where safe; add CodeQL for Rust; add an advisory scan (cargo-deny or OSV) as a non-blocking job first; pin first-party actions by SHA; generate an SBOM for one release.
- Done when: each change ships as its own PR with a lesson where something breaks, and the posture table on the nesting-dolls page is updated.

**PF-043: Warrant "write once", via the `warrant-adl` queue.**
- One algorithm → idiomatic Rust, Python, TypeScript and Go.
- Done when:
  - each output passes clippy, ruff, `tsc --strict` or `go vet`;
  - no runtime-helper imports are present;
  - the output is formatted the way that language's idioms expect;
  - all four replay the same corpus with equal digests;
  - a side-by-side page section exists.

**PF-044: Land G-M1 gate proofs on main.**
- Owned by the existing proof sessions. Then update the claims.
- Done when: `pif-check` accepts the gate chain on main with a real sign-off, and the logic-gates page moves to `Kernel-checked`.

**PF-045: First registry publish (ct-compare RC, tier Tested).**
- Owned by the existing "Tiered release standard" session and by the owner, who holds the hardware key.
- Done when: the package is on the registry with a provenance attestation that `gh attestation verify` passes, and the page shows `Live`.

**PF-046: NAND to Nib on our own 4-bit CPU.**
- Sliced per Appendix C.
- Done when: at minimum, a Nib program produces identical output on our gate-level CPU model and on the behavioural 4004 simulator, built only from our gate library. Fabrication steps follow.

### W5. Blog
**PF-060…PF-076:** one PR per §6 post.
- Depends on: PF-010 (product links) and the matching product page.
- Done when:
  - every number has a PR or command cited;
  - the vocabulary is used;
  - the privacy lint is clean;
  - Opus fact-check sign-off is given;
  - the post appears in RSS.

### Critical path
PF-001 → PF-002/003/008 → PF-010 → PF-012/013 → PF-015, with W2 and W3 starting in parallel once PF-010 lands. The W4 slices run independently through their owning backlogs.

---

## 8. Owner decisions needed

1. ~~**License** for the repo.~~ Decided 2026-12-01: MIT for all code; CC BY-SA 4.0 (or the existing licence) for books and other content. See `LICENSING.md`.
2. **OK** to run `gh repo edit`, to create the public `adhithyan15/adhithyan15` profile repo, and to pin repos.
   Status: metadata part done (PF-006, verified 2026-12-09). The profile repo and the pins are not done.
3. **Front-door strategy.** Recommended: redesign `/` with Learn kept as the third door. Alternative: a new `/portfolio/` route, leaving `/` learning-first.
4. **Where external profiles should point:** the front door or `/factory/`.
5. ~~**Name for the 4-bit CPU.**~~ Decided 2026-12-07: **Ingot-4**, licence **MIT** for all crates, chips and the Tiny Tapeout package (PF46 §16 Q1; ING00 §1 item 5), which replaces the earlier Apache-2.0 default. A trademark check on "Ingot" remains an owner action. Avoid "Intel 4004" as a product name; describing ISA compatibility is fine.
6. **Tiny Tapeout or another fabrication submission** later. This involves payment and submission, which only you can do.
7. **CI budget:** whether site PRs may push while CI is loaded. They are small, and the flagship slices are held in the queue.

---

## Appendix A. Evidence ledger (measured 2026-11-30 at `c4b6c10cded`)

| Fact | Value | How measured |
|---|---|---|
| Commits on main | 18,557 | `git rev-list --count HEAD` |
| Merged PRs | 18,547; 5,718 since 09-01; 1,694 since 11-01 | GitHub search API |
| Weekly merged PRs, last 12 weeks | 630, 483, 294, 417, 532, 358, 393, 414, 246, 391, 380, 534 | search API by week |
| Merged PRs by head-branch prefix | `codex/*` 8,872; `claude/*` 2,200; `feat/*` 4,130 | GitHub search `head:` qualifier, 2026-12-01 |
| Reverts since 09-01 | 0 commits with "revert" in the subject (a subject grep cannot see reverts that were done as forward fixes) | subject grep |
| Lessons | 2,392 shards, 0 problems; build-tool/BUILD-related: 212 | `lessons.py validate`, grep |
| BUILD / specs / lessons at month end | 03: 1,014/156/0 → 11: 6,191/2,577/2,394 | `git ls-tree` at month-end commits |
| PR CI p50/p90 minutes (with queue) | May 5/7 → Nov 25: 120/184 | Actions API, first-attempt successes |
| Build-tool graph | 6,160 packages; 6 changed → 84 affected | `build-tool -dry-run -diff-base HEAD~5` |
| Test counts | build-tool 963 and Kiln 1,739 test functions (grep); lean-kernel about 247 passing; pif-check diagnostic suite 11 passing; lang_matrix 589 listed; twig subset 9 passing; lang-runtime-core 187 and dynval-runtime 70 passing; capability-os-sandbox 26 passing | `go test` / `cargo test` / grep |
| Capability manifests | 4,032 | `git ls-files` |
| Warrant lanes | 572,109 cases × Python, TypeScript and Go, digest-equal; kit 461 cases | `VER-BACKLOG.d/portable-warrant.md` receipts |
| Releases | 186 Human Languages Books, 14 TaskApp; 0 registry publishes | `gh release list`, `git tag` |

## Appendix B. Preserved routes
See §5.1. The list is the gate input for PF-011.

## Appendix C. NAND → Nib → fabrication gap analysis

**Already true (verified 2026-11-30).**
- The Nib program `let c:u4 = a +% b` (5 + 7) compiles with `python/nib-compiler` to a 4004 binary.
- That binary runs on both `python/intel4004-simulator` and `python/intel4004-gatelevel`, and both end in identical register state.
- This needs Python 3.12 or later (PEP 695); the default `python3` on the machine is older, so record this as a quirk.
- Verilator is installed locally. Yosys, iverilog, nextpnr and icepack are not.

**Stage table.**

| Stage | State | Gap |
|---|---|---|
| Transistors / CMOS (`*/transistors`, spec 11) | Solid models | Not linked to gates or the netlist |
| Gates (`*/logic-gates`, 20+ lanes) | Mature | Functions only; they do not emit a netlist |
| Gate-level 4004 (`intel4004-gatelevel`: go, py, rust, ts, perl) | Mature, with Rust conformance tests | Simulation-only; no structural netlist |
| Behavioural simulator, encoder, assembler | Mature | None |
| Verilog/VHDL front ends | Good | None |
| `hdl-ir`, `hdl-elaboration` (py + rust v0.1) | Handles `assign` only | **No sequential logic, flip-flops or `always` blocks. This is the critical path.** |
| `hardware-vm` (event-driven) | v0.1 | A clocked multi-module design is not yet proven |
| `synthesis`, `gate-netlist-format`, `tech-mapping` | v0.1, combinational | No flip-flop inference; no HNL → structural Verilog writer |
| `standard-cell-library`, `sky130-pdk` | Teaching subset | Not the real `sky130_fd_sc_hd` |
| `fpga-bitstream` (iCE40) | Record stream | Not a real configuration-memory layout; it cannot program a board |
| `real-fpga-export` | HIR → Verilog plus a yosys/nextpnr driver | This is the practical route to an FPGA |
| `asic-floorplan/placement/routing`, `lef-def`, `gdsii-writer` | Educational | No DRC/LVS; real tape-out goes through Tiny Tapeout and OpenLane |
| Nib toolchain (`nib-*`, `ir-to-intel-4004-compiler`, assembler, packager) | Works | None, for a 4004-compatible ISA |

**PF-046 slices, in order.** The CPU is called "Ingot-4" (renamed from the working name "Nibble-4" on 2026-12-07; family spec ING00). Implementation is in Rust; the Python slices PF-046b/c are a frozen earlier lane (see PF46 section 15).

**PF-046a: CPU spec.**

Status: done (#20597).

- What: the name, the ISA subset (exactly the opcodes Nib emits, taken from the compiler output), a block diagram, and the memory/IO architecture sized for Tiny Tapeout pins. This architecture is a real decision, because ROM/RAM may have to live off-chip.
- Done when: the spec is reviewed and lists the opcodes used together with the golden programs.

**PF-046b: Flip-flop primitive.** This is on the critical path.

Status: done (#20606).

- What: a DFF (clk, d, reset) primitive in HIR/HNL, with a `hardware-vm` model.
- Done when: a 4-bit counter netlist simulates correctly and the JSON round-trips.

**PF-046c: Structural netlist builders.**

Status: done (#20607, #20609, #20613), slices 1 to 3 of 3.

- What: generate the ALU, registers, PC, stack and decoder from the existing gate recipes. One PR per one or two blocks.
- Done when: each block is exhaustively or randomly equivalent to its `intel4004-gatelevel` counterpart.

**PF-046d: Top-level netlist.**
- What: the complete CPU netlist built from the blocks.
- Done when: after reset, a hand-assembled ROM produces the same register/accumulator/PC trace as `intel4004-simulator`.

**PF-046e: Structural Verilog writer.**
- What: emit the netlist as structural Verilog.
- Done when: `verilator --lint-only` is clean, and a Verilator testbench reproduces the trace. Yosys `synth; stat` reports the gate count once it is installed.

**PF-046f: Lock-step harness.**
- What: Nib → HEX, then compare three runs: the behavioural simulator, `hardware-vm` running our netlist, and `intel4004-gatelevel`, with per-instruction traces.
- Done when: Fibonacci, 5 + 7 and a calculator kernel all agree. Fix mismatches in the netlist, never in the oracle.

**PF-046g: Product page, demo and post B16.**

**PF-046h: Real hardware (optional).**
- FPGA: yosys + nextpnr-ice40 with a `.pcf` file and a board.
- Silicon: a Tiny Tapeout submission (sky130 via OpenLane), with an open-source licence (MIT, per PF46 §16 Q1 and ING00 §1 item 5) and the shuttle's `info.yaml`.
- The owner creates the account, pays, accepts the terms and submits.
- A 4004-class design is plausibly 1–3k cells. Re-check the current tile limits before committing.

**Naming and IP.** Do not use "Intel 4004" or "MCS-4" as the product name. "Executes a 4004-compatible instruction subset" is a fair description. Consider a quick legal check before publishing.

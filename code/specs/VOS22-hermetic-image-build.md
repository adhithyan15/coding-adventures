# VOS22 -- Hermetic Image Build

**Status:** Draft. The rules below are specified from the VOS02 Appendix A
brief; the gate tool, the recorder and the sandbox probe do not exist yet
(VOS-035 builds them). The acceptance spike of section 9 is recorded with
its commands so it can be rerun.

**Layer:** Build integrity, below VOS02. It answers the question VOS02
section 7 and Appendix A left open: how an image is built such that the
record of the build is trustworthy — which inputs are removed rather than
denied one by one, what single command is sanctioned, and what the gate
checks before any `class image` profile and before VOS-026.

**Parent:** [VOS00](VOS00-verified-os-program.md) (the verified OS program).
[VOS02](VOS02-interface-contracts-and-profile-linking.md) Appendix A (the
durable brief: every finding below is cited `A(round-item)`).

**Builds on:** [VOS01](VOS01-component-contract-model.md) (component shape),
[VOS02](VOS02-interface-contracts-and-profile-linking.md) sections 7.2, 7.4
(static rules, branch protection), the [VER
backlog](VER-BACKLOG.md) (toolchain digest practice), and the repo's
`RUSTFLAGS`-visibility spike facts (section 2).

---

## 0. How to read this document

Marks are those of VOS01 section 0: **today** means it exists on this branch
in the spec or code cited; **NEW(row)** means a row of the [VOS
backlog](https://github.com/adhithyan15/coding-adventures/issues/23434) closes
it. A rule is stated once, with the finding that forced it, and every later
section refers to it by number (`P1` to `P5` for principles, `R1` to `R18`
for rules, `C1` to `C18` for negative controls).

Findings are cited `A(B1)`-style against VOS02 Appendix A: `A(R1-3)` are the
three review rounds, `A(M1-4)` and `A(L1-5)` the mechanism and linkage notes,
`A(Ga-d)` the spike facts of section 2. Nothing here re-argues Appendix A;
this document turns each finding into exactly one rule or control.

---

## 1. Purpose and non-purpose

VOS22 owns the recorded image build: the procedure that turns a snapshot
commit into an image whose every input is named in a record the gate
checked. It exists so that VOS-035 (the gate), any `class image` profile,
and VOS-026 (the image gate) have a build worth checking: without this
document the gate would check one build while release ships another
(A(R1-2)).

What this document does **not** do, so nobody expects it: it defines no
contract id shape, no evidence semantics for build records (records are
inputs to evidence, not evidence), no change to the VOS02 static rules
(section 7.2) beyond repeating their pristine-copy check (A(M3)), and no
sandbox mechanism of its own — it names the enforcement the runner must
provide and fails closed where the runner cannot prove it (A(L1)).

---

## 2. Ground truth: what the toolchain actually does

Four spike facts (Cargo 1.94 stable, VOS02 section 13.3) constrain every
rule below. They are quoted, not paraphrased, because the rules are
sized exactly to them.

* **A(Ga):** under resolver 1, `cargo tree -e normal,build` shows no
  `ghost` while `cargo build -v` compiles it (dev-dependency unification),
  so the tree can lie.
* **A(Gb):** a `RUSTFLAGS='--cfg feature="ghost"'` cfg is invisible to
  `cargo tree` and visible in `cargo build -v`.
* **A(Gc):** `--unit-graph` is nightly-only on stable, so it cannot be the
  source of truth.
* **A(Gd):** `cargo build -p a -p b` unifies features across the selected
  packages.

Consequences, each discharged by a named rule: resolved features are
compared per (package, host|target) unit from a resolver-2 root (R7,
A(R1-3)); what the compiler was asked is read from a structured recorder,
never from `cargo tree` text or the verbose log (R10, A(R1-8), A(R2-1));
the gate never trusts a cache (R11, A(R2-2)).

---

## 3. Principles

Five principles; every rule in section 5 cites the one it implements.

* **P1 — Remove ambient inputs, do not deny routes one by one.**
  `RUSTFLAGS`, `CARGO_*RUSTFLAGS`, `.cargo/config` rustflags, `build.rs`
  `cargo:rustc-cfg`, proc macros, `RUSTC_WRAPPER` and config
  `[source]`/`[patch]` never appear in resolved features (A(R1-1)). A
  denylist of bypass routes is always one rename behind the bypass; the
  build runs in a tree and an environment where the routes do not exist.
* **P2 — One sanctioned build command.** The gate checks one build and
  release ships it, or there is no gate (A(R1-2)). Every CI argv goes
  through the same validator; the record binds the argv, the record and
  the image digests together.
* **P3 — The generated root is the source of truth.** The build root is
  generated from tool policy (manifest, profiles, linker script, target
  list), never inherited from the repo (A(R2-4), A(R2-5), A(L3)). What the
  repo says is checked statically first; what the compiler sees comes
  only from the generated root.
* **P4 — Static phase first.** The gate rejects without compiling where
  rejection needs no compilation: manifest and file bans run before any
  `build.rs` or proc macro could execute (A(R2-3)).
* **P5 — Check what the compiler was asked.** Resolved intent (features,
  cfgs, flags, units) is read from a recorder the tool controls, keyed so
  that spoofing and ambiguity fail loudly (A(R2-1)).

---

## 4. The pipeline

Seven phases, in order. A phase that fails stops the build; no later
phase runs on a failed phase's output.

1. **Copy.** From `git archive` of the snapshot commit into a private
   tree (A(M4)). Symlinks and special files are rejected; excluded
   directories are named by the tool, not by the repo; the copy carries
   no `.cargo` above it. Dev-dependencies travel with the tree;
   `workspace = true` inheritance is resolved when the root is generated;
   nothing is vendored or pre-fetched and `Cargo.lock` must be complete.
2. **Static.** Manifest and file bans on the pristine copy: no `build.rs`
   file, no custom-build target, no `build =` key (A(M3), repeating the
   VOS02 section 7.2 rule on the copy where the compiler will run it).
3. **Generate.** The tool writes the build root: manifest with
   `resolver = "2"`, profiles from tool policy, the policy linker script
   and flags for bare-metal images (A(L3)), the target list, relative
   paths in all records (A(R2-4)).
4. **Harden.** The environment is reduced to an allowlist; any stray
   `CARGO_*`, `RUST*` or `CC*` variable refuses the run (A(R2-5)).
   `.json` target specs are rejected; the toolchain is an absolute path
   with a pinned digest; `RUSTC` is set to that path; the whole sysroot
   is pinned by digest (A(M2)). `RUSTC_WRAPPER` unset or absent is
   checked, not assumed.
5. **Build.** The single sanctioned command runs in a fresh target
   directory (A(R2-2)). Argv hygiene holds: argv array, never a shell;
   `--target=`/`--package=` forms; the triple checked against the target
   list; no `--workspace`, `--config`, `-Z`, `--features` or second
   `--package` (A(R1-7)).
6. **Record.** The recorder emits structured, length-prefixed records
   keyed by (manifest dir, crate name, `-C metadata`, host|target); a
   newline in `CARGO_PKG_*` cannot spoof a record and crate-name matching
   is never ambiguous (A(R2-1)). Probe invocations (`-vV`, `--print`)
   pass through and are never counted as units (A(M2)). Any `Fresh` unit
   fails the build (A(R2-2)). The recorder itself is built from the base
   branch or digest-pinned (A(L5)).
7. **Scan.** The image is scanned for `vos_ghost_`-prefixed symbols and
   `-any` names; a stripped image fails. A pass is a heuristic, never
   evidence of absence (A(L2)). The scan reads bytes; JSON (where JSON
   appears) is read with a real parser (A(L5)).

Reproducibility (A(L5)) is a property of every phase: fixed timestamps,
`SOURCE_DATE_EPOCH`, path remapping. The record binds argv, record and
image digests (P2); a missing or extra unit against the plan fails the
gate.

---

## 5. Rules

Each rule names its principle and its finding. `MUST` is gate-enforced;
`MUST NOT` is a refusal before the build runs.

* **R1 (P1, A(R1-1)).** The build environment MUST contain no
  `RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, `CARGO_TARGET_<T>_RUSTFLAGS`,
  `RUSTC_WRAPPER` or config `[source]`/`[patch]`. The gate refuses to run
  where any is set; it does not unset and continue.
* **R2 (P2, A(R1-2)).** Exactly one build command is sanctioned per
  image. CI argv goes through the same validator the gate uses; the
  validator binds the argv digest into the record.
* **R3 (P3, A(R1-3)).** The generated root fixes `resolver = "2"`, and
  resolved features are compared per (package, host|target) unit. A
  resolver-1 root is refused, not repaired.
* **R4 (P2, A(R1-7)).** Argv MUST be an array, never a shell string;
  target and package selection use `--target=`/`--package=` forms; the
  triple MUST be in the tool's target list. `--workspace`, `--config`,
  `-Z`, `--features` and a second `--package` are refused.
* **R5 (P5, A(R1-8)).** Resolved intent MUST NOT be read from `cargo
  tree` text or the verbose log. Dedupe markers and loose formats hide
  nodes; the recorder (section 4.6) is the only reader.
* **R6 (P5, A(R2-1)).** Records are structured and length-prefixed,
  keyed by (manifest dir, crate name, `-C metadata`, host|target).
* **R7 (P2, A(R2-2)).** The build runs in a fresh target directory, and
  any `Fresh` unit in the record fails the gate. A cached build is not a
  passing build.
* **R8 (P4, A(R2-3)).** The static phase runs before any compilation
  unit, so `build.rs` and proc macros never execute on a tree the gate
  will reject.
* **R9 (P1/P3, A(R2-4)).** The copy is a private tree with no `.cargo`
  above it; no config pins are read at all; machine paths never enter
  records (relative paths only); the flag allowlist is strict and closed.
* **R10 (P1, A(R2-5)).** The environment is an allowlist. Any stray
  `CARGO_*`, `RUST*` or `CC*` variable refuses the run. `.json` target
  specs are refused. The toolchain is an absolute path with a pinned
  digest; the root manifest, `Cargo.lock` and `[profile]` sections are
  generated from tool policy, never inherited.
* **R11 (P3, A(M1)).** Even the static graph queries (`cargo metadata`,
  `cargo tree`) run in the pristine copy, or manifests are read with the
  tool's own parser — never through the repo's `.cargo/config`,
  `rustc-wrapper` or `rust-toolchain.toml`.
* **R12 (P1, A(M2)).** `RUSTC` is set to the pinned absolute path;
  `PATH` is defined by the tool; the whole sysroot (including `rust-lld`)
  is pinned by digest. Probe invocations pass through the recorder and
  are never counted as units.
* **R13 (P4, A(M3)).** The pristine copy MUST contain no `build.rs`
  file, no custom-build target and no `build =` key. Presence refuses
  before generation.
* **R14 (P3, A(M4)).** The copy comes from `git archive` of the snapshot
  commit. Symlinks and special files are refused. `workspace = true`
  inheritance is resolved at generation. Nothing is vendored or
  pre-fetched; `Cargo.lock` MUST be complete.
* **R15 (P1, A(L1)).** The runner mechanism (network namespace,
  read-only mounts) is named in the tool policy, and the gate probes it:
  where the probe cannot prove enforcement, release builds fail closed.
  A stated-but-unproven sandbox gates nothing.
* **R16 (P3, A(L3)).** A bare-metal image gets its linker script and
  linker flags from tool policy in the generated root; the recorder
  checks `-C link-arg` against them.
* **R17 (P2, A(L4)).** An `unverified` branch-protection check fails
  closed for release, and the `gh api` token scope is stated in the tool
  policy. Unstated scope is refused scope.
* **R18 (P5, A(L5)).** Records, timestamps and digests are reproducible
  (fixed timestamps, `SOURCE_DATE_EPOCH`, path remapping); the recorder
  is built from the base branch or digest-pinned; `[package.metadata.vos]`
  staleness fails the static phase.

---

## 6. Negative controls

Each control is a build the gate MUST refuse (or, where marked, MUST
pass), with the record the refusal leaves. They are the executable half
of section 5; VOS-035 implements them as named fixtures.

| # | Build | Verdict | Rule |
|---|---|---|---|
| C1 | `RUSTFLAGS` (or `CARGO_BUILD_RUSTFLAGS` / `CARGO_TARGET_<T>_RUNNER` / `RUSTUP_TOOLCHAIN`) set | Refuse before copy | R1, R10 |
| C2 | A repo `.cargo/config` present | Pass (irrelevant: the pristine tree carries no `.cargo`) | R9 |
| C3 | Resolver 1 with a dev-dependency ghost | Pass (generated root is resolver 2; per-unit comparison holds) | R3 |
| C4 | `RUSTC_WRAPPER` set | Refuse | R1 |
| C5 | Argv with `--workspace`, `--config`, `-Z`, `--features`, or a second `--package` | Refuse at validation | R4 |
| C6 | A `Fresh` unit in the record | Fail the gate | R7 |
| C7 | A newline-in-`CARGO_PKG_*` record spoof | Record parses as one record; the spoof is inert | R6 |
| C8 | A `.json` target, or a triple outside the target list | Refuse | R4, R10 |
| C9 | A toolchain digest mismatch | Refuse before build | R10, R12 |
| C10 | A missing or extra unit against the plan | Fail the gate | P2 |
| C11 | Ghost or `-any` names in the image, or a stripped image | Fail the scan | Sec 4.7 |
| C12 | A probe invocation (`-vV`) counted as a unit | Recorder passes it through uncounted; a count fails the gate | R12 |
| C13 | A symlink or special file in the copy | Refuse at copy | R14 |
| C14 | `build.rs` present on the pristine copy | Refuse at static phase, before any compilation | R8, R13 |
| C15 | Unresolvable `workspace = true` inheritance, or an incomplete `Cargo.lock` | Refuse at generation | R14 |
| C16 | Sandbox probe unprovable on the runner | Fail closed for release | R15 |
| C17 | Linker script or flags missing for a bare-metal image | Refuse at generation | R16 |
| C18 | `unverified` branch protection, or unstated token scope | Fail closed for release | R17 |

C2 and C3 pass deliberately: they prove the pipeline ignores what it
must ignore (ambient config) and repairs what it must repair (resolver).
A control that newly passes or fails without its row changing is a gate
bug, reported like any divergence.

---

## 7. Handoff to the gates

VOS22 stops at the record: what VOS-035 checks, what a `class image`
profile ships, and what VOS-026 gates. The handoff is three digests —
argv, record, image — bound together (P2, R2), plus the tool-policy
version that generated the root. X2 claims bind the object from the
section 9 spike build, not a gated image; binding that object to a gated
image is VOS-D078, not this document.

Stale references fail the static phase (A(L5)): `[package.metadata.vos]`
entries that name no section here, and section references to withdrawn
rows (VOS-D022, F6), are refused, not warned.

---

## 8. Acceptance spike: one recorded RV32 object

The spike proves the pipeline's shape end to end on a single crate before
any gate implements it. It is recorded, not committed: rerun the commands
below to reproduce it. Toolchain on the spike host: `rustc 1.99.1`,
`cargo 1.99.1`, target `riscv32imac-unknown-none-elf` installed by
`rustup target add` (the hermetic toolchain pin of R10 replaces this
ambient install; VOS-D046 owns that replacement).

Commands (from `code/packages/rust`, fresh target directory):

```
CARGO_TARGET_DIR=/tmp/vos22-spike-target cargo build \
  -p vos-sched-fp-bitmap --target riscv32imac-unknown-none-elf --verbose
```

Observed 2026-12-30 (commit `fe8cd58`; record `spike-01`):

* Two units compile: `vos-sched-contract` then `vos-sched-fp-bitmap`
  (the contract dependency is a unit like any other; per-unit comparison
  (R3) covers it).
* The verbose log shows every compiler input the rules care about:
  crate name, edition, `--check-cfg cfg(feature, values("ghost"))`
  (the ghost feature surface is visible here, invisible to `cargo
  tree`), `-C metadata`, `--target`, `-L dependency` with absolute
  `/tmp` paths (machine paths in records: the R9 relative-paths rule
  exists because of lines like these), and `--extern` wiring.
* Artifacts and digests (sha256):
  * `libvos_sched_fp_bitmap-824bdf64a1b80cde.rlib` —
    `9e86212a…9ccea6` (full: `9e86212afcbe1de9391a14fec84237c03c0d7ca46389d33533b08cb0bae6597c`)
  * `libvos_sched_contract-803d9c5964764cea.rlib` —
    `92e98ae4…4ca2f8` (full: `92e98ae46fca524ddf612ab7623b1de1b1c1f8c9f4ece8eb3b6030f4ca2f8f2f`)
* Rlib inventory anomaly, recorded for VOS-029: the bitmap rlib carries
  `lib.rmeta` only — no object members. A generic-free crate still
  needs a use-site (or a `staticlib`/`cdylib` crate type) to force
  codegen units for `dispatch`/`insert`/`remove`; X3's binding step must
  state which artifact form it consumes. This does not fail the spike
  (the units compiled and the record is complete), but 029 MUST NOT
  assume `.rlib` means "object code inside".

The spike exercises C6 negatively by construction (fresh target
directory: no `Fresh` unit can appear) and C12 by inspection (no probe
invocations in the log). The remaining controls are VOS-035 fixtures.

---

## 9. Open rows

* **VOS-035 (the gate)** implements sections 4-6, including the C1-C18
  fixtures. NEW(VOS-035) closes the implementation; this document is its
  contract.
* **VOS-D046 (hermetic toolchain)** replaces the ambient `rustup`
  install with the pinned toolchain of R10/R12. Until it lands, every
  spike build repeats the install line above and records the versions.
* **VOS-D078 (object-to-image binding)** binds the section 8 object to
  a gated image for X2. X2 claims bind the spike object, not a gated
  image (section 7).
* **VOS-029a (first X3)** consumes the spike object for `fp-bitmap`
  dispatch/insert/remove, and must state the artifact form after the
  rmeta-only observation above.
* **VOS-026 (image gate)** and any `class image` profile are refused
  until VOS-035 passes: no image is built under this document's rules
  before the gate exists.



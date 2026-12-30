# VOS22 -- Hermetic Image Build

**Status:** Specified by this document (backlog VOS-036). No image has been
built under it yet: until a `vos-link build` implementation passes the
negative controls of section 13, no VOS profile may be `class image`, and
`check-profile` keeps rejecting the class (VOS02 section 7.1, control S9).

**Layer:** Child of the umbrella. It makes buildable the `image`-class
profile VOS02 defines: how an image is built so that SH16 (no `-any` crate,
no `ghost` or other evidence feature, no ghost code) can be checked on what
was actually compiled, not on what the manifests promise.

**Parent:** [VOS00](VOS00-verified-os-program.md) (the verified OS program),
[VOS02](VOS02-interface-contracts-and-profile-linking.md) (the requirement,
the checks that are cheap and sound now, and Appendix A — every build-gate
finding of the security review, none dropped by the split; this document is
the brief's other half).

**Builds on:** [VOS04](VOS04-component-catalogue.md) (the `vos-link` row: the
recorder wrapper, `vos-link build` and the image-build gate land in that
crate as VOS-035), [VOS01](VOS01-component-contract-model.md) (the lock the
rows of section 12 join).

---

## 0. How to read this document

VOS02 states the requirement (SH16) and the checks that are sound on source
and manifests today. This document specifies the **mechanism** those checks
cannot supply: a hermetic, recorded build whose outputs — the record, the
image, the toolchain digests — the gate checks instead of trusting the
repository tree. Sections 2 to 11 specify the mechanism as obligations on the
builder; section 12 defines the lock rows VOS02 defers to here; section 13
turns the review's control list into normative must-fail gates, each with the
setup that exercises it. Section 14 says what this document does not do, and
where VOS-035 takes over.

Conventions: **must** is a gate obligation (a violation refuses the build);
**never** states an invariant the mechanism preserves. `vos-link build` is
the one sanctioned build command (VOS-035 implements it); "the recorder" is
the wrapper that supervises the compiler invocations and writes the record.

## 1. The two named builds

An `image`-class profile has **two named builds** (VOS02 section 6.5):

- the `evidence` build, on the host, with `ghost` on — it produces the
  evidence the contract checks consume;
- the `image` build, for the target, with no features — it produces the
  artifact that ships.

Both builds go through the same mechanism and the same gate. The gate checks
each build against its own expectation (the `evidence` build **must** contain
the evidence features; the `image` build **must not**), so a mix-up of the
two is a gate failure, not a silent substitution. The record names the build
(`evidence` or `image`); a record without a build name is refused.

## 2. The pristine tree

The build never runs on the repository tree. It runs on a **pristine copy**
with no ambient inputs (review round 1, finding 1; round 2, R2-4):

- the copy comes from `git archive` of the snapshot commit — never from the
  working tree, so uncommitted files cannot reach the compiler;
- symlinks and special files are rejected at copy time: a copy containing
  either fails before anything executes;
- excluded directories are named by policy (target directories, editor
  detritus), not discovered by walking;
- no `.cargo` directory may exist at or above the copy: Cargo discovers
  `.cargo/config` from the current directory, not the package directory, so
  the copy lives in a private tree with nothing above it but policy-owned
  directories;
- dev-dependencies, `workspace = true` inheritance and offline `Cargo.lock`
  resolution are settled when the copy is made (section 3), not deferred to
  whatever Cargo finds at build time.

Even the static graph queries (`cargo metadata`, `cargo tree`) run on the
pristine copy — or read the manifests with the tool's own parser — because
phase-1 queries on the repo tree already probe `rustc` through the repo's
`.cargo/config` and `rust-toolchain.toml` (round 3, M1).

## 3. The generated build root

The pristine copy is not built as-is. The builder generates a **build root**
from tool policy (round 2, R2-5; round 3, M4):

- the root manifest and `[profile]` sections are generated, never inherited:
  the repo's root `Cargo.toml`, `Cargo.lock` and `[profile]` are inputs to
  review, not to the build;
- the generated root fixes `resolver = "2"`: under resolver 1,
  `cargo tree -e normal,build` hides dev-dependency unification while the
  build compiles it, so the tree can lie (spike fact (a); round 1,
  finding 3);
- `workspace = true` inheritance is resolved during generation, so every
  value the compiler sees is written out in the root;
- `Cargo.lock` must be complete (offline resolution): nothing is vendored
  or pre-fetched at build time, and a lock that cannot resolve offline
  refuses the build;
- no `[patch]`, no `package =`, no config pins of any kind appear in the
  generated root;
- for a bare-metal image the root supplies the policy linker script and the
  linker flags from tool policy; the recorder checks `-C link-arg` against
  them (round 3, L3).

## 4. The toolchain is pinned, then set

A pinned toolchain that Cargo does not run is theater (round 3, M2):

- the toolchain is named by absolute path **and** pinned by digest of the
  binaries (not merely the version string: `rustup` shims report a version
  while running whatever `RUSTUP_TOOLCHAIN` selects);
- `RUSTC` is set to the pinned absolute path and `PATH` is defined by the
  allowlist (sections 5, 9), so the pinned `rustc` is the one Cargo runs;
- the whole sysroot is pinned by digest (`rust-lld` included);
- probe invocations (`-vV`, `--print` and their kin) pass through the
  recorder and are **not** counted as units: their handling is defined here
  so a novel probe cannot smuggle a unit past the count (section 8) nor be
  miscounted as one.

## 5. The environment allowlist

Denylists lose (round 2, R2-5 lists the routes a denylist missed:
`CARGO_BUILD_RUSTC*`, `CARGO_TARGET_<T>_LINKER` and `_RUNNER`,
`CARGO_PROFILE_*`, `CARGO_UNSTABLE_*`, `RUSTC_BOOTSTRAP`, `RUSTUP_TOOLCHAIN`,
`RUST_TARGET_PATH`, `.json` target specs). The mechanism keeps an
**allowlist**, not a denylist:

- the build refuses to run with any stray `CARGO_*`, `RUST*` or `CC*`
  variable set outside the allowlist (so `RUSTFLAGS`,
  `CARGO_BUILD_RUSTFLAGS`, `CARGO_TARGET_<T>_RUNNER` and `RUSTUP_TOOLCHAIN`
  set anywhere are a refusal, not a warning);
- `RUSTFLAGS='--cfg feature="ghost"'` is invisible to `cargo tree` and
  visible in `cargo build -v` (spike fact (b)): the gate checks what the
  compiler was asked (section 8), never what the graph claims;
- `.json` target specs are rejected; the triple is checked against the
  target list (round 1, finding 7);
- `RUSTC_WRAPPER` set anywhere is a refusal: wrappers reintroduce every
  ambient input the tree removal took away;
- a repo `.cargo/config` **passes**: it is irrelevant to the pristine tree,
  and failing on it would confuse the repository's own tooling with the
  image's hermeticity.

## 6. argv discipline

The gate once checked one build while release shipped another (round 1,
finding 2, the confused deputy). There is one sanctioned build command, and
a CI argv goes through the same validator:

- `vos-link` spawns every subprocess from an **argv array, never a shell**;
  `TRIPLE` and package names reach the command line only in `--target=` /
  `--package=` form, so no word-splitting or glob can smuggle a flag;
- the triple is checked against the target list; the flags go through a
  **strict flag allowlist** (round 2, R2-4: the CI argv that had none is the
  reason this list exists);
- an argv with `--workspace`, `--config`, `-Z`, `--features`, a second
  `--package`, or anything outside the allowlist is refused before anything
  executes;
- the gate binds the argv, the record and the image digests together: a
  record whose argv digest does not match the invocation that produced it
  is refused (section 12).

## 7. The static phase runs first

The gate once ran `build.rs` and proc macros before rejecting them (round 2,
R2-3). Nothing executes until the static phase passes:

- the file bans (VOS02 section 7.2) and the manifest bans run first: no
  `build.rs` file, no custom-build target, no `build = false` beside a
  `build.rs` (`build.rs` is auto-detected without a `build =` key — round 3,
  M3), no proc-macro crate anywhere the build can reach;
- the central evidence-feature list is checked against the manifests before
  the compiler starts: `ghost` in a crate's `default` features, or enabled
  through a third crate, fails here (VOS02 controls S4, S1);
- VOS22 repeats the static checks on the pristine copy (the copy step could
  in principle admit what the repo tree bans; M3).

Only a tree that passes the static phase is built. A static failure names
the file and the rule; it never names a compiler version.

## 8. The recorder

`--unit-graph` is nightly-only on stable, so it cannot be the source of
truth (spike fact (c)); `cargo build -p a -p b` unifies features across the
selected packages (spike fact (d)); and `cargo tree` output needs dedupe
markers and delimiter-safe formats to be parseable at all (round 1,
finding 8). So the mechanism does not parse text: the recorder supervises
every compiler invocation and writes **structured, length-prefixed records**
keyed by (manifest directory, crate name, `-C metadata`, host|target), so a
newline smuggled in through `CARGO_PKG_*` cannot spoof a unit and crate-name
matching is never ambiguous (round 2, R2-1):

- records are compared per (package, host|target) unit against the
  expectation: resolver-1's dev-dependency unification is caught here
  because the generated root is resolver 2 and the comparison is per unit,
  not per graph (round 1, finding 3);
- a cached build prints `Fresh` and skips the log: the build runs in a
  **fresh target directory**, and any `Fresh` unit fails the build (round 2,
  R2-2 — a stale cache fails open, so the cache is not trusted);
- machine paths never enter the records: paths are relative, and records
  carrying absolute machine paths are refused (round 2, R2-4);
- JSON is read with a real parser (round 3, L5).

## 9. The sandbox is enforced, then probed

A stated sandbox is not an enforced one (round 3, L1). The mechanism names
its runner (network namespace, read-only mounts — the exact mechanism is tool
policy, recorded in the lock), and the gate **probes** it: a build whose
probe shows the sandbox absent fails closed for release. The probe is part
of the record, not folklore around it.

## 10. The checks on what was compiled

With the record in hand, the gate checks the requirement against the units
the compiler actually saw:

- the **unit check**: every unit's features against the central
  evidence-feature list, per build name — the `evidence` build must carry
  the evidence features, the `image` build must carry none (R6, SH16);
- the **image scan**: the finished artifact is scanned for ghost and `-any`
  names, and a stripped image is refused. The scan keeps its heuristic from
  SH17's `vos_ghost_` prefix and never treats a pass as evidence of absence
  (round 3, L2);
- **reproducibility**: `image-sha256` must be reproducible — fixed
  timestamps, `SOURCE_DATE_EPOCH`, path remapping — so two builds of the
  same record compare equal (round 3, L5);
- **relative records**: the lock pins relative paths only; an absolute path
  anywhere in the record or the lock refuses the build.

## 11. CI runs the same validator

The CI argv is not a second implementation: it goes through the same
validator as a local invocation (round 1, finding 2), with two release-only
additions (round 3, L4):

- an `unverified` branch-protection check fails closed for release;
- the `gh api` token scope the gate needs is stated here (read-only on the
  repository whose tree is built; nothing else).

The recorder itself is built from the base branch or digest-pinned: a
recorder that cannot state its own provenance cannot vouch for anyone else's
(round 3, L5).

## 12. The lock rows VOS22 defines

VOS02 section 6.3 carries the lock rows VOS02 itself needs. The rows for the
image build are defined here (VOS02 section 7.5):

- the **record digest**: the SHA-256 of the recorder's structured record for
  the build (section 8), which binds the argv digest (section 6);
- the **image digest**: the SHA-256 of the finished artifact (`image-sha256`,
  reproducible per section 10);
- the **toolchain digest**: the digests of the compiler binaries, the sysroot
  and `rust-lld` that section 4 pins.

A lock that carries an absolute machine path, a config pin, or a record
whose argv digest does not match the invocation refuses the build before any
check runs.

## 13. Negative controls (normative)

Each row is a gate obligation: the setup **must** fail, for the reason
stated. A control that passes is a bug in the gate, not leniency. (Moved out
of VOS02 section 7.5; every review finding above appears here exactly once.)

| # | Setup | Must |
|---|---|---|
| C1 | `RUSTFLAGS` or `CARGO_BUILD_RUSTFLAGS` set | refuse (env allowlist) |
| C2 | `CARGO_TARGET_<T>_RUNNER` or `RUSTUP_TOOLCHAIN` set | refuse (env allowlist) |
| C3 | a repo `.cargo/config` | **pass** (irrelevant to the pristine tree) |
| C4 | resolver 1 with a dev-dependency ghost | pass the graph, fail the per-unit record (generated root is resolver 2) |
| C5 | `RUSTC_WRAPPER` set | refuse |
| C6 | argv with `--workspace`, `--config`, `-Z`, `--features`, a second `--package`, or a non-allowlisted flag | refuse before anything executes |
| C7 | a `Fresh` unit in the record | refuse (stale cache fails open) |
| C8 | a newline-in-`CARGO_PKG_*` record spoof | no new unit (length-prefixed records) |
| C9 | a `.json` target, or a triple not in the target list | refuse |
| C10 | a toolchain digest mismatch | refuse (the pinned `rustc` is not the one that ran) |
| C11 | a missing or extra unit against the expectation | refuse |
| C12 | ghost or `-any` names in the image, or a stripped image | refuse the image (scan heuristic; never evidence of absence) |
| C13 | a probe invocation (`-vV`, `--print`) | pass through, not counted as a unit |
| C14 | a symlink or special file in the copy | refuse before anything executes |
| C15 | `ghost` enabled through a third crate (VOS02 S1) | static phase fails |
| C16 | `ghost` in a crate's `default` features (VOS02 S4) | static phase fails |
| C17 | an undeclared `build.rs` (no `build =` key) or a proc-macro crate (VOS02 S7) | static phase fails |
| C18 | `class image` in `profile.vos` before an implementation passes this section | `check-profile` rejects the class (VOS02 S9) |

## 14. What this document does not do

- It specifies no profile semantics: what `class image` *means* for a
  program stays in VOS02. It specifies no evidence semantics: what the
  `evidence` build's features prove stays in the contract documents.
- A passing scan is not evidence of absence (L2): the scan is a tripwire
  for the known encodings, and each new encoding gets a control row here.
- The recorder wrapper, `vos-link build` and the gate's command surface are
  VOS-035 (VOS-035 implements whatever this document specifies). The
  `class image` profiles and VOS-026 come after both.
- Stale `[package.metadata.vos]` keys and old section references fail the
  build the way any other unexpected manifest content does: the generated
  root contains exactly what tool policy says, nothing inherited (L5).





Both builds go through the same mechanism and the same gate. The gate checks
each build against its own expectation (the `evidence` build **must** contain
the evidence features; the `image` build **must not**), so a mix-up of the
two is a gate failure, not a silent substitution. The record names the build
(`evidence` or `image`); a record without a build name is refused.

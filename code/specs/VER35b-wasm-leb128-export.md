# VER35b — Pure codec crate export

**Parent:** [VER35](VER35-capability-safe-release-pilot.md) §5;
[work item #21172](https://github.com/adhithyan15/coding-adventures/issues/21172).

## 1. Library and validation tooling

Keep all source in the monorepo. The crates.io export is the pure codec
library, not its host validation applications. `required_capabilities.json`
continues to declare no host capabilities. Do not add runtime dependencies,
native build hooks, features or broader capabilities to make validation tools
available to installed consumers.

Keep the runtime/Warrant harness source and dev dependencies in the monorepo
for the existing BUILD invocations. Select an explicit Cargo `package.include`
list that excludes `tests/**`, `BUILD*` and other host validation programs.
With pinned Cargo 1.100.0, normalization removes explicit test targets whose
source files are excluded. A real isolated fixture established this behavior;
the pilot archive must be inspected too. Cargo's removal of unversioned
path-only dev dependencies alone is insufficient: it otherwise leaves shipped
test targets that cannot compile outside the monorepo.

The normalized manifest is the installed Cargo authority. `Cargo.toml.orig`
retains the monorepo manifest as data; its target declarations must not be
treated as installed targets or used in place of normalized metadata.

## 2. Selected files and metadata

The explicit include list selects:

- `Cargo.toml` and `src/lib.rs`;
- `README.md`, `CHANGELOG.md`, `LICENSE`, `ASSURANCE.md`;
- `required_capabilities.json`, `effect_certificate.json`;
- `assurance-profile.json`, `assurance_report.json`, `evidence.bindings`;
- `evidence/test-manifest.json`, `evidence/proof-manifest.json`.

Cargo also emits its normalized `Cargo.toml`, `Cargo.toml.orig`, `Cargo.lock`
and `.cargo_vcs_info.json`. No unknown executable target, build script,
dependency, archive entry or configuration is admitted implicitly. The only
installed target is `lib`, named `wasm_leb128`, at `src/lib.rs`; its inline unit
tests and doc tests remain self-contained pure-code tests. The monorepo's
external validation tools later test the installed public API.

Add `license = "MIT"` and the actual monorepo repository URL to the package
metadata. Ship `LICENSE` byte-identical to the repository license. Preserve
name, version, edition and public API. Version advancement/publication is a
separate approval step, not part of this export correction.

An include glob naming a missing file does not make Cargo fail. Generate
`ASSURANCE.md` through the existing VER31 renderer from the reproduced report
and current bucket policy, without inventing a passing gate record. Preserve
the report-only verdict, tested behavior rungs and unresolved assumptions.
Check deterministic regeneration in every package BUILD profile. An archive
without the file may be inspected diagnostically, but cannot be qualified.
Its presence does not satisfy independent capability qualification or owner
authorization. Not-live proofs limit stronger behavior claims; unverified
static attestations remain explicit rather than becoming capability proof.

## 3. Qualification boundaries

First inspect a locally packaged pilot archive: the normalized manifest must
have `build = false`, one library and no tests/bins/examples/benches, runtime
or build dependencies. Inspect the complete member list, not only source
discovery in the monorepo. Verify that original/normalized metadata have the
intended relationship and that license/source bytes match the expected tree.

Compile and run the archive's self-contained unit/doc tests offline from a
fresh private diagnostic checkout with a separate target directory and trusted
toolchain configuration. Do not follow archive paths or links during staging;
strict archive validation must precede any production materialization. The
trusted external runtime/Warrant tools still run from the monorepo. A local
smoke run of known source is not independent artifact/source certification.

Subsequent qualification under #21161 must check canonical member paths and
types, one expected archive root, duplicate and link refusal, size/count and
aggregate decompression bounds, exact source/declaration/evidence identity,
normalized metadata/target closure, immutable source revision, and the
installed public API under required confinement/observation. Harden or extend
existing VER31 artifact readers where necessary; reusing a parser does not
prove these properties. Independently verified `ASSURANCE.md`, security review
and policy/evidence closure are mandatory before publication.

This increment selects the export boundary and repairs metadata. It does not
change publication workflows, generate approval, qualify unknown targets or
close #21172's remaining installed-artifact validation work by itself.

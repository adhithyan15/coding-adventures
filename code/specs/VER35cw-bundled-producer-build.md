# VER35cw — Build sealed producer sources without inheriting native evidence

#21351 follows VER35ct/cu/cv under #21331/#21346/#21161/#21158. Author the
fixed three-file source root: main.rs, statements.rs, manifest.json. Main is a
new versioned copy of the frozen legacy producer with a statement module/output
hook, not an edit of legacy ver35_definition_driver.rs. Main stays64KiB, module
16KiB, aggregate80KiB; canonical manifest exactly follows VER35ct and contains
only identities of these public repository sources. No SDK/private evidence.

The module implements VER35cs's typed exhaustive statement/rvalue/intrinsic,
owner/block/local/count/budget/context production. Import the parent trusted
types/helpers; expose only its projection to the parent. Add Statements output,
SHA256 source-map configuration and two closed native aliases:
statement-categories-fixture over /input/mir-fixture.rs and
statement-categories-installed over /input/codec/src/lib.rs, crate wasm_leb128,
JSON diagnostics, output /out/mir-statements.json. These are compiled hooks;
owning runtime controls/independent packet/installed admission follow separately.
Do not claim statement production passed because this build compiles.

Add separate application-only functions in ver35_bundled_driver_build:
build_bundled_definition_driver and build_bundled_definition_coverage_driver.
Only trusted toolchain, metadata/support pins, external source_bundle_sha256
and optional Docker enter. No CLI/path/source/native/report/command/profile
override. Each owns fresh fixed source snapshot and metadata/support admission
before tools. Re-admit canonical source bytes/pin at the build boundary; source
bytes are retained for staging, never reopened after tooling begins.

Reuse existing offline linker/toolchain/image assembler with unchanged384file/
1GiB build budgets, LLVM alias/script and all pinned compiler metadata/support.
Stage all retained source members and canonical manifest at exact closed image
roles input/producer-src/{main.rs,statements.rs,manifest.json}. Reject collisions,
missing LLVM target and byte/file budget overflow before tools. No new executor,
store, dynamic source discovery, build script or dependency resolver.

Two new standard compiler cases: trusted-bundled-definition-build and
trusted-bundled-definition-coverage-build, source /input/producer-src/main.rs,
outputs /out/bundled-definition-driver and /out/bundled-definition-driver.coverage.
Use the existing trusted compiler/linker/sysroot/extern/panic-unwind/opt0 recipe,
new crate ver35_bundled_definition_driver and rustc_hir extern. Production strips
symbols; instrumented preserves them and requests instrument-coverage. Fixed
RUSTC_BOOTSTRAP/LD_LIBRARY_PATH build environment and original nonroot/offline/
read-only/noexec/output budgets/lifecycle remain. New cases cannot enter old
capture selectors. Preserve all90 old standard and112capture vectors exactly;
keep old DRIVER_BUILDS and every old profile/source/cap unchanged.

New build schemas ver35-bundled-definition-driver-build-v1 and
ver35-bundled-definition-coverage-build-v1; kinds bundled-typed-local-definition-
extractor and instrumented-bundled-local-definition-extractor. Retain exact
source-bundle description, metadata/support/tool/LLVM identities, fresh runtime
case/argv/streams and passive proper x86_64 ELF projection. Status0/empty stdout/
stderr required. Old native-role admission must refuse new schemas rather than
mistaking manifest identity for the old single-source hash. Receipt/origin/source
binding/effects/eligibility remain unknown/unauthenticated/unevaluated.
Instrumented profile explicitly not-measured/coverage-mapping-not-inspected and
distinct-production-profile. Two builds share source set, never native coverage.

Tests: exact retained source/manifest/member/tool reservation and frozen
replacement after source admission; before-tools source/pin/metadata/support
refusals; collisions/missing roles/LLVM/budgets; two exact profiles/cases/argv/
streams/proper ELF and original lifecycle, no public overrides; old90/112vectors
and62633legacy bytes unchanged. Actual isolated production and instrumented
builds must both pass, emit distinct proper natives, match source/member and
metadata/support/tool context and independently confirm all owned resource IDs
absent. No new native output or package is executed in this build-only slice.
High meaningful tests/full VER35/registry/Ruff/pinned-rustfmt/docs/lessons and
independent exact-head read-only security review before warehouse push.

Later owning fixed statement controls, installed composition, multi-source
native coverage/mapping and source/type/place/operand/implicit/SDK/effect/origin
closure remain blockers. Preserve old metrics as historical; no registry/key/
account operation, F13 availability or release qualification.

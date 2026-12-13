# VER35bq — Isolated LLVM version and library context

#21292 continues VER35bp. Before processing opaque native profiles, add an
application-owned `probe_llvm_versions(toolchain, llvm_pins, llvm_root, docker)`
with keyword arguments. Admit the three LLVM roles using the explicit snapshot
adapter. No source, profile, native artifact, command, flag or snapshot/report
override is accepted. The source/input bytes of existing producer modes and
all62existing scripts/arguments/framing/classification/results stay unchanged.

Reuse the existing compiler session, adding only the two fixed cases
llvm-profdata-version and llvm-cov-version. They invoke respectively
/opt/coverage/bin/llvm-profdata --version and /opt/coverage/bin/llvm-cov --version,
with command-local existing LD_LIBRARY_PATH selecting the admitted compiler
libraries. These are runtime tools, never Rust compiler invocations; reject
them from `_rustc_argv` and from definition-coverage capture. Use standard
bounded framing, zero stderr/artifact and exact status0/version stdout:

    LLVM (http://llvm.org/):
      LLVM version 23.1.5-rust-1.100.0-stable
      Optimized build.

Require a final LF and no extra text. A mismatched banner is a refusal requiring
investigation, not substring success. The pinned LLVM CommandLine.cpp version
printer defines this shape; the actual distribution must still pass it.

The private stage helper owns the newly admitted frozen snapshot. Obtain the
compiler bundle using the existing trusted-driver-build admission to enforce
its exact Rust commit and existing bounded snapshot limits. Require the LLVM
shared-library role to equal the actual staged compiler LLVM payload and its
identity before any guest runs; use that single library copy. Add only the two
retained tool executables at their fixed image paths. Final image must still
fit the stricter ordinary256-file/768MiB limits, reserving the tool bytes before
snapshotting. No compiler development metadata/support or auxiliary directory
glob is introduced. No extra mount, environment fallback or native host run.

One immutable image runs the two cases in separate unchanged nonroot/read-only/
offline/tmpfs contexts, with original proxy removal, budgets, deadlines and
nonce/image identity teardown. Missing/mismatched LLVM context, role collision,
budget exhaustion, incorrect version/exit/output or unconfirmed cleanup refuse
with fixed public errors. Keep actual raw output private. Descriptions report
only finite pinned-byte library correspondence and observed expected version
banners; no authenticated origins, profile processing/measurement, production
artifact coverage, semantic completeness or capability/release eligibility.

Controls: owned admission before tools, exact library payload/identity, count/
byte reservations and final bounds, collision/missing resources, command-local
library path, fixed version/negative outputs and lifecycle failures/cleanup.
Use inert unit fixtures, meaningful coverage, full VER35/registry/Ruff/docs/
lessons/changelog checks, actual isolated two-frame probe and independent
exact-head read-only security review before push. Later LLVM merge/export
remains separately specified. F13 unavailable; no package source execution,
registry, hardware-key/account operation or package qualification.

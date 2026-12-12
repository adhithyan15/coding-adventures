# Fixed offline compiler-driver build

ver35_driver_build.py builds only the reviewed candidate-free probe source
ver35_fixed_driver.rs in the existing isolated Rust/GNU-BFD compiler root.
It exports actual native bytes and passively checks their ELF shape. It does
not execute that output, load its metadata on the host or analyze a package.

    python3 -I /trusted/main/code/scripts/ver35_driver_build.py \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_FIXED_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_driver_build.py

Expected source identity comes from external trusted policy. There is no source
override path, candidate context or caller compiler-flag argument. Validate
metadata pins, separate support pins and the fixed source through safe bounded reads before compiler/
linker tools. Reserve and retain their immutable bytes through staging, so a
later path replacement cannot substitute source or metadata after checks.

Only this trusted driver-build profile uses384files/1GiB instead of the existing
256files/768MiB compiler profiles; per-file256MiB stays unchanged. The profile
checks observed compiler release/host/commit context, selected linker resources,
assembly collisions and final totals. Native output has the existing larger
12MiB transport/8MiB decoded limit; all earlier frame policies remain intact.
Docker runs nonroot/offline/read-only/capability-free with no host mounts and
bounded noexec output. Owned image/container teardown must be confirmed.

The fixed command pairs the full driver metadata beside its already selected
dylib through two fixed exact-path extern options, and explicitly searches the
fixed runtime/metadata directories, with
prefer-dynamic, opt0/debug0/sysroot and GNU-BFD flags. This trusted tool alone
uses panic=unwind to match the compiler library runtime; every previous profile
keeps panic=abort. A command-
local RUSTC_BOOTSTRAP=1 permits only this fixed trusted rustc_private source to
compile. It is not set on the shell or another case and must not enter future
candidate analysis. The separately pinned20-file conservative support profile
adds trusted prebuilt proc-macro dependency libraries and rlibs for compiler
metadata resolution; it is explicit build TCB, not candidate permission. The
metadata-only attempt refused missing dependencies and a split metadata stub;
the original234-file profile is unchanged. No Cargo, new source proc macro,
arbitrary plugin, component installer or published-program execution occurs.

The native LLVM lookup uses one fixed INPUT linker-script alias referring only
to the already selected runtime file. Its bytes/count are reserved before
tools, its target must exist in the staged tool bundle and its identity is
recorded. This avoids duplicating208MB or following a host path/symlink; the
alias and native search directory belong only to the trusted driver build.

The built probe ignores process arguments. A later separately reviewed isolated
run may stage its sole fixed input and observe after_analysis's bounded local
definition count. That is not a production structured extractor, semantic
schema, complete callable inventory or effect proof. Even the probe is not run
in this build slice. Source/compiler authenticity, source-to-binary correctness
and complete native runtime closure remain separate TCB/evidence work.

The diagnostic carries source/metadata/tool/image/invocation/output identities
and raw native bytes. Source correspondence is not-established, build receipt
not-authenticated, capability verdict/eligibility not-evaluated. Full structured
analysis/unknown refusal, generated interfaces, declared/static/observed
agreement, Warrant/evidence/policy binding and artifact-bound owner approval
remain required. F13 unavailable; no registry, key or account operation.
See VER35ac and #21233.

# Admitted installed codec compilation

ver35_installed_compile.py checks the expected package/version/source revision,
inspects one bounded archive snapshot, admits raw Git objects and verifies the
closed source/export profile before any compiler/Docker activity. Only the
wasm-leb128 profile is supported. Expected source identity comes from trusted
caller context, not the archive's self-description.

It stages the original immutable inspected member bytes under fixed image
paths, with no host archive extraction or later path re-open. Dirty candidate
checkout files and package-manager configuration are not compilation inputs.
Toolchain selection reserves the installed input byte/file budgets before
snapshotting tools; fixed selftest sources do not enter this root.

    python3 -I /trusted/main/code/scripts/ver35_installed_compile.py \
      --package code/packages/rust/wasm-leb128 --version 0.2.0 \
      --source-revision EXPECTED_COMMIT --git-dir /trusted/candidate/.git \
      --artifact /trusted/download/wasm-leb128-0.2.0.crate \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu
    python3 -m unittest discover -s code/scripts/tests -p test_ver35_installed_compile.py

The only new invocation directly compiles /input/codec/src/lib.rs as crate
wasm_leb128 into /out/codec.rlib with the pinned sysroot and fixed compiler
settings. It runs inside the offline, read-only, nonroot, capability-free
compiler root with bounded noexec output and verified scoped teardown.
No Cargo, registry, arbitrary flags/commands, native linking or execution of
produced code occurs. The public fixed compiler selftest remains candidate-free.

The diagnostic records input archive/source/declaration/member identities,
tool snapshots, image, fixed invocation and raw compiled output. It requires
source/export correspondence, exit0, empty diagnostics and nonempty ar output.
An archive magic check does not interpret or qualify its contents. The compiler
and exporter share the unprivileged identity, so their output remains untrusted:
build receipt is not authenticated and eligibility is not evaluated.

Tool/runtime authenticity, independent output inspection/reproduction, installed
native validation, syscall semantics, static/generated-interface/evidence/
policy/owner binding remain required. F13 stays unavailable. The live local
demonstration uses only the already inspected known archive; detailed evidence
stays local. No host compilation/packaging bypass, registry upload or key/account
operation is added. See VER35o and #21213.

VER35ap adds a private, exact-boolean core_alloc selector to the admission
assembler for future closed construction applications. True fixes both the
fourteen-source reader and seventeen-member core/alloc export checker. The
public legacy compiler/capture APIs retain the original profile; there is no
CLI override or automatic fallback. Invalid selector types refuse before any
archive or Git operation. This admission step still returns inspected archive
members, not the separate original-source mapping or a generation verdict.

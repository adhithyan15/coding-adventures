# Admitted installed core/alloc source-map snapshot

ver35_installed_source_map.py fixes core/alloc source/export admission before
any compiler work. It inspects one bounded archive, admits the expected Git
source objects and checks the exact14-source/17-member profile. Expected
release context comes from the trusted caller. It does not authenticate
evidence files or independently establish canonical capability generation.

    python3 -I /trusted/main/code/scripts/ver35_installed_source_map.py \
      --package code/packages/rust/wasm-leb128 --version 0.2.0 \
      --source-revision EXPECTED_COMMITTED_SOURCE \
      --artifact /trusted/exports/wasm-leb128-0.2.0.crate \
      --git-dir /trusted/main/.git \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_DRIVER_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_installed_source_map.py

Fourteen native inventory/MIR/source-map fixture frames must pass first. Then
the application re-admits the exact native artifact, all three retained driver
identities and its ELF projection. One new separately isolated installed root
receives those bytes and all original immutable archive members through the
existing installed/runtime assembler. Full tool snapshots must match the
passed fixed-source runtime. No archive/checkout paths are reopened later.

The only native mode is source-installed, fixing wasm_leb128 and the reviewed
codec root/module paths with actual SHA256 configuration. The pure receiver
independently compares the installed packet's raw and normalized identities
against the exact admitted src/lib.rs/src/capabilities.rs bytes. Legacy
installed compile/inventory/MIR APIs keep their original source profile.
No source/profile/flag/algorithm/backend override is exposed. Source code is
compiled/analyzed inside the existing offline/nonroot/read-only/no-host-mount
root; it never executes. Input/frame/resource bounds and verified teardown
remain unchanged.

Fifteen total frames include the fourteen premises and one installed snapshot.
Detailed records remain local and include artifact/source/declaration/member/
native/tool/image/invocation/script/stream identities. SourceMap correspondence
remains matched-data-only under explicit tool assumptions; producer/build
receipt is unauthenticated, capability/eligibility not-evaluated and semantic
completeness not-established. A snapshot does not audit all loader/binary/
future reads or prove module/import/alias/cfg/dependency/dispatch/implicit
effects, native coverage, compiled output or owner approval. Generated
interface/generation checks remain separate. F13 stays unavailable. See
[VER35as](../specs/VER35as-installed-source-map.md) and #21261/#21256/#21161.

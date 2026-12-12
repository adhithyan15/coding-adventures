# Confined native parser-loader fixtures

`ver35_loader_probe.py` passes all seventeen existing native inventory/MIR/
source/extern premises, re-admits the tested driver against four nested
identities and ELF, then runs seven fixed source contexts. No caller source,
command, profile or allowlist is exposed. Earlier native modes stay unchanged.

    python3 -I /trusted/main/code/scripts/ver35_loader_probe.py \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_DRIVER_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_loader_probe.py

The native loader preloads only the two fixed staged source paths as bounded
original UTF-8 text, retaining raw SHA256 before compiler normalization. Parser
text requests are served from those retained strings only. Existence is closed-
map membership, cwd is fixed /, and every binary read or other text read refuses
without filesystem access. Exact OS-string names are compared without path
canonicalization or real-loader fallback. Trusted preloading is a separate
fixed-path application action; parser requests cannot widen that source map.

A synchronized1024-event journal retains only fixed operation/target/result
categories, known served-source identities and an explicit exhausted-prefix
flag. Later requests cannot grow the journal or become success evidence.
Canonical bounded output is retained after ordinary compiler success or
refusal. Poisoned state, invalid/oversized preload, serialization/write trouble
or missing analysis on success yields fixed native11 without a journal.

The fixed cases cover normal module/known include!, existing unadmitted text
include!, unadmitted include_bytes!, admitted include_str!, actual repeated
include! request exhaustion, unrelated type mismatch and oversized preload.
Pinned Rust uses binary loading for both include_str! and include_bytes!.
Detailed compiler diagnostics cannot substitute for the intended denied
operation/target in an independently decoded source-bound journal. Type failure
with no denied requests is distinct from a loader-denial control.

Each root uses the existing offline/nonroot/read-only/no-host-mount/noexec-
output lifecycle, fixed input/frame/timeout budgets, complete tool agreement
and scoped cleanup. The synthetic unadmitted file is actually present and
contains harmless valid Rust, so missing-file behavior cannot supply denial.
Package source never executes. Detailed raw frames and identities stay local.

These24 frames exercise a parser interface in the fixed fixture context.
They do not establish installed codec confinement, native branch coverage,
authenticated output or complete source/dependency/body/effect/owner binding.
Other compiler metadata/sysroot/native-library access is outside FileLoader.
All capability/eligibility and publication states remain unqualified; F13
stays unavailable, with no registry/key action. See
[VER35bd](../specs/VER35bd-confined-native-loader-fixtures.md) and #21274.

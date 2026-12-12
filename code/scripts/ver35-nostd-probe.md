# Isolated core/alloc construction controls

ver35_nostd_probe.py first admits the expected committed core/alloc source and
the exact seventeen-member archive. It fixes the fourteen-source profile,
including canonical-module bytes and Rust minimum1.85 metadata; callers cannot
select extra files, another profile or private probe source. Correspondence
does not authenticate the evidence files or establish canonical generation.

    python3 -I /trusted/main/code/scripts/ver35_nostd_probe.py \
      --package code/packages/rust/wasm-leb128 --version 0.2.0 \
      --source-revision EXPECTED_COMMITTED_SOURCE \
      --artifact /trusted/exports/wasm-leb128-0.2.0.crate \
      --git-dir /trusted/main/.git \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_nostd_probe.py

Six independent ordinary compiler roots use the existing fixed invocation,
input reservations and verified cleanup. The original source compiles first;
a fixed private generated-type reference must also compile. Removing the one
fixed module binding must fail with an actual top-level E0433. Separate
appended std::fs, empty unsafe and allow(unsafe_code) probes must fail with
their specific structured compiler error codes. No probe code executes or accesses the
named synthetic path. Every non-library member retains its original bytes.
The exact source transformations and scripts are recorded with their own
source identities, separate from the original archive/member identities.

All six fixed invocations request pinned JSON diagnostics. For each negative
root, a bounded independent receiver requires its actual error identity and a
direct, primary, unexpanded span in the exact library file, wholly inside that
root's trusted injected suffix. Offsets refer to original UTF-8 bytes, including
BOM/CRLF when present. Original errors outside the appended missing-module
probe cannot supply its match. Diagnostic prose, snippets, notes, warnings and
child codes cannot supply refusal identities; no text-marker fallback exists.
The coordinator rechecks retained stderr encoding/length/hash before binding
the match to the exact transformed source. Unexpected primary errors refuse.

The output schema is `ver35-no-std-construction-diagnostic-v2`; each negative
root includes a `structured_refusal` metadata description with its source and
stderr identities and matched byte range. Positive roots have no refusal
description. Historical v1 text-marker records cannot be upgraded by relabeling.

All roots are offline, nonroot and read-only with no host mounts, a256-file/
768MiB immutable tool/input budget, bounded noexec output and ordinary bounded
frames. Full tool snapshots must agree across roots. Unrelated errors,
crashes, unexpected output/artifacts and uncertain cleanup refuse the run.
Neither cap-lints nor a new unsafe allowance is used. Detailed diagnostics
remain local, including exact images, invocations, streams and tool identities.

These are finite construction controls under the pinned invocation, not a
compiler source-map/import/dependency closure proof. A no_std attribute does
not prevent explicit std reintroduction; forbid does not authenticate arbitrary
compiler flags, dependencies or tools. The generated witness alone does not
grant or enforce host permissions. Allocator/sink effects, complete static
analysis, runtime coverage, evidence/policy/owner binding and native producer
coverage remain separate requirements under #21256/#21161/#21184. Every output
keeps capability/eligibility not-evaluated, semantic completeness
not-established and build receipt not-authenticated. F13 stays unavailable.
See [VER35ao](../specs/VER35ao-no-std-construction-probe.md) and
[VER35ap](../specs/VER35ap-core-alloc-source-profile.md).
Structured hardening: [VER35aw](../specs/VER35aw-structured-probe-diagnostics.md),
[VER35ax](../specs/VER35ax-structured-construction-controls.md) and #21267.

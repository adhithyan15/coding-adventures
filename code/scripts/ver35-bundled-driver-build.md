# Sealed modular producer builds retain separate source-set identities

`ver35_bundled_driver_build.build_bundled_definition_driver` and
`build_bundled_definition_coverage_driver` accept only trusted compiler/pins,
an external `source_bundle_sha256` and optional Docker. Each owns fresh fixed
source/metadata/support admission before tools. There is no CLI or caller
source/path/native/report/profile/command override.

The fixed source root holds separately versioned `main.rs`, `statements.rs`
and canonical `manifest.json`. Main copies the frozen legacy producer with
closed statement output hooks; the helper exhaustively matches pinned typed
statements/rvalues/intrinsics and retains all effect-detail unknowns. Existing
single-file source,64KiB profile, three build roles,90standard/112capture vectors
and old evidence remain unchanged. New source-set identity is a manifest pin,
not the old single-source hash or inherited native coverage.

Retained sources/manifest stage only at closed `input/producer-src` roles with
all admitted metadata/support and the existing LLVM link contract. Reuse the
offline nonroot/read-only/no-network image/linker/tool assembler and unchanged
384file/1GiB budgets; refuse collisions/missing LLVM/overflow. Production and
instrumented cases have separate schemas/kinds/outputs, the same complete
source-set context, and cannot enter old capture selectors. Instrumented
compilation requests line coverage and preserves symbols; measurement remains
not-measured and mapping not-inspected.

Both native outputs are independently bounded, status/stream/role/argv/tool
checked and passively projected as proper x86_64 ELF. Build outputs are never
executed here. Old native-role admission refuses bundled records. Runtime
metadata cannot replace fixed states; the assembler retains an independent
copy of its expected tool catalog before accepting the result.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_bundled_driver_build.py

Tests cover retained byte staging after path replacement, exact reservations,
source/pin/metadata/support admission before tools, source-model re-admission,
role/collision/budget failures, independent runtime/native/stream/catalog drift,
closed modes and original lifecycle. Actual isolated production/instrumented
builds are a separate local check: compare complete source/tool/support contexts,
require distinct proper natives and confirm owned image/container absence.

Compiling statement hooks does not establish their actual query/body/count
correspondence. Owning fixed controls, pure packet re-admission, installed
composition and fresh multi-source native coverage follow separately. Source/
SDK/type/place/operand/implicit/effect/origin/eligibility closure remains open.
See [VER35cw](../specs/VER35cw-bundled-producer-build.md), #21351/#21331/#21346
and #21161/#21184. No package execution, release qualification, registry/key/
account operation or F13 availability follows.

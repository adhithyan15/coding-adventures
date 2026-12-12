# Explicit compiler build-support snapshot

The fixed private-API driver needs more than234 rmeta files: compiler dependency
resolution refused a missing derive_where dependency and a split driver
metadata stub. VER35ad adds a separate explicitly pinned support entry to the
same safe snapshot adapter. The original metadata profile is unchanged.

    python3 -I /trusted/main/code/scripts/ver35_compiler_metadata.py --support \
      --pins /trusted/policy/compiler-support-pins.json
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_compiler_support.py

Use the original pin field shape, with schema ver35-compiler-support-pins-v1,
the same exact release/commit/target context and metadata mapping all20 reviewed
support basenames to sha256/length. SUPPORT_FILENAMES is the fixed set from the
matching official component. It contains17 shared proc-macro dependency assets
and three rlibs; the driver dylib already in the compiler root is excluded.
Do not infer minimality, semantic closure or source authenticity from this set.

Pins are bounded32KiB, assets32MiB and total192MiB. The common validator rejects
unknown/duplicate fields, wrong context/sets, floats, invalid lengths and
declared overflows before payload reads. Safe no-follow descriptor snapshots
refuse links/hardlinks/special/observed changed files and require exact actual
hash/length. Frozen actual assets and a canonical path-free catalog retain
caller-pinned-prebuilt-compiler-support trust. Moving the root preserves catalog
identity; reported compiler/source binding remains not-established and
capability verdict/eligibility remain not-evaluated.

The adapter never loads or executes these opaque bytes. Driver build treats
them as explicit trusted code/metadata inputs inside its offline noexec-output
root; do not assume they cannot run. Reserve the complete set plus metadata and
source within the separate driver budget. Future candidate analysis must not
inherit this build root or its unstable-feature environment. No candidate
source proc macro, arbitrary plugin, host execution or component script.

Real local snapshots and the later isolated driver build remain unauthenticated
diagnostics. Full structured inventory/effects/interfaces/runtime/evidence/
Warrant/policy/source/artifact binding and owner approval are still required.
F13 unavailable. No registry/account/key operation. VER35ad, #21234.

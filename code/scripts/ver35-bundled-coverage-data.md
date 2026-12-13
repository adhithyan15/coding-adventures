# Reported coverage for two fixed producer source roles

`ver35_bundled_coverage_data.decode_bundled_summary` and
`decode_bundled_lines` are pure byte receivers. They re-admit the original
fixed producer-source manifest and member bytes against the caller's separate
expected digest, then accept only ordered `main.rs` and `statements.rs` LCOV
records under `/input/producer-src/`. No host service, native profile parser,
source discovery or execution authority exists.

The summary admits at most2KiB. Detail admits at most512KiB with at most4096
strictly ordered physical line indices per source and8192 total, canonical
unsigned counts and exact zero branch profile. Frozen results retain original
report/source bytes, normalized summary and immutable line-count tuples.
Detailed normalization removes only DA rows. A later isolated owning application
must compare those exact bytes with its separate summary export.

LLVM's function-group-summed LF/LH counts and unique merged-file DA coverage
have different units. Each remains separately named in descriptions; neither
is forced to equal the other. Function-group sums can overlap a physical line,
so their independent bound uses function groups times physical lines, also
limited by uint32 wire counts. Unique line indices remain physically bounded,
and execution counts are uint64. Aggregate ratios sum raw counts first.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_bundled_coverage_data.py

Accepted invented data remains **data-only**, without authenticated origin or
established native measurement, source/native binding, mapping completeness,
summary reconciliation, production coverage, SDK/compiler/branch/region
coverage, effect closure or eligibility. The legacy single-file summary and
both line profiles are unchanged. No physical line absent from DA is inferred
unreachable or safe. Fresh isolated multi-source LLVM processing and independent
mapping reconstruction follow separately; this receiver grants no release or
signing authority. See [VER35da](../specs/VER35da-bundled-coverage-data.md),
#21357 and #21303.

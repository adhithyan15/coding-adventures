# Closed two-source JSON/LCOV line-data correspondence

`decode_json_lcov_lines(json_payload, lcov_payload, *, manifest, source_members,
expected_sha256)` in `ver35_json_lcov_lines` requires both original byte reports
and the existing exact two-source bundle. It returns data, not a native tool,
source/executable/profile binding, authenticated receipt or release verdict.

The fixed profile admits exact LLVM JSON type/version3.1.0, one data section
with only files/totals, and exactly main.rs/statements.rs in bundle order. Every
file field is admitted; unknown fields and function records refuse. Branch,
expansion and MCDC record arrays must be empty lists. The future exporter must
explicitly omit functions through its fixed `--skip-functions` command; this
receiver does not drop function data from an incoming document.

All six summary categories are retained as frozen metrics. Count/covered and
optional notcovered use true bounded uint32 integers and exact complement/sum
checks. Percentages are bounded exact numeric data with zero/full/interior
endpoint guards; interior values remain reported without an invented binary
floating rounding equivalence. Decimal/bool/string counters do not coerce.
File function-group/line metrics agree with their source-role LCOV counters;
totals agree with per-file sums. Function-group sums stay distinct from unique
mapped rows. Regions/instantiations remain separate reported metrics.

Integer/bool-only segment subtrees are converted to compact **derived arrays**
for the unchanged bounded segment decoder. Those array identities are labeled
separately from the retained original JSON identity. All segment lines fit
their retained source's physical-line count; structural column bounds do not
prove source spans or macro mapping. Complete reconstructed ordered rows must
equal the original same-role LCOV rows. Saturated JSON counters refuse, while
the older full-uint64 LCOV profile remains unchanged.

Each original document is at most512KiB, at most1MiB combined. The existing
source/LCOV/JSON budgets remain unchanged. Aggregate segments are at most8192
before derived arrays; each file retains the4096 scan-span bound. Empty/unmapped
arrays cannot match the original LCOV profile's required nonempty file rows.
No host/native parser, service, backend, command or caller limit is acquired.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_json_lcov_lines.py

Controls include a complete two-source overlap positive, raw versus derived
identity, immutable data, independent valid metric/total/row disagreements,
closed schema/source/type/percentage/saturation checks, source admission before
JSON parsing and actual byte/aggregate/span/counter boundaries. The same tests
demonstrate that newly supplied valid source bytes/pins remain data, never an
authenticated native-source binding. See [VER35dv](../specs/VER35dv-json-lcov-line-data.md)
and #21401; isolated export/owning context remains #21400.

JSON and LCOV share LLVM CoverageMapping. Agreement establishes finite
common-producer data consistency. Raw mapping-universe completeness #21303,
physical reads, complete source/effects, capability honesty, authenticated origin,
production/SDK coverage, hardware approval and eligibility remain unresolved.
No executor/store/provider adoption, candidate execution, registry/key/account/
enrollment/F13 or package qualification operation follows.

The standalone local shelf explicitly composes all reviewed production and
fixture prerequisites before testing. CI-S16/#21985 controls use direct fixed
refusals, including independent later invalid premises, without replacing
source/report/segment functions or adding parser hooks. Runtime ambient-service
denial is not established by these unit tests. Production parsing is unchanged.
Segment lines are bounded against source physical line counts and columns by
the existing fixed coordinate cap; actual character/byte span correspondence
remains part of source binding. Local validation is not prerequisite main
availability; publish only after actual merges and fresh checks/review.

# VER35bu — Distinct function-group and unique-file line data

Pure data delivery #22004 preserves VER35bs strict same-count behavior and
adds no new production algorithm. The reviewed separately named entry is
`decode_llvm_file_lines(payload, *, source)`. Historical native measurements,
failed-run records and execution controllers are outside this standalone spec.

## Public reference semantics and fixed data entry

Pinned public LLVM revision0a5579eb649d3634a9c30ac873300cc2944fa070 has distinct
bases: CoverageReport aggregates FunctionCoverageSummary across instantiation
groups into FileCoverageSummary; CoverageExporterLcov's line records iterate
merged whole-file segments obtained through CoverageMapping::getCoverageForFile.
Their reported counts and hit sums are different units. Neither equality nor
an invented inequality between them proves correspondence or an omission.

Use exactly VER35bs's immutable byte/source/record/token/order/physical-line/
row/transport admission and independent normalized-summary decoder. Only the
cross-count requirement differs: preserve LF/LH function-group sums separately
from DA unique-file row/hit counts. Either may be larger or smaller; do not
rewrite one to match the other. The old entry keeps its equality refusals.
The legacy summary's LF<=physical-source cap remains a narrow restriction,
not a completeness proof or an invariant for every LLVM export.

## Explicit immutable metrics and limitations

The frozen result retains original report bytes, normalized typed summary and
ordered rows. Its fresh description names the fixed profile
llvm23-function-sum-and-file-lines-v1 and two separate objects:
`function_group_line_coverage` and `unique_file_line_coverage`, each with found,
hit and downward-rounded integer basis points. Nonempty admitted rows and
positive summary denominators prevent zero-denominator perfect scores.

Explicit mapping_completeness and summary_reconciliation stay not-established.
Preserve every inherited data-only/source-identity/privacy/unbound-production/
unauthenticated/unevaluated state. A caller inventing matching data cannot earn
native coverage, source/effect honesty, runtime authority or release eligibility.
Two formats sharing CoverageMapping do not independently certify its universe.

## Independent controls and composition

Keep overlap/nonoverlap/reversed-relative-count and differing-hit controls;
the strict entry must reject the same mismatch the separately named entry
admits as unqualified distinct metrics. Keep shared malformed record/source/
order/uint64/budget refusals and immutable/private results. Apply CI-S16's direct
fixtures, actual4096-row boundaries and honest outer-byte stage controls as
specified in VER35bs. Add no override, policy allowance or host parser.

The sole production dependency #22003 actually merged via PR#22016 at
b57a79238579e91c2473c3f3fc2d9c995d038410. Preflight the exact current-main
production/test dependency closure against the reviewed shelf, commit both
standalone contracts before code, retain parser/test/registry bytes and obtain
fresh exact-head checks/review before publishing the PR. Keep #21300/#21303 open
for native measurement and independent universe/source/tool/effect/origin work.
Archive and clean only the dedicated owned delivery checkout after actual
merge/gate verification; preserve any borrowed/shared checkout. No native/candidate execution, registry/key/
account/enrollment/F13 operation or package qualification.

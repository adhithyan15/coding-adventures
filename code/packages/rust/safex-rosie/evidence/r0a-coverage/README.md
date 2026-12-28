# Frozen R0a coverage evidence

`final-export-summary.json` and `final-report.txt` are actual LLVM 23.1.5 output
from the final native profiles and the two binaries named and hashed in
`manifest.json`. They were retained by a reporting-only rerun; no rebuild or
test execution occurred. Every original compiled source/binary hash was checked
before that rerun. The final profile hash is now retained as well.

The original scratch `export-summary.json` came from the earlier eight-test
run (337/356) and is not this final run. Previously the final export was used
in memory to construct `summary.json`, without retaining its raw output. This
clarification closes that artifact-binding gap. The newly retained raw final
export exactly agrees with every metric in the existing selected summary.

## Two different line metrics

| Counting convention | Covered | Counted | Percentage |
|---|---:|---:|---:|
| LLVM reported file summary | 348 | 356 | 97.75% |
| Union of rendered count-bearing source rows | 341 | 346 | 98.55% |

The file metric is not the count of unique physical source rows. The selected
export has 56 function instantiations in 28 matching first-source-region groups,
with two object versions per group. For this artifact, the sum of code-region
line sets within those groups reproduces LLVM's 348/356. Their source-line union
reproduces the annotated report's 341/346. Ten source lines belong to both a
parent function and its closure: 245, 249, 261, 271, 319, 409, 463, 483, 486 and
532. Seven are covered in both groups; three are uncovered in both. Thus the
group sum adds seven covered and ten total occurrences. These are exact
calculations for this export, not a general replacement for LLVM's algorithm.

The region, function and instantiation summaries remain 353/376, 25/28 and
40/56 respectively. No branch instrumentation was requested. Private test-only
fault logic is included; generated grammar modules, dependencies and separate
test-module files are excluded from these lib.rs measurements.

## Inputs and verification

- `lib-lines.txt.gz`: original final annotated source report, unchanged.
- `summary.json`: original selected LLVM summary, unchanged.
- `final-export-summary.json`: exact raw final summary export.
- `final-report.txt`: independent LLVM report command output.
- `final-source-regions.json.gz`: explicitly derived selection of the source
  file and its 56 function records from the final full export. Its envelope
  pins that full export's hash; it is not labeled raw tool output.
- `reconcile.py`: pure artifact calculation; the caller supplies decoded data.
- `reconciliation.json`: result of that calculation, including every overlap.
- `manifest.json`: commands, tool/profile/source/binary/output identities.

To verify the retained source-only records without running tests or a compiler,
an external development application can read the two gzip files, JSON-decode
the selection, and call `reconcile(selection, annotated_text)`. It must equal
`reconciliation.json`. The module itself acquires no files or process services.
The manifest's exact LLVM commands permit export/report verification while the
hash-bound native binaries/profile remain available in the original workspace.
The raw full export is retained there as
`/workspace/safex-work/rosie-syntax-coverage/final-export-full.json`, SHA256
`1237865fead9a1667c640c81cbed5e7725e803b15f776a6f1608a1e76f74094b`.

These finite coverage diagnostics do not establish official Rosie conformance,
branch coverage, a pure production-build percentage or general correctness.

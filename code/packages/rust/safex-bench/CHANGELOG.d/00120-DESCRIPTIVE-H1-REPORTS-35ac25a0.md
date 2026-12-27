# Descriptive H1 reports without a fixed ratio target

Use H1 schema 3 for new measurements and omit the fixed `bar` and `within_bar`
verdict. Preserve all raw engine timings, ratio medians, confidence intervals,
VM/scan/idle classifications and separate workload/corpus pools. Render new
reports without a fixed performance target; render historical schema 1/2 data
with its original verdict. Add a small report-compatibility test and preserve
the existing exact median assertions. Historical result artifacts are unchanged.

Validation on `0597583b008df0ffa829cf3b3058c1531d21a207`: both targeted
report/median tests executed and passed (one test each), package fmt passed,
and default-feature all-target Clippy passed with warnings denied. This is
focused verification of the reporting change, not a fresh full benchmark
qualification or new corpus measurement.

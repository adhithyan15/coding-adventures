# Descriptive H1 reports without a fixed ratio target

Use H1 schema 3 for new measurements and omit the fixed `bar` and `within_bar`
verdict. Preserve all raw engine timings, ratio medians, confidence intervals,
VM/scan/idle classifications and separate workload/corpus pools. Render new
reports without a fixed performance target; render historical schema 1/2 data
with its original verdict. Add a small report-compatibility test and preserve
the existing exact median assertions. Historical result artifacts are unchanged.

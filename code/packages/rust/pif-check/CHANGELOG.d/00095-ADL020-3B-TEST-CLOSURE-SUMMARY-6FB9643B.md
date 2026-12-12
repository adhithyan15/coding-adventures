# ADL-020.3b test-only closure summary

Adds a bounded internal `cfg(test)` projection with the exact closure cardinality and
zero-inclusive per-file counts by declaration kind, plus golden fixture controls. The summary
is not exposed through the CLI or report. No production closure traversal, resource policy, or
certificate behavior is added.

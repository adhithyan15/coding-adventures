# ADL-020.3b test-only graph phase

Adds the bounded, `cfg(test)` dependency graph walk used by the next closure-diagnostic
acceptance stage. The public `CheckError` enum gains `DependencyClosureRefused` as an error
category, but no production traversal, CLI/report field, provenance/family validation, or
certificate behavior is added.

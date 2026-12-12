# ftl-checkpoint-mixed-bank-selection (Go)

This package reads bank A and then bank B through the version-aware mixed bank reader. It selects the candidate with the newer unsigned authority generation using the shared summary chooser, while preserving exact first-reader and chooser errors. The returned candidate retains its typed checkpoint and predecessor evidence. Selection performs no media writes or erases; incomplete lead recovery belongs to a separate qualified path.

Run `sh BUILD` with Go 1.26.

# Add a bounded v2 subject-call adapter

Add `makeV2Subject` for an already-parsed binding, the exact loader-returned
corpus, a host description, and a pre-resolved export map. Raw op metadata is
retained in a private bounded snapshot so named widths, `fresh`, `inout`, and
other evaluator-ignored fields cannot disappear before call eligibility is
checked. The wrapper resolves exports by normalized `export=` name, snapshots
the required function references, copies each `Bytes` argument separately,
validates scalar representations and ranges, and counts actual calls.

The implementation remains below the S7b session/source-resolver/manifest
layer. It adds no corpus, runner CLI, source provenance, Warrant lane evidence,
or adopter credit. Package tests use the committed ct-compare corpus plus
temporary copies loaded by the real v2 loader for scalar result-boundary
checks.

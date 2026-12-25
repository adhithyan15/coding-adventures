## Unreleased

- Security (CWE-400, CWE-407, CWE-770): `replaceChildren` given nodes nested in
  each other walked each node once per incoming ancestor, and listed every
  planned `connected` call before checking the budget: 30 s and 2.8 GB to
  refuse one call. Each node is now visited once, and the plan is refused as
  soon as it passes `maxCallbacksPerOperation`.
- Fixed (CWE-675): such an element was sent `connected` once per incoming
  ancestor. It is now sent it once.
- Fixed: `maxDepth` is applied to the tree the move makes, so flattening a
  nested set of nodes is no longer refused for depth it does not have.
- `control.subtreeVisits()` counts the nodes a tree change walks.

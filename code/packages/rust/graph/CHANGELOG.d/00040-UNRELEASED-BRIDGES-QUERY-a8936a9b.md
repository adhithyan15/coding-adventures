## Unreleased — bridges query

- Added iterative `bridges` for both graph representations, returning canonical
  endpoint pairs for edges whose removal increases component count. Zero-weight
  edges are present and self-loops are never bridges.

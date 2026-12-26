## [Unreleased] - cheap inspection of substitutions

- `Substitution::resolve_ref` (walk without cloning) and `term_nodes` (size of
  the bound terms), for callers that budget a search.


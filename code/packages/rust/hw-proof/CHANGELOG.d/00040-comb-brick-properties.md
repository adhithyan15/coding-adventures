## Unreleased

### Changed
- **Every property of a comb brick is required (ING05 B5, #21581).** A comb brick claim now requires every `<P>/.../miter` and `<P>/.../exhaustive` row, so a
  second property of one module (`<P>/disjoint/miter`, ING05 B5) is inside `requires` and
  `claim-sha`.

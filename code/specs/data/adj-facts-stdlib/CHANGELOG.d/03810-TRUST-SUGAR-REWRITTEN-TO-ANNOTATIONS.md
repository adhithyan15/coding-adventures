- **`trust X` is now written `@trust(X)`** (ADJ-ANNOTATIONS stage 4), and
  `consensus` is renamed `secondary`, by `code/scripts/codemod_adj_trust.py`.
  Spelling only: no answer or binding changes, and the annotation value in
  output changes only where `consensus` became `secondary`. File headers that
  discuss the old wording are left as written.

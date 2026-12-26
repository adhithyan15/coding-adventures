- **Deleted the 19 libraries that cited only readingrockets.org** (#15199). The source blocks
  automated verification; the owner chose deletion over re-sourcing. They remain in git history.
  - All under `language/`: `compound-word-spelling-example`, `initial-sound`, `onset-rime`,
    `phoneme-addition`, `phoneme-blending`, `phoneme-deletion`, `phoneme-segmentation`,
    `phoneme-substitution`, `silent-e-word`, `suffix-meaning`, `syllable-blending`, `syllable-count`,
    `syllable-deletion`, `syllable-segmentation`, `syllable-substitution`, `syllable-type-alias`,
    `text-structure-type`, `vocabulary-in-context`, `word-families` (with its `rhymes_with` rule).
  - Also removed: their query files, end-to-end tests, README rows and 18 coverage-manifest
    objectives. Comments that name these files now say they have been deleted.
  - `word-families` also named superteacherworksheets.com for its `-ig`, `-ug` and `-og` rows, in
    header comments only; its `source` and `locator` fields cited Reading Rockets alone. It was
    deleted with the rest.

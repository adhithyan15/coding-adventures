### SPEC: CLI Builder language-neutral contract

- Added `code/specs/contracts/cli-builder/`: a Warrant contract for CLI Builder
  (loading spec text, parsing arguments, help) with typed closed
  errors, limits, examples and claims (file and directory values judged by an injected
  pathKind function, refused without one), and a README listing where the TypeScript
  package diverges, its VER00 gap analysis, a CWE matrix and open questions.
  No package source changed; the package does not conform yet.

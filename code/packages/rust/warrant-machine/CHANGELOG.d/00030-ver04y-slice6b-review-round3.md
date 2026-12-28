### Fixed (VER04y slice 6b, review round 3)

- The receipt path takes its digest and its claims from one function that reads the bytes.
- A backend mutant that the blaster refuses is described as not built; one that runs out of
  budget is W0813 and no longer silently replaced.
- An argument that is not Unicode is a usage error (exit 2), not a panic.

### Evidence actions: property, fuzz, bounds, and the Warrant names

- `tests/property.test.ts`: the 45 `claim` blocks of `lz77.warrant`, one test
  each at 1,000 generated cases, and properties that emulate CWE classes, on
  `typescript/pbt`.
- `tests/warrant_examples.test.ts`: the 99 `example` blocks, one test each.
  Both sets are **hand-written, not Warrant-derived**: the TypeScript Warrant
  compiler cannot read the file.
- `tests/fuzz.test.ts`: campaigns over `decompress`, `decode` and `compress`
  with `typescript/fuzz`, 20,000 mutations each from a committed corpus.
- `tests/bounds.test.ts`: counted work and allocations, with failing
  collaborators injected.
- `WEAKNESSES.md`: a status for each of the 29 registry classes.
- New dev dependencies `@coding-adventures/pbt` and `@coding-adventures/fuzz`,
  both in the repository; `BUILD` installs and builds them.

No source file changed.

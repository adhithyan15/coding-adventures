---
category: TypeScript / JavaScript
---

# A dist-only exports target breaks in-repo source consumers, and CI hides it when the package is built earlier in the same job

#23913 gave `directed-graph` an `exports` map whose `import` condition pointed at
`./dist/index.js`. In-repo consumers depend on it through `file:` and never build
`dist/`: tsx and Node with a loader hook take the `import` condition, so they
failed with `ERR_MODULE_NOT_FOUND` from a clean checkout. 102 consumer BUILDs
were red. The pull request was green, because the build tool ran
`directed-graph`'s own BUILD, which leaves `dist/` behind, in the same workspace
before them (#24070).

Node has no "use the source if `dist/` is missing" form: an `exports` array
falls through only on an invalid target, never on a missing file.

### What to do

- A library that in-repo consumers load from source does not send plain imports
  to `dist/`. Declare `main: src/index.ts` and no `exports`, as its siblings do.
- Treat running compiled code from a packed install as a repository-wide
  publishing problem, not something one package's manifest solves.
- Do not add a `prepare` or other install hook to build it. Spec 13 removes
  install hooks from our own packages, and some installs ignore scripts.
- Verify an entry-point change by running consumers' BUILD lines with every
  `dist/` of the changed package removed. A green CI run is not that evidence.
- Sample broadly: four red consumers were found first, out of 102.

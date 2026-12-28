## Unreleased

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

### Fixed

- `Hash#each` and Enumerable block methods over Hash yield `[key, value]` pairs when the block has arity 1, matching Ruby semantics (#18798).

- The Windows standalone build now installs `sir-runtime-core` and its
  exceptions and pairs prerequisites before the package install, matching the
  generic build's complete local prerequisite closure.
- Clean strict type-checks now install the Node declarations required while
  compiling the core runtime; extremal block-key comparisons narrow nullable
  SIR values without changing their runtime behavior.


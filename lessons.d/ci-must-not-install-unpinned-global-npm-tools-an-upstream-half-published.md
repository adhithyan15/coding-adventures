---
category: CI & GitHub Actions
---

# CI must not install unpinned global npm tools: an upstream half-published release breaks every job

On 2026-12-15 the "Install test runners" step in `ci.yml` ran
`npm install -g jest@29.7.0`. Pinning jest did not pin its dependency
tree, so npm resolved the newest `@babel/core` 7.x. At 15:11:16 UTC Babel
published `@babel/core@7.29.20`, which needs `@babel/helpers@^7.29.20`.
That version was not on the registry yet, so every job that installed
TypeScript runners failed with `ETARGET`. That hit #21530 and #21548 shard 1
and shard 2.

The global jest was also unused. The one package that runs jest,
`typescript/gradient-descent`, installs it from its own lockfile with
`npm ci`. The fix was to delete the global install.

What to do differently:

- Install CI tools from a lockfile (`npm ci` in a pinned tools directory),
  or not at all. A version pin on the top package does not pin its
  transitive dependencies.
- Before keeping a global tool in CI, check that some BUILD actually uses
  it (`git grep` over BUILD files and package.json scripts).
- An `ETARGET` on a version published minutes earlier is an upstream release
  in progress. Check `npm view <pkg> time` before suspecting the PR.

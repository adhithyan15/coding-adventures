## Unreleased — minimatch floor 11.0.10 (GHSA-3924-r96c-gp9w)

- **Security:** the `minimatch` override floor is raised from `^11.0.9` to
  `^11.0.10`, so no lockfile regeneration can resolve a release affected by
  GHSA-3924-r96c-gp9w (ReDoS). The override is repeated under
  `@electron/universal`, keeping `@electron/asar` and `dir-compare` on
  `^3.1.5`. Development dependency only.
- The lockfile also records the current `jsdom` range of a linked local
  package; no installed version changes.

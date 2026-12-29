# TypeScript HashSet release-candidate artifact

## Problem and boundary

The source `@coding-adventures/hash-set` manifest uses `file:../hash-map` so
`npm ci` can build against the local HashMap. The same string is unsuitable as
the runtime dependency of a separately installed tarball. The standalone
artifact audit at `warehouse/typescript-collection-publication-audit-main@aeb5cc0cdab42eec19d66e4843b70a606fc316c9`
observed an unmet dependency, `TS2307`, and `ERR_MODULE_NOT_FOUND`.

`npm pack` from the source package is **not** a release-candidate command.
Keep the source manifest and lockfile unchanged for the repository build. Add
`npm run pack:release-candidate -- --output-dir <directory>` to create a fresh,
non-overwriting staging directory. It copies the built `dist` tree and the
README/changelog, then writes a whitelisted manifest with only the package's
public metadata and `@coding-adventures/hash-map: ^0.3.0` as its sole runtime
dependency. Reject an unexpected source runtime dependency, a missing build,
symlinks or nonregular files in copied inputs, and any local `file:`, `link:`
or `workspace:` dependency in the staged manifest. The script never publishes,
tags, or changes the source manifest/lockfile. Pack the *staging directory* to
obtain the candidate tarball.

## Acceptance

- The source HashSet and HashMap `BUILD` scripts still pass using local files.
- Stage and pack from the exact reviewed source tree; verify tarball manifest,
  whitelisted contents, entry points, and absence of local dependency links.
- Serve the exact HashMap `0.3.0` tarball from a loopback mock npm registry,
  with its SHA-256 pinned in the receipt. An empty external consumer installs
  **only** the staged HashSet tarball against that registry, then passes
  `npm ls --all`, strict NodeNext compilation, and runtime checks for immutable
  HashSet and both mutable strategies. A missing-Map registry must fail.
- Unit tests cover staging success and negative controls. Run the existing
  package tests, repository boundary/corpus checks, and the actual full-diff
  gate-selection plan. These bounded checks do not establish registry scope
  ownership, public publication, hosted CI, or formal proof.

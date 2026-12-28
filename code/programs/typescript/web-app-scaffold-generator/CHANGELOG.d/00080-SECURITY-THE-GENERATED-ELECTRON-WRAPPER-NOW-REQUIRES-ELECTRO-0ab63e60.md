- Security: the generated Electron wrapper now requires `electron` `^43.10.1` and
  `electron-builder` `^26.15.3`, and overrides `tar`, `minimatch`, `semver` and
  `cross-spawn` to patched releases. A fresh lock of the generated manifest went
  from 3 high and 7 moderate `npm audit` findings to none, once
  `@electron/universal`'s pinned `minimatch` is overridden too
  (GHSA-c859-jr93-m5j4). The `minimatch` 11 floor is `^11.0.10`, past
  GHSA-3924-r96c-gp9w (11.0.6 through 11.0.9). That nested override keeps `@electron/asar` and
  `dir-compare` on `minimatch` 3, whose API they need. Wrappers generated
  earlier are not rewritten.

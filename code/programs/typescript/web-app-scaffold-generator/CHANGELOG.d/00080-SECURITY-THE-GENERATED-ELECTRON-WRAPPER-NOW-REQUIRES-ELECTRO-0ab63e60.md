- Security: the generated Electron wrapper now requires `electron` `^43.10.1` and
  `electron-builder` `^26.15.3`, and overrides `tar`, `minimatch`, `semver` and
  `cross-spawn` to patched releases. A fresh lock of the generated manifest went
  from 3 high and 7 moderate `npm audit` findings to none. Wrappers generated
  earlier are not rewritten.

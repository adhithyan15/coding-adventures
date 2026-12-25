### Fixed — electron-builder 26 clears the rest of the desktop lockfile advisories

- `build-electron.sh` pins `electron-builder` 26.15.3 instead of 25.1.8 (a
  major bump), which clears GHSA-7g7r-gx96-252g, GHSA-p2f4-r6v6-j797 and most
  of the old packaging tree.
- Three `overrides` patch what builder 26's ranges cannot reach: `tar` 8,
  `semver` 7.8.6 and `minimatch` 11.
- `electron-winstaller` enters the lock as a builder dependency and declares an
  install script. It is added to the reviewed list in `tests/npm_lockfiles.rs`;
  the build installs with `--ignore-scripts`, so the script never runs.

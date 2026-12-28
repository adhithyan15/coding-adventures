### Fixed — the desktop build tools move to electron-builder 26

- `build-electron.sh` pins `electron-builder` 26.15.3, up from 25.1.8, and
  writes four overrides: `tar` `>=8.0.0` (critical GHSA-23hp-3jrh-7fpw and the
  other node-tar advisories), `cross-spawn` `^7.1.2` (GHSA-ghv9-86vm-4v8m),
  `minimatch` `^11.0.9` (GHSA-g3hv-75wg-m249, GHSA-c859-jr93-m5j4) and
  `app-builder-lib`'s `semver` `^7.8.6` (GHSA-rfgr-cjwv-66j6). The major
  upgrade also clears GHSA-7g7r-gx96-252g (`app-builder-lib`) and
  GHSA-p2f4-r6v6-j797 (`builder-util-runtime`). `npm audit` on the emitted
  project goes from 14 findings (1 critical, 11 high, 2 moderate) to 0.
- The packaging config sets `publish: null`. electron-builder 26 otherwise
  guesses a publish provider from `GH_TOKEN` or `GITHUB_TOKEN` and crashes
  writing update metadata, even with `--publish never`.
- `electron-winstaller` joins the reviewed install-script packages. Installs
  run with `--ignore-scripts`, so its script does not run.
- `--package` deletes the environment variables that would make electron-builder
  run a local tool with no hash check, reuse another tool cache, or download its
  tools from somewhere else. The README now says where those tools come from and
  how they are verified.
- The lock test checks resolved floors for every `minimatch` copy and for
  `semver` 7, as well as `tar` and `cross-spawn`.

## [Unreleased]

### Security

- The TypeScript program template now asks for `electron-builder` `^26.15.3`
  instead of `^25.1.8`, and writes the same `overrides` as the Engram desktop
  app: `tar` `>=8.0.0` (GHSA-23hp-3jrh-7fpw, GHSA-34x7-hfp2-rc4v and related
  node-tar advisories), `cross-spawn` `^7.1.2` (GHSA-ghv9-86vm-4v8m),
  `minimatch` `^11.0.9` (GHSA-g3hv-75wg-m249, GHSA-c859-jr93-m5j4) and
  `app-builder-lib`'s `semver` `^7.8.6` (GHSA-rfgr-cjwv-66j6).
- The `minimatch` fix takes effect only with npm 11. npm 10 leaves
  `@electron/universal` on `minimatch` 9.0.9, so `npm audit` there still shows
  moderate findings. Generated projects do not require a npm version.
- Not fixed here: the template's `electron` `^34.3.0` still brings in two high
  findings (`electron` and `extract-zip`).

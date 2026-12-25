- **`package.json` / `package-lock.json`** — override `tar` to `>=8.0.0` (resolves
  8.0.4, was 7.5.22; GHSA-25mm) and `cross-spawn@>=7.0.0 <7.1.2` to `^7.1.2`
  (was 7.0.6; GHSA-ghv9), matching `journal-app` and `todo-app`. The lockfile
  also moves `unzipper` 0.12.3 to 0.12.5 (GHSA-2756-j7rr-9464) and `minimatch`
  11.0.9 to 11.0.11 (GHSA-3924-r96c-gp9w). `dependency-security.test.mjs`
  pins these floors. Five moderate `npm audit` findings remain (`semver` under
  `electron-builder`, GHSA-rfgr-cjwv-66j6).


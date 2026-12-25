### Fixed: the desktop lockfile resolves a patched `tar` 8.2.1

- **Security:** `scripts/build-electron.sh` overrides `tar` to `^8.2.1`, and
  `npm/electron/package-lock.json` resolves 8.2.1 (was 6.2.1). Every `tar`
  below 8 has advisories with no fix in its own major, so this crosses two
  majors on purpose, although the packaging tools ask for `^6`. Development
  dependency only. A new test in `tests/npm_lockfiles.rs` refuses any locked
  `tar` below 8.2.1 (CWE-1395).
- **Checked:** `build-electron.sh --package` built the Linux AppImage with the
  engine inside `app.asar`. `tar.x`, `tar.extract` with a `file`, and
  electron-builder's tar archive target work. That AppImage build does not
  itself call `tar`.
- **Known gap:** `tar` 8 dropped the file-less stream form of `extract`, which
  `node-gyp` 9.4.1 pipes a header download into. That path only runs to
  rebuild a native dependency, and this app has none. Revisit this override if
  `release-engram.yml` `build-desktop` fails in a `tar` call, or a native
  dependency is added.
- **Regenerating the lock:** `--update-lock` only takes releases at least seven
  days old, so it cannot resolve `tar` `^8.2.1` before 2027-01-01. This entry
  was relocked by hand, `tar` subtree only.

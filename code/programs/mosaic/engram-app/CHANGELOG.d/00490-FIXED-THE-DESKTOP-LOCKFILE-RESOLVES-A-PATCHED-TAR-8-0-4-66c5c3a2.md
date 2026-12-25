### Fixed — the desktop lockfile resolves a patched `tar` 8.0.4

- **Security:** `scripts/build-electron.sh` overrides `tar` to `^8.0.4`, and
  `npm/electron/package-lock.json` resolves 8.0.4 (was 6.2.1). Every `tar`
  below 8 has advisories with no fix in its own major, so this crosses two
  majors on purpose, although the packaging tools ask for `^6`. 8.0.4 has no
  listed advisory and is older than the seven-day release-age floor.
  Development dependency only. A new test in `tests/npm_lockfiles.rs` refuses
  any locked `tar` below 8.0.4 (CWE-1395).
- **Known gap:** `tar` 8 dropped the file-less stream form of `extract`, which
  `node-gyp` 9.4.1 pipes a header download into. That path only runs to
  rebuild a native dependency, and this app has none.
- **Revisit when:** `release-engram.yml` `build-desktop` fails in a `tar`
  call, or a native dependency is added.
- **Dropping `tar`:** tracked in #22979.

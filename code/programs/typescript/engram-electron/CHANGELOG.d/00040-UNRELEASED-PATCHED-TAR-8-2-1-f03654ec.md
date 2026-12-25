## Unreleased — patched tar 8.2.1

- **Security:** `package.json` overrides `tar` to `^8.2.1`, and the lockfile
  resolves 8.2.1 (was 7.5.22), dropping `tar` 7's own dependencies. Every
  `tar` below 8 has advisories with no fix in its own major, so this crosses a
  major on purpose, although the packaging tools ask for `^7`. Development
  dependency only. A new test refuses any locked `tar` below 8.2.1 (CWE-1395).
- **Checked:** the BUILD steps pass, and `electron-builder --linux AppImage`
  built an AppImage, extracting its `.tar.gz` toolset through `tar` 8.
- **Known gap:** `tar` 8 dropped the file-less stream form of `extract`, which
  `node-gyp` 12.4.0 (`lib/install.js`) pipes a header download into. That path
  only runs to rebuild a native dependency, and this app has none. Revisit this
  override if `release-engram.yml` `build-desktop` fails in a `tar` call, or a
  native dependency is added.

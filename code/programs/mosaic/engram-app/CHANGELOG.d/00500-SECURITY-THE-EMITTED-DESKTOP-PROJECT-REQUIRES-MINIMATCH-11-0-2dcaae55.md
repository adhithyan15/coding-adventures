### Security — the emitted desktop project requires minimatch 11.0.10

- `build-electron.sh` raises its `minimatch` override floor from 11.0.9 to
  11.0.10 (GHSA-3924-r96c-gp9w) and adds a nested `@electron/universal` entry
  that keeps its 3.x consumers on 3.x. The committed lockfile already resolved
  patched releases and is unchanged.

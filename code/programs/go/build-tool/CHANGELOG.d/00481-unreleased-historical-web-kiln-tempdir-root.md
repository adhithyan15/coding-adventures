Fixed the historical-web Kiln graph tests to place all fixture packages under a
single `t.TempDir()` checkout root instead of mixing `toolchainFixtureRepoRoot`
paths with `t.TempDir()` paths, preventing cross-drive `filepath.Rel` failures on
Windows CI runners.

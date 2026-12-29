### Changed — the BUILD test step runs the locked Vitest (#24248)

`BUILD` and `BUILD_windows` run `node node_modules/vitest/vitest.mjs run
--coverage` instead of `npx vitest`. The BUILD guard tests fake `node` rather
than `npx`.

### Fixed - emit Electron sandbox preloads as CommonJS

Electron package shells now generate `electron/preload.cts`, compile it to
`dist-electron/preload.cjs`, and point the isolated `BrowserWindow` at that
CommonJS bridge. This avoids the ESM preload syntax failure under Electron's
sandboxed loader while preserving context isolation and disabled Node
integration.

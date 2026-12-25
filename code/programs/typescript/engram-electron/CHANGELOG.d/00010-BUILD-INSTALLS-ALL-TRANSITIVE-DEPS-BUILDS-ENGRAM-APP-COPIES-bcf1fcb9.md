- **`BUILD`** — installs all transitive deps, builds engram-app, copies `dist/` to
  `renderer/`, compiles the main process.

### Extracted from `engram-app` 0.1.0

The Electron configuration and `electron/` directory previously lived in
`engram-app`. Splitting them out lets `engram-app` be deployed as a plain web
app (GitHub Pages) while this package handles native desktop distribution.

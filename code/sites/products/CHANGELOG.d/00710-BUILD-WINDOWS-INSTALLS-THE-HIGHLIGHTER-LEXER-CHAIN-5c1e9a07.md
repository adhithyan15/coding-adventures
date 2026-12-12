- `BUILD_windows` now runs the same `npm ci` chain as `BUILD`, so the Windows build
  installs the highlighter's own dependencies too (`blake2b`, `document-ast`,
  `document-ast-to-html`, `forme-doc-heading-anchors`, `lattice-transpiler`, the Forme
  stages, `json-lexer`, `typescript-lexer` and a built `forme-doc-syntax-highlighter`).
  #21142 added that chain to `BUILD` only, so on Windows the site failed to load
  `forme.config.ts` with "Cannot find package '@coding-adventures/lexer'" whenever
  the build tool rebuilt it.

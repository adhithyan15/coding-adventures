- `BUILD_windows` now installs `json-lexer` and `typescript-lexer` and builds
  `forme-doc-syntax-highlighter` before the site build, as `BUILD` does. #21142 added
  that chain to `BUILD` only, so on Windows the site failed to load `forme.config.ts`
  with "Cannot find package '@coding-adventures/lexer'" whenever the build tool
  rebuilt it.

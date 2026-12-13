- Fixed the Windows build: `BUILD_windows` now installs `json-lexer`,
  `typescript-lexer` and `forme-doc-syntax-highlighter` (and builds the
  highlighter) the way the Linux `BUILD` has since #21142. Without them,
  `forme build` fails on Windows with "Cannot find package
  '@coding-adventures/lexer'" whenever the products site is rebuilt.

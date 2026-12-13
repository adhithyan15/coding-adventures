- `BUILD_windows` now installs `json-lexer`, `typescript-lexer` and builds
  `forme-doc-syntax-highlighter`, and lists all three in its deps header, as
  the Linux `BUILD` has since #21142. Without them the Windows build failed
  with `Cannot find package '@coding-adventures/lexer'` whenever the products
  site rebuilt. The hunk is identical to the one in #21266 and #21203.

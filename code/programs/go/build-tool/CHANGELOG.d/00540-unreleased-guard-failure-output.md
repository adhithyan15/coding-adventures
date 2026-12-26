## [Unreleased]

- On GitHub Actions, the report's package table and each failed package's
  output are now quoted with their own random stop-commands token, so a failing
  build can no longer issue workflow commands: no `::error` annotations, masks
  or muting of later commands (#22520). Problem matchers registered by setup
  steps still scan quoted lines, so matcher-format file annotations remain
  possible. The build tool's own annotations follow the closing token. A token
  found in the quoted text is redrawn; with no safe token the block is
  suppressed. The reporter now takes the Actions flag and randomness as an
  injected `reporter.LogGuard`.

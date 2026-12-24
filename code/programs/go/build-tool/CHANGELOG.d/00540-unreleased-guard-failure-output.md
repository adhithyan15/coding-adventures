## [Unreleased]

- On GitHub Actions, the report's package table and each failed package's
  output are now quoted with their own random stop-commands token, so a failing
  build can no longer forge annotations, add masks or mute later commands
  (#22520). The build tool's own annotations follow the closing token. A token
  found in the quoted text is redrawn; with no safe token the block is
  suppressed. The reporter now takes the Actions flag and randomness as an
  injected `reporter.LogGuard`.

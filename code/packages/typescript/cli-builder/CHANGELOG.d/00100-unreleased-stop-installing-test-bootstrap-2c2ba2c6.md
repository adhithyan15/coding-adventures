## Unreleased - stop installing test-bootstrap

- `BUILD` and `BUILD_windows` no longer install `test-bootstrap`:
  `directed-graph` stopped naming it as a dev dependency, so it is no longer a
  prerequisite and the build tool rejected the reference as undeclared. The
  README setup steps no longer install it either.

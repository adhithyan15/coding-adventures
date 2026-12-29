## Unreleased - stop installing test-bootstrap

- `BUILD` no longer installs `test-bootstrap`: `directed-graph` stopped
  naming it as a dev dependency, so it is no longer a prerequisite and the
  build tool rejected the reference as undeclared.

## Unreleased: declared prerequisites name their packages

- `BUILD` declares `dart/test-bootstrap` and `dart/pbt`. Without the `dart/`
  prefix the names matched no package and the build tool dropped them.

## Unreleased

- Migrated test suite from Vitest to `@coding-adventures/test-bootstrap` and native Node `--test --experimental-transform-types --experimental-test-coverage`.

- Thread the plugin host's immutable kind registry through DAG construction.
  Registered extension producers may widen through direct or transitive
  parents, while narrowing, registry drift, incompatible ancestry versions,
  stream-shape mismatches, and named-port mismatches remain fail-closed. Exact
  extension-name edges also require canonical registry binding, stream-wrapper
  metadata is validated, and arbitrarily large version components compare
  without JavaScript number precision loss.


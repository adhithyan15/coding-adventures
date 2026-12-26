## Unreleased

- Test hardening: node handles are empty frozen
  objects, which `assert.deepEqual` cannot tell apart, so node-list assertions
  passed for the wrong nodes. They now compare identity with `sameNodes`.

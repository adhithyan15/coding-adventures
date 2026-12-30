## Unreleased

- Security (CWE-460, CWE-754): an append, `replaceChildren` or upgrade checked
  for room for its `connected` calls but did not take it, so work done by the
  first callback could get a later one refused after the tree had changed. The
  calls are now listed and reserved before the change, and exactly that list
  runs. An element added by a callback during the operation is announced once,
  by the operation that added it.

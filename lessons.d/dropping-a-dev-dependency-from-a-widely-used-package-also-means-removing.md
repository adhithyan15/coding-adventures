---
category: BUILD files & dependency management
---

# Dropping a dev dependency from a widely used package also means removing the BUILD installs of it in every dependent

`directed-graph` dropped its `test-bootstrap` dev dependency. Its dependents'
`BUILD` files still installed `test-bootstrap` to satisfy that transitive
prerequisite, so the references became "undeclared local package refs" and the
detect job failed in four packages that the change had not touched.

Remove those install lines (in `BUILD` and `BUILD_windows`) in the same change.
Run the validator over the whole tree, not only the edited packages:
`build-tool -root . -force -validate-build-files -dry-run`.

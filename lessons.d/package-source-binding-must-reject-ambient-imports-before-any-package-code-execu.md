---
category: Security boundaries
---

# Package source binding must reject ambient imports before any package code executes

A package-origin check after `import_module` is too late: the imported package
may already have run its initializer. The first CAS integration also left the
selected source path at the end of sys.path when it was already present there.
A fresh-process review placed a same-named foreign package earlier on the path;
it wrote an owned temporary marker before the adapter finally rejected its origin.

Validate the selected real source directory and top-level package spec before
any package execution. Refuse foreign cached namespace entries first, force
the selected source to the front, and use an explicit top-level PathFinder
search that does not import foreign parents. Validate public defining modules
and loaded namespace ownership generically instead of keeping private filenames
in a central roster. Cached lazy/proxy modules also need refusal before metadata
inspection can trigger their deferred code.

Regression tests must assert that the foreign side-effect marker never exists,
not merely that the call eventually raises ValueError. Keep the scope precise:
ordinary import-runtime binding is not a Python sandbox, hot reload, or proof
that captured source bytes equal the exact bytecode already loaded in a host.

# B+ path admission

`Validate` checks that a captured catalog and root-to-leaf path encode one consistent route for an update key. It validates portable distinct page IDs, the catalog root, page widths, selected ordinals and pointers, the intersected key range, and every reached leaf key. It performs no device I/O and leaves the supplied snapshot untouched.

Run `sh BUILD` from this directory.

---
category: Workspace & package metadata
---

# Cargo normalization may retain empty dependency tables without adding dependencies

A VER35b diagnostic archive check assumed the normalized manifest's root keys
would be exactly `package` and `lib`. Cargo 1.100.0 also retained empty
`dependencies` and `dev-dependencies` tables after dropping excluded test
targets. The assertion failed even though the library had no dependencies.
Check the permitted tables' contents and the actual executable target closure;
do not confuse an empty table with an added dependency.

The diagnostic and a subsequent local commit were in one shell invocation,
which continued after Python's assertion failed. Keep dependent steps in
separate calls and inspect the validation exit code before committing or
pushing. The commit stayed unpublished while the corrected archive check,
fresh installed unit/doc tests and observed runtime check were rerun. A local
commit is not evidence that its preceding shell commands succeeded.

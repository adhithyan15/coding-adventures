# Kiln plugin units are Go packages (KILN17 section 6.1)

`code/kiln/plugins/<name>` is outside `code/packages` and `code/programs`, so
discovery named the npm pack `unknown/npm`. It could not be hashed
(`Error: HASH_PACKAGE_FAILED "unknown/npm"`) and had no dependency edges.

## Fixed

- Discovery gives a directory exactly one level below `code/kiln/plugins` the
  language `go` and the identity `go/kiln-plugins/<name>`, so `go.mod`
  requirements become edges: `go/kiln-plugin` to the pack to
  `go/programs/kiln`.
- The hasher takes such a unit's repository root from its path.

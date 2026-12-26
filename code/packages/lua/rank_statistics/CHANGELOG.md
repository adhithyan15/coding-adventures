# Changelog

## Unreleased

- Install coverage tools into a package-private LuaRocks tree: the BUILD sets `CA_LUAROCKS_COVERAGE_TREE` to a `mktemp -d` directory removed on exit, and on Windows `tools\private-tree.cmd` runs the installed-consumer smoke with `CA_LUAROCKS_TREE` set to a new, randomly named directory under `%RUNNER_TEMP%` or `%TEMP%`, refuses a directory it did not create, removes it afterwards and keeps the exit code. The build no longer writes the shared per-user tree, which it previously did unserialized through `tools/coverage.sh` (#22497).

## 0.1.0

- Add non-mutating finite-sample median and exact median interval operations.
- Implement arbitrary-width exact cutoff arithmetic with small integer limbs.
- Add independent bounded oracle, wide reference vectors, and generated tests.
- Record Windows LuaCov line coverage of the installed module: 100.00% (77 hit, 0 missed).
- Declare the pure in-memory runtime capability profile.

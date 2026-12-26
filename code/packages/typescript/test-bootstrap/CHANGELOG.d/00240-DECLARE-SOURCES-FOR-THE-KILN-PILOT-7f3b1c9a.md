### Declare sources for the Kiln pilot

- `tsconfig.json` names every source in `files` (with `include: []`) instead of the `src/**/*` pattern, so the Kiln pilot can declare this library as a `dep:` action. The compiled `dist/` is byte-identical. A new source file that nothing imports must be added to the list.
- `package-lock.json`: removed the stale `extraneous` entry for `../cli-builder`, which the Kiln pilot's lockfile check refuses. The root version is 0.5.0.

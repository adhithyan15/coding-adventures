## Unreleased

- Declare the `install`, `build` and `unit` actions for the Kiln pilot (KILN22
  slice 1) and add `tsconfig.unit.json`, which lists the unit test files one by
  one. `BUILD` is unchanged and still tests this package.
- Every file of the package is declared with a role, every action input and
  output is listed by path, and `tsconfig.json` and `tsconfig.unit.json` name
  their sources in `files` instead of using `include` patterns. So does
  `tsconfig.test.json`, which the coverage run compiles with.

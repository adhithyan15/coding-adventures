# Changelog

## [Unreleased]

- First version (KILN22 slice 1): the `npm-ci`, `ts-build` and `ts-node-test` rules and the test gate.
- Compiler configurations must list exactly the declared sources
  (`compile-list-mismatch`); a `dep:` action takes its dependency's list.
- Every `tsconfig*.json` the declarations name is checked for patterns, also
  one that no action compiles with.
- Security review of slice 1: shipped code is only what is under `src/` and is
  measured; configurations, manifests and lockfiles are read with exact keys;
  compiler options are an allow list; the install takes only the locked
  registry; sibling numbering in reports is linear.
- Second review: a source's own source map could mark code that never ran as
  covered. Test compiles now need `sourceMap: true`, and no source or test may
  contain `sourceMappingURL` or `sourceURL`. Every import form is held to
  builtins and declared packages; lockfile addresses must be the entry's own.
- Third review: sources, tests and compiler configurations follow one text rule
  (`source-text-encoding`), since line separators, lone carriage returns and
  UTF-16 made the tools read different files. A package imports itself only by
  its exact name, its manifest has no `exports` or `imports`, and escaped
  letters in sources are refused.

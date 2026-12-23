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

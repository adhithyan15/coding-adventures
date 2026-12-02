# Changelog

## Unreleased

- Added `failclosed_regression_test.go`: end-to-end tests for expression temporaries, `!= > <= >=` over all u4 pairs, any-mask `AND_IMM`, and unsupported constructs. IR-compile failures now surface as `PackageError` stage `ir-compile`.
- Added end-to-end regression tests (`codegen_regression_test.go`) for the four code generation bugs fixed in `ir-to-intel-4004-compiler`.
- Added Go end-to-end Nib compiler.

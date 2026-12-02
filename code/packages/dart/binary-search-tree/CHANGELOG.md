# Changelog

## [Unreleased]

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating all external pub.dev dependencies.
- Update `BUILD`, `BUILD_windows`, and `README.md` to run `dart pub get --offline`
  and `dart run test/binary_search_tree_test.dart`.

## 0.1.0

- Add a persistent generic binary search tree with custom comparators.
- Add sorted construction, search, insertion, deletion, strict neighbors,
  order statistics, validation, and traversals.

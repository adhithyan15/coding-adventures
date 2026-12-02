# Changelog

## [Unreleased]

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating all external pub.dev dependencies.
- Update `BUILD` and `BUILD_windows` to run `dart pub get --offline`,
  `dart format --output=none --set-exit-if-changed lib test`,
  `dart analyze --fatal-infos`, and `dart run test/b_tree_test.dart`.

## 0.1.0

- Add a pure Dart minimum-degree B-tree with upsert, lookup, deletion,
  ordered/range traversal, height reporting, and invariant validation.

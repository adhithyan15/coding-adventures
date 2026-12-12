## Unreleased

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  removing the `package:test` dependency.
- Update `BUILD`, `BUILD_windows`, and `README.md` to run
  `dart run test/avl_tree_test.dart` and `coverage:test_with_coverage` with
  `--test=test/avl_tree_test.dart`.

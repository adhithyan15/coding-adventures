## Unreleased

- Migrated test suite off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Updated `BUILD`, `BUILD_windows`, and `README.md` to run `dart pub get --offline`, `dart analyze --fatal-infos`, and `dart run test/graph_test.dart`.
- Added graph, node, and edge property bags with synchronized `weight` edge metadata.


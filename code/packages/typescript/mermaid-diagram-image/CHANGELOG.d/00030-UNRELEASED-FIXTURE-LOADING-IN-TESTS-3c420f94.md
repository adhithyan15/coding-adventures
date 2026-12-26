## [Unreleased] - fixture loading in tests

### Fixed (fixture loading in tests)

- The provider tests' fixture map is now built at module top level. On Node 22 a throwing `node:test` `describe` callback counts `fail 0` and exits 0, so a missing or broken fixture could silently drop tests (#22723).


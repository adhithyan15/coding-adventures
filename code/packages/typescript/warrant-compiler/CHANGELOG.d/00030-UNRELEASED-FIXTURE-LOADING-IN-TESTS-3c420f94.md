## [Unreleased] - fixture loading in tests

### Fixed (fixture loading in tests)

- The syntax corpus and `ct-compare.warrant` are now read and parsed at module top level in the tests. On Node 22 a throwing `node:test` `describe` callback counts `fail 0` and exits 0, so a missing or broken fixture could silently drop tests (#22723).


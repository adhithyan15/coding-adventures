## Unreleased - fixture loading in tests

### Fixed (fixture loading in tests)

- The Engram stylesheet is now read at module top level. A `try` that replaced a failed read with an empty string is gone, so the run names the missing file. On Node 22 a throwing `node:test` `describe` callback counts `fail 0` and exits 0, so a missing or broken fixture could silently drop tests (#22723).


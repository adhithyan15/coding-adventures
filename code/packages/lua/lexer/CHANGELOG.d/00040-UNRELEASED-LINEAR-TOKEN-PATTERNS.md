## Unreleased — optional non-capturing groups

### Fixed

Lua patterns have no optional groups: `(?:A)?` is now compiled as two
patterns, with `A` and without, instead of being read as "any one character".

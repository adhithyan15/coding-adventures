## Unreleased — optional number groups

### Fixed

Lua patterns have no optional groups, so `(?:[0-9]*\.)?` and `(?:\.[0-9]*)?`,
the optional halves of a number, are now compiled as two patterns, with the
group and without, instead of being read as "any one character". Every other
`(?:...)?` group compiles as before.

A differential test (`tests/test_optional_groups.lua`) records, for every
`(?:...)?` pattern in the repository's grammars, what Python matches and what
this engine matched before, and fails if a match changes to anything other
than Python's answer.

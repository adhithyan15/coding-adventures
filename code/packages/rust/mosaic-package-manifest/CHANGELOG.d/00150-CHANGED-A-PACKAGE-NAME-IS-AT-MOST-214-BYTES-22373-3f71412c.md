### Changed — a package name is at most 214 bytes (#22373)

The kebab-case pattern bounds a name's shape but not its length. The
pattern's own 1 MiB input limit let a name of 60,000 characters through,
and the resolver writes a package's name into every qualified tag and
part rename it makes (CWE-770/CWE-789).

- New `MAX_PACKAGE_NAME_BYTES` (214, npm's limit; the longest real Mosaic
  name is 54). A longer `[package].name` or `[dependencies]` key is
  `InvalidPackageName`. The length is checked after the pattern, so a
  name past the pattern's input limit still reports `RegexMatchError`,
  as before.
- The message for a name past the cap prints its first 64 characters (on
  a character boundary) and its length, instead of the whole name. Names
  within the cap print as before.

Tests: `tests/name_length.rs` (5): the cap at and one past it for both
fields, the review's 60,000-character name, and the bounded message.

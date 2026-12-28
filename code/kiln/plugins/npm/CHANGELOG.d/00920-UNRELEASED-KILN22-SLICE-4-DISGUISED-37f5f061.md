## [Unreleased] - KILN22 slice 4: disguised Warrant headers

### Fixed
- A header disguised by an unshown character, a look-alike letter or a capital
  fails `warrant-names`: before any `--`, only printable ASCII, spaces and tabs.
- A header may end in a `--` comment, as the grammar allows.
- Failures come in a fixed order, at most 50 to a list, then a count.

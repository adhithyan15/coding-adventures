## [Unreleased]

### Changed

- The `rust/warrant-grammar` reader inventory also hashes every `.warrant` under
  `code/specs/contracts/`, which its tests now scan; a link anywhere in that tree is refused.
- Any changed path under `code/specs/contracts/` selects `rust/warrant-grammar`, so a PR that
  adds only a symlink there runs the test that refuses it.

## [Unreleased]

### Changed

- The `rust/warrant-grammar` reader inventory also hashes every `.warrant` under
  `code/specs/contracts/`, which its tests now scan; a link anywhere in that tree is refused.

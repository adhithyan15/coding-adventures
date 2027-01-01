## Unreleased — builds without std

### Changed

- The crate is now `#![no_std]` (no `alloc` needed): it never used `std`, and
  `no_std` crates such as `fault-plan` depend on it. No API or output change.

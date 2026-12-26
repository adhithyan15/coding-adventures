## Unreleased — no_std build check

### Added

- `BUILD` compiles the core, with and without `sim`, for
  `thumbv7em-none-eabihf`, so a stray `std` use fails the build.

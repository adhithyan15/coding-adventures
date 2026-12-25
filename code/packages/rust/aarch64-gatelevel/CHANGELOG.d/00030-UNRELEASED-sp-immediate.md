## Unreleased

### Fixed

- Register 31 in ADD/SUB and AND/ORR/EOR (immediate) is SP, not XZR, matching
  the Arm ARM and `aarch64-simulator` (#22980). Lockstep could not see the bug
  because both models had it.

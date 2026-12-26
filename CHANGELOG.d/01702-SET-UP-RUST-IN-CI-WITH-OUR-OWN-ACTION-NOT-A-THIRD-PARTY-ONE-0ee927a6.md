### Set up Rust in CI with our own action, not a third-party one

- All 55 uses of `dtolnay/rust-toolchain` now call the local composite action
  `.github/actions/rust-toolchain`, which runs the runner's own `rustup`.
  Every pinned version, component and target is unchanged.
- The action accepts only an exact version or a dated nightly, and passes its
  inputs through `env:`.
- `check_release_workflow_actions.py` now refuses the replaced actions in every
  workflow and reviews local actions used by publishing workflows.
  `toolchain_pins.py` requires an exact `toolchain:` for the new action.

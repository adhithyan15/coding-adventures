### Set up Rust in CI with our own action, not a third-party one

- The uses of `dtolnay/rust-toolchain` now call the local composite action
  `.github/actions/rust-toolchain`, which runs the runner's own `rustup`.
  Every pinned version, component and target is unchanged. `publish.yml` is the
  exception: it already runs `rustup` inline, which keeps its jobs free of any
  action loaded from the tagged tree.
- The action accepts only an exact version or a dated nightly, and passes its
  inputs through `env:`.
- `check_release_workflow_actions.py` now refuses the replaced actions in every
  workflow and reviews local actions used by publishing workflows.
  `toolchain_pins.py` requires an exact `toolchain:` for the new action.
- The action gives later steps `CARGO_HOME` when the job has not set one, as
  the replaced action did, and prints rejected input on one line so it cannot
  start a workflow command.
- A new workflow, `rust-toolchain-action-smoke.yml`, runs the action on Linux
  and Windows when the action changes. It has no macOS leg.
- `toolchain_pins.py` now parses workflows with PyYAML (from the runner's
  system `python3`) instead of matching lines, so every YAML spelling of a step
  and every path alias of the local action is held to the same pin checks. The
  action's `toolchain:` is read only from `with:`, and the only expression it
  accepts is `${{ env.RUST_VERSION }}`.
- The checkout-order test no longer counts a checkout that may leave the action
  out of the workspace; each value a sparse-checkout expression can yield must
  keep it on its own.

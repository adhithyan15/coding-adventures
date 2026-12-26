## Unreleased — hardened deploy workflow and a dist check for generated apps

- **Security:** the generated deploy workflow checks out with
  `persist-credentials: false` and installs with `--ignore-scripts`.
- Generated `BUILD` files fail if the Lattice compiler is in `dist/`.
- Follow-up, not done here: build and publish still share one job, which holds
  the write token.

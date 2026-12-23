### Warrant scans read `code/specs/contracts/<c>/<c>.warrant`

- `code/scripts/release_gate.py` accepts a package's `spec` directive at that path as well as at
  `code/specs/<name>.warrant`, and now refuses a Warrant path reached through any symlink.
- The `warrant-grammar` document tests and the build tool's reader inventory cover contracts.
  A misnamed, nested or symlinked document under `contracts/` is refused.

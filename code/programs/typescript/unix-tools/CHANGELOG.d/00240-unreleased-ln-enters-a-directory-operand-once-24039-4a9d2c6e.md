### [Unreleased] `ln` enters a directory operand only once (#24039)

#### Fixed

- `ln -sf x d`, with `d/x` a directory, went into `d/x` as well and created or
  replaced `d/x/x`. It now fails with `d/x: cannot overwrite directory` under
  `-f`, and finds the name taken without it.
- With `d/x` a link to a directory, `ln` followed it unless `-n` was given.
  `-f` now replaces the link itself, as GNU does.
- The one-operand form did the same with `./x`.

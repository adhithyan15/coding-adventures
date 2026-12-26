- `vault put` and `vault delete` now advance the vault's freshness anchor in
  `<kek_path>.freshness/` (VLT01 F11). A new end-to-end test puts back a
  snapshot of the whole vault directory after a rotation, and shows the
  daemon's loader refusing it.

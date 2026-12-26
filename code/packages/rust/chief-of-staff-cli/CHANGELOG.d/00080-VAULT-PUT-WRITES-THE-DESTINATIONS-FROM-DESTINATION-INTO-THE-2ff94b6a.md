- `vault put` writes the destinations from `--destination` into the sealed
  record. The end-to-end test now redeems through `consume_for` and shows an
  unprovisioned destination being refused.

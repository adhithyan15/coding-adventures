## Stale GIF rows

- `known.tsv` loses its 10 GIF rows. Pull request 23304 fixed them before the
  list merged, so the acceptance test had been failing on them as stale.
- The acceptance test now requires that no GIF case fails, with or without the
  list.

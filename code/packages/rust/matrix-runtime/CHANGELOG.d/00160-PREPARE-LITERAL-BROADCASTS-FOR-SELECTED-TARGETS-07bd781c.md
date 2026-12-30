### Prepare literal broadcasts for selected targets

- Materialize only bounded, direct literal broadcasts when the selected profile
  supports Const but lacks Broadcast. Preserve original bindings and payload bits.
- Share the row-major byte layout with CPU broadcast execution.

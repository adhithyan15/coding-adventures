## Unreleased: finalisers are netted and a displaced panic is said

- A panic while the collector frees a `Session`, `SerialLink` or `SimLink` is
  caught in `ruby-bridge`, instead of aborting the process.
- A panic in work run with the global lock released, when an interrupt is
  served in its place, is written to standard error.

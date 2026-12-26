### Kani harnesses

- `cargo kani -p safex-vm` runs six bounded harnesses: the step, decode and
  generation-work meters, the arena tree check, canonical set ranges, the split
  of a range at a `nested` delimiter and the line limit of a stop search. The
  bound of each is in its comment.
- The tree check, the line limit and the range split are functions of their
  own, so that a harness can run exactly what the crate runs.

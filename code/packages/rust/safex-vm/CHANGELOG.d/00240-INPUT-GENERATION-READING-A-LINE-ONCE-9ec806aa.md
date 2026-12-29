### Input generation: reading a line once

- Under `each line`, checking a derivation looked for the end of the line
  again for every pending stop, and did not charge it, so `examples` could run
  for half a minute inside its budgets. The line breaks of a text are now found
  once, charged by its length.
- A stop comparison is charged for the bytes it reads, not for the whole stop,
  which refused long stops that differ at their first letter.

## Unreleased — a program's UART read cannot hang the board

- `read_uart` uses `read_byte_within_limit()`: with nothing arriving it
  fails after the port's 100 ms limit (`BoardFault`) instead of spinning
  for ever, so the run faults and releases and the board serves its host
  again (security round 2, item 2).

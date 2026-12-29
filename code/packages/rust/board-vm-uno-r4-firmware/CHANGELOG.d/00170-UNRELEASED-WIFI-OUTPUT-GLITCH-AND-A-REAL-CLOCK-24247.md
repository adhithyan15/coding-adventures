## Unreleased: no glitch at open, and a clock that keeps time (#24247)

- An output is not driven until its first write (BVM26).
- Pin register writes mask interrupts around unlock, write and relock.
- The bridge releases and configures only D0 to D19, D26 and D27.
- Fixed: `micros()` and `millis()` counted calls, so `Wire`'s 100 ms timeout
  was not 100 ms. Both now read the cycle counter. Not yet checked on a board.

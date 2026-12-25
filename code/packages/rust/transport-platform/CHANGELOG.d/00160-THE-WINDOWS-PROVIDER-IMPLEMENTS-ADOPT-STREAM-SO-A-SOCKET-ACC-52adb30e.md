- The Windows provider implements `adopt_stream`, so a socket accepted by a
  plain `std` listener on another thread can join its completion port (the
  accept fan-out `tcp-runtime` now uses on Windows). The adoption test now
  runs on Windows too.

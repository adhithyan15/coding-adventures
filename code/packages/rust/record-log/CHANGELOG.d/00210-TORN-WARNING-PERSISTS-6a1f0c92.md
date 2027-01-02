### Fixed

- A crash between the header of a new segment and the first record after a torn
  write made the next `open` report `Tail::Clean`, so a user that had not yet
  made its hold durable lost the warning. `open` now reports `Tail::Torn` until
  a record follows the discard, and `Torn` outranks `AbandonedSnapshot` while it
  does (DQ00).

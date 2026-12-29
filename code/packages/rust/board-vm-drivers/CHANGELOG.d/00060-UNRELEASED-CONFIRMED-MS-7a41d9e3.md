### Changed

- `confirmed_ms` moves only when an answer says what became of the pin: not
  on `busy`, nor on an error answer whose `RESET_VM` failed.

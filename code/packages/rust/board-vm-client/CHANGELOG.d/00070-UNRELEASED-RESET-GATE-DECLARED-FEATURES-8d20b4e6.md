### Changed

- The RESET gate allows the two compile switches `board-vm-runtime` declares,
  by name and only as `[]`, never a `default`; it still builds with no feature
  selected, and its receipt records the names left unselected.

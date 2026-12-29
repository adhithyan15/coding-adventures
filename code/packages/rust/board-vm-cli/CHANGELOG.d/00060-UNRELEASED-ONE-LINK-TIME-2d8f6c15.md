### Changed

- The `sim://` link takes `SLICES_PER_EXCHANGE` and its loop from
  `board-vm-virtual`; the CLI no longer exports the constant (#24258).
- Tests: a background blink is held to the schedule the Elixir SDK's
  `Transport.Fake` follows.

## Unreleased: sim panic closes the board

### Security

- A `sim://` board's panic handling is the shared one in `board-vm-session`,
  which also reads a poisoned lock as closed.
- `panic_probe` is built only with the `panic-probe` cargo feature, which
  `rake test` enables; `rake compile` and a gem install do not have it.

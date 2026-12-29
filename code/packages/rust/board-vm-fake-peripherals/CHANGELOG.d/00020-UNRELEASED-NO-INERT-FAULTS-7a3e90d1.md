## Unreleased — the fakes are no kinder than a board

- Faults a part or pin cannot act out are refused (`AttachError`), and
  `took_effect` / `pin_took_effect` count what each rule changed. `connect`
  and `set_pin_faults` now return `AttachError`.
- `StuckBus` and `BoardReset` apply even when a NACK rule fires too.
- A reset, unplug or power blink inside a transaction fails it; new
  `BusError::ReadNack`, and a failed transaction's read buffer is 0xFF.
- `pin_events` and `dropped_events` take `&mut self` and run a due reset.
- Clock arithmetic saturates; an empty replay and `h4`/`h5` outside 12 bits
  are refused; `BUILD` says when coverage is not measured.

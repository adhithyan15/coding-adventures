## Unreleased — A send cannot outlive its exchange

- A request's `write_all` and `flush` now share one budget, the exchange timeout: `write_all` is forwarded whole through `ConsoleFilter` and `QuietClose` to the `board-vm-serial` port, and `flush` gets what is left. Before, each partial write restarted the clock, and start-up's 10 ms read poll also bounded sends.
- A failed send discards the queued output, so closing does not wait for it to drain.
- `WireLink::close_now` (`QuietClose::abandon`) closes without the quiet wait, for a garbage collector.

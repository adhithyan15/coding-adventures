## Unreleased — Serial link: review fixes

- A send to a board that has stopped reading now fails within the exchange timeout (in `board-vm-session`).
- The extension no longer raises over live Rust values: arguments are checked first, exceptions are raised after everything is dropped, and an interrupt during a wait is caught, the values dropped, and the jump resumed.
- A link that was never closed is shut at once by the garbage collector, without the quiet wait. Call `close` for a quiet close.
- The fault tests for a dirty line and console text also assert that the fake sent them.

## Unreleased: a panic in the serial entry points raises (#24263)

- `serial_open`, `serial_transact`, `serial_ping`, `serial_is_open`,
  `serial_close` and `assemble` raise `RuntimeError("native_panic: ...")`
  instead of aborting the interpreter, and the link reads as closed.

## Unreleased: a refused call leaks nothing

### Security

- A refused call no longer leaks the copies it had made of the caller's
  strings and tables: bodies return the error, and `net.rs` raises it after
  everything is dropped. It is the only place the module raises.
- Table fields are read raw: `__index` is no longer run while a call holds
  values that a raise would lose.
- A non-integer argument is refused with the argument's name.

## [Unreleased] — Security hardening of the IRC engine (#22884)

### Security

- `bind` returns `InvalidInput` for a server name, MOTD or OPER password that
  could not be sent safely. This covers every language binding.
- A response `serialize` refuses is not sent and is counted in the new
  `rejected_responses()`.
- `MAX_MOTD_LINES` is re-exported for bindings.

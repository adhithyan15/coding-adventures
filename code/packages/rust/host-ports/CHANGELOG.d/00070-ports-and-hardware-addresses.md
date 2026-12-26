### Security

- `Debug` of `HttpRequest` prints `<url>` when the port is not a `u16`, and
  `<host>` for a host that spells a MAC address or an IPv6 address built from
  one (link-local among them).

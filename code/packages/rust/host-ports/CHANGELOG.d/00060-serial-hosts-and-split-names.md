### Security

- `Debug` of `HttpRequest` prints `<host>` for a host name that is serial-shaped,
  as a whole or in any label.
- `shown_name()` and `shown_manufacturer()` both return `None` when the two
  names read as one would be withheld, so a serial split between them is not
  shown.

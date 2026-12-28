## Unreleased — User mistakes and faults raise typed errors

- User mistakes are rejected before any byte is sent; transport and board failures raise `TransportError`, `ProtocolError` or `BoardError` instead of succeeding or hanging; added `close` and capability checks; numeric arguments must be Integers.

---
category: Testing & coverage
---

# A reply check must require the response flag, or an echoed request passes as the board's answer

The Python SDK checked a reply's request id and message type but not its
response flag. A shorted TX and RX sends the request back with the same id, and
a program step or STORE_PROGRAM is answered with the request's own message type,
so both succeeded with no board. The other clients already checked the flag.

The fault matrix had error, wrong kind, wrong request and no reply, but no echo.

When a protocol is checked on the host, make "the request comes straight back"
one of the faults, for every call, in every client. And when a rule is ported to
another client, compare it line by line with one that already has it.

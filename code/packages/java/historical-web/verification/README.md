# HWEB12 Java response byte signedness

Run from the repository root with the pinned tools:

```sh
HWEB_GO=/path/to/pinned/go/bin/go \
  /path/to/pinned/python3 \
  code/packages/java/historical-web/verification/sat_response_byte.py
```

The model follows `Http09.decodeResponse` in
[`../src/main/java/com/codingadventures/historicalweb/Http09.java`](../src/main/java/com/codingadventures/historicalweb/Http09.java),
which rejects when `Byte.toUnsignedInt(body[index]) > 0x7f`. It represents one
shared 8-bit byte and its 32-bit Java zero extension and signed extension, then
encodes both comparisons with 127. The legal ASCII query is SAT; requiring a
high-bit byte to pass the unsigned check is UNSAT; replacing the conversion
with signed byte widening admits a high-bit byte and is SAT. A separate query
shows that a low-bit octet cannot be rejected by the unsigned guard.

This is a one-octet signedness/comparison model, not a proof of the Java
compiler/runtime, the full response loop, output string conversion, or the
complete HWEB00 implementation.

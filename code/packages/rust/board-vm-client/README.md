# board-vm-client

Transport-independent host client for Board VM sessions.

This crate turns the lower-level host frame builders into a blocking request /
response client over a tiny raw-frame transport trait. Serial, WebSerial, BLE,
TCP, and test loopbacks can all implement the same trait without changing the
session logic.

RUN report decoding validates the untrusted return count against the remaining
encoded payload before allocating and reports reservation failures as client
errors. Transport response lengths are checked against the supplied buffer.
Error responses must be response-marked `ERROR` frames with matching outer
and inner request ids before the client exposes them.

## Unreleased

### Fixed

- Back-to-back sessions on an ESP32 DevKit V1 failed at start with
  `Protocol(InputTooShort)` or `Transport(Io)`, and kept failing. Cause,
  measured on the wire: a session closed its port while the board was still
  sending (the trace chunk of the last run, or the answer to a HELLO the
  session had already given up on). On macOS that leaves the CP210x serial
  driver returning old input on the next open (zeros and copies of the last
  bytes received, about 600 KB/s on a 92 KB/s line, with `FIONREAD` at 0 and
  `tcflush` having no effect) until new bytes arrive. The next session read a
  replayed `00` as the answer to HELLO.
- `sync` module, used for `--console-prefix` ports:
  - `QuietClose` closes a port only after 50 ms of silence (at most 1000 ms).
  - `synchronise` sends `00` and a HELLO with a fresh nonce in rounds, accepts
    only the HELLO_ACK echoing one of its nonces, discards everything else,
    and then requires a quiet line. It handles answers to an aborted
    session's requests, half a frame in the board's decoder, the tail of a
    console chunk, a board still busy with an old run, and the driver replay.
  - A start that cannot get in step reports `kind=connect` with what it saw
    (`the board sent nothing`, the bytes and stale frames discarded, `never
    went quiet`, and whether the bytes arrived faster than the line rate).
- The console filter drops empty chunks (a lone `00`), under the same bound as
  console chunks. They were reported as a response that is too short.

### Changed

- BVM04h gains section 2.2 for the above. Start-up on a `--console-prefix`
  port sends at least one extra HELLO (request ids from `0xB000`), and every
  close takes at least 50 ms.

## Unreleased — Bounded I/O, security review fixes

- **Dropping a clone no longer discards another handle's output.** Clones share the device's output queue; only the last handle drains and discards, waiting at least 1 s and at most 5 s whatever its I/O timeout is.
- `set_break` drains within the timeout first and returns `TimedOut` without issuing the break if output is still queued (Linux would otherwise wait for ever).
- `read_exact` has one deadline for the whole buffer.
- Documented: send errors do not mean "not delivered"; Linux `closing_wait` and `cdc-acm` can lengthen a drop; Windows clones share `COMMTIMEOUTS`.

## Unreleased — Tests for the serial link's error paths

- On a real pseudo-terminal: a write that runs out of its budget part way, a flush bounded by the send limit rather than the read poll, `close_now` against a board that will not be quiet, and opens that fail.

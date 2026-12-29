## Unreleased — Tests for the console filter's error paths

- A read with no request before it is bounded and leaves nothing for the next exchange; a single `write` starts the exchange's time; a filter without a bound never gains one.

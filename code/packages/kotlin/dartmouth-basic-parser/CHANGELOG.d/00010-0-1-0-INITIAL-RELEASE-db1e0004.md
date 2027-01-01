# 0.1.0 — Initial release

Added the Kotlin `dartmouth-basic-parser` package implementing 1964 Dartmouth
BASIC CST parsing over the pinned `dartmouth_basic.grammar` file with:

- `MAX_SOURCE_LENGTH = 1_048_576`, UTF-16 scalar validation,
  `MAX_TOKEN_COUNT = 65_536`, and `MAX_NESTING_DEPTH = 128` across `(`, `^`,
  and unary `-` chains
- Bare-`NEWLINE` rejection and strict full-stream token consumption verification
- Closed `sealed` `DartmouthBasicParseException` hierarchy with payload-blind
  diagnostics (Standing Rule #20)
- Full 36-vector `dartmouth-basic-v1` corpus replay via `test-bootstrap-kt`

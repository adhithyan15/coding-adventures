# 0.1.0 — Initial release

Added the Kotlin `dartmouth-basic-lexer` package implementing 1964 Dartmouth
BASIC tokenization over the pinned `dartmouth_basic.tokens` grammar with:

- UTF-16 scalar validation and `MAX_SOURCE_LENGTH` pre-lex guard
- `relabelLineNumbers` post-hook promoting line-leading `NUMBER` to `LINE_NUM`
- `suppressRemContent` post-hook stripping comment tokens after `REM` while
  preserving `REM` and the terminating `NEWLINE`
- Closed `sealed` `DartmouthBasicLexerException` hierarchy with payload-blind
  diagnostics (Standing Rule #20)
- `UNKNOWN` token rejection after `REM` suppression
- Full `dartmouth-basic-v1` corpus replay via `test-bootstrap-kt`

# F12 hardening: constant-work relex lookups and one lexer per parser (#22360)

Four findings from the Python port's security reviews (#22366). The Go port had the same shape.

## Fixed: relex lookups grew with the `relex:` section, uncharged

`isRelexable` looped over every `from` kind for each token lexed. `tryRelex` scanned the expected token's alternatives on every mismatch. Neither cost was charged to the work budget. In Python, 1024 rules × 64 sources cost about 60 ms per token and never armed the budget.

- `relex_tables.go` adds `kindSet`, a set of names plus a set of built-in types (never `TokenName`), and `relexTable`, which maps each source to a mode both by name and by built-in type. Each question takes at most two hash lookups.
- A token can match one source by name and another by built-in type. The lookup takes the earlier-declared one, as the scan did. Random differential tests compare both structures against the old linear scans, including LEX_ERROR tokens.
- `compileRelex` holds hand-built grammars to grammar-tools' caps: `MaxRelexRules`, `MaxRelexFrom` and the new `MaxRelexPairs`.

## Fixed: the reading cache was searched linearly by mode

`readings[i]` is now a `map[mode]reading`. A test tries 512 modes at one token. The first mode's reading is then reused for one unit of work, with no lexing.

## Fixed: a lexer that was not fresh, or that someone else moved, was accepted

- `ResumableLexer` gains `Claim() bool`. `NewGrammarParserWithLexer` refuses a lexer whose `Offset()` is not 0, or that another parser has claimed. `Parse` then returns `ErrLexerInUse`.
  - The offset is checked first, so a refused lexer stays unclaimed.
  - A compile error is reported first and claims nothing.
  - A nil or panicking lexer is refused rather than panicking.
  - This blocks the Python repro: a lexer left partway through its input by a failed parse, then handed to a second parser, used to give a tree for a suffix of the source.
- The token source keeps an expected offset. It starts at 0, becomes the token's end after each lex, and takes the saved offset on every restore; every snapshot and cached reading is stored with its offset.
  - Before lexing or saving a state, the source checks the lexer is at the expected offset.
  - If it is not, the parse fails with `ErrLexerFailed`, carrying `ErrLexerMoved`'s text.
  - Tests move the lexer between construction and `Parse`, and at each of the first six snapshots during a parse.

## Negative controls

Each of the following mutations was applied, failed its test, and was restored, with the file checked by sha256:

- dropping the tie-break;
- dropping either LEX_ERROR guard;
- dropping the offset check;
- dropping the claim;
- dropping the offset-0 check;
- bypassing the reading cache;
- dropping the size caps;
- dropping grammar-tools' pair cap.

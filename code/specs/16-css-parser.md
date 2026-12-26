# CSS Parser — Full CSS3 Infrastructure Stress Test

## Overview

This specification defines a CSS3 parser built on the grammar-driven lexer/parser
infrastructure. Unlike JSON (trivially simple) and Starlark (moderate complexity),
CSS pushes the infrastructure hard with compound tokens, context-dependent
disambiguation, complex selectors, nested at-rules, and CSS-specific escape sequences.

**Goals:**
1. Validate the grammar-driven infrastructure handles a real-world, complex language
2. Identify and fix infrastructure gaps discovered during implementation
3. Produce a working CSS3 lexer and parser via thin wrappers

## Infrastructure Enhancements

Three infrastructure changes are required for full CSS3 support. All are
backward-compatible — existing JSON and Starlark grammars continue to work
without modification.

### Enhancement 1: Configurable Escape Processing

**Problem:** The lexer's `_process_escapes()` is hardcoded to process any
token named STRING with JSON-style escape semantics (`\n`, `\t`, `\\`, `\"`,
`\uXXXX`). CSS strings use different escape semantics — `\26` means character
U+0026 (`&`), with 1-6 hex digits and an optional trailing space.

**Solution:** Add an `escapes:` directive to `.tokens` files that controls
escape processing mode:
- No directive (default): current behavior (JSON-style escapes + quote stripping)
- `escapes: none`: strip surrounding quotes but do NOT process escape sequences

CSS uses `escapes: none` because CSS escape semantics are significantly different
from JSON/Starlark and are better handled as a post-parse semantic step.

**Files modified:**
- `grammar_tools/token_grammar.py` — parse `escapes:` directive, add `escape_mode` to `TokenGrammar`
- `lexer/grammar_lexer.py` — check `escape_mode` before processing

### Enhancement 2: Error Token Support

**Problem:** The lexer raises `LexerError` on malformed input. CSS requires
`BAD_STRING` and `BAD_URL` error tokens for graceful degradation.

**Solution:** Add an `errors:` section to `.tokens` files. When no normal
token or skip pattern matches, the lexer tries error patterns before raising
`LexerError`. Error tokens are emitted with an `is_error` flag.

**Files modified:**
- `grammar_tools/token_grammar.py` — parse `errors:` section, add `error_definitions` to `TokenGrammar`
- `lexer/grammar_lexer.py` — try error patterns as fallback

### Enhancement 3: Forgiving Selector Lists

**Problem:** CSS `:is()`, `:where()`, `:not()`, `:has()` use "forgiving"
selector lists — invalid selectors are skipped, not fatal.

**Solution:** Handle this at the CSS parser wrapper level (not in the grammar
engine). The wrapper catches parse errors at comma boundaries within these
pseudo-class functions and continues parsing.

## Token Design (`css.tokens`)

~35 token types with careful first-match-wins ordering:

### Priority Ordering Rationale

1. **Skip patterns first**: `COMMENT = /\/\*[\s\S]*?\*\//`, `WHITESPACE = /[ \t\r\n\f]+/`
2. **Strings before numbers**: different starting characters, no conflict
3. **DIMENSION > PERCENTAGE > NUMBER**: `10px` → one token, not `NUMBER(10) IDENT(px)`
4. **URL_TOKEN > FUNCTION > IDENT**: `url(path)` → one token; `rgb(` → one token; `color` → IDENT
5. **CUSTOM_PROPERTY before IDENT**: `--var-name` must not be `IDENT(-)` `IDENT(-var-name)`
6. **Multi-char operators before single-char**: `::` before `:`, `~=` before `~`

### Token Types

| Token | Pattern Type | Example |
|-------|-------------|---------|
| STRING | regex (DQ/SQ aliased) | `"hello"`, `'world'` |
| DIMENSION | regex | `10px`, `2em`, `100vh` |
| PERCENTAGE | regex | `50%`, `33.3%` |
| NUMBER | regex | `42`, `3.14`, `1e10` |
| HASH | regex | `#fff`, `#header` |
| AT_KEYWORD | regex | `@media`, `@import` |
| URL_TOKEN | regex | `url(path/to/file.png)` |
| FUNCTION | regex | `rgb(`, `calc(`, `var(` |
| CDO / CDC | literal | `<!--`, `-->` |
| CUSTOM_PROPERTY | regex | `--main-color` |
| IDENT | regex | `color`, `-webkit-transform` |
| UNICODE_RANGE | regex | `U+0025-00FF` |
| Operators | literal | `::`, `~=`, `|=`, `^=`, `$=`, `*=` |
| Delimiters | literal | `{`, `}`, `(`, `)`, `[`, `]`, `;`, `:`, etc. |
| AMPERSAND | literal | `&` (CSS nesting) |

### Error Tokens

| Token | Pattern | Purpose |
|-------|---------|---------|
| BAD_STRING | `/"[^"]*$/` | Unclosed double-quoted string |
| BAD_URL | `/url\([^)]*$/` | Unclosed URL function |

## Lexing Untrusted Input (Rust)

Stylesheets and `style` attributes are network bytes. The Rust packages follow
these rules (issue #23118). Other language ports are not yet required to.

### Input preprocessing

One leading U+FEFF (the UTF-8 byte order mark) is removed before lexing. A
U+FEFF anywhere else is an ordinary non-ASCII code point. Line and column
numbers count from the character after the removed mark.

### Whitespace

Space, tab, carriage return, line feed and **form feed** separate tokens.

### Numbers

A number is `-? (digits ("." digits)? | "." digits) ([eE] [+-]? digits)?`,
after CSS Syntax Level 3, "consume a number". `%` makes it a PERCENTAGE and a
unit a DIMENSION. The exponent belongs to the number whenever a digit follows
the `e` (after an optional sign): `1e3` is one NUMBER, `1e3px` one DIMENSION,
while `1e`, `1em` and `1ex` are dimensions and `1e+` is `1e` followed by `+`.
A leading `+` is still a separate PLUS token.

### Unterminated comments and unquoted URLs

A comment with no `*/` runs to the end of the input and is dropped, as in CSS
Syntax 4.3.2 and Chromium: every rule before it still applies. An unquoted URL
may not hold an unescaped `(`; `url(a(b)` is a function call, not a URL token.
Both rules also keep lexing linear: before them each `/*` or `url(` without
its closer searched the rest of the sheet again (issue #23271). The Rust lexer
applies them to the compiled grammar; `css.tokens` itself is unchanged, so
other language ports still have the old behaviour.

A parse error's own text quotes the token it stopped at. `describe_parse_error`
gives the reason and position only, for anything that logs or shows it.

### Identifiers and escapes

After CSS Syntax Level 3 section 4:

```
escape     = "\" ( hex{1,6} [ "\r\n" | whitespace ] | not-newline-not-hex )
name-start = letter | "_" | any code point >= U+0080 | escape
name-char  = name-start | digit | "-"
```

A newline is line feed, carriage return or form feed. A backslash before a raw
NUL decodes to U+FFFD.

**The token patterns must match in linear time** (CWE-1333), because the grammar
is shared with ports whose regex engines backtrack. Writing `hex{1,6}` directly
before `name-char*` is exponential there, so `css.tokens` spells the escape so
that each input splits only one way; the matched text is the one the grammar
above describes. Attribute selector values are decoded as lexed, without further
trimming of quotes, parentheses or spaces. `IDENT`, `FUNCTION`,
`CUSTOM_PROPERTY`, `AT_KEYWORD` and `HASH` are built from these classes.
A `DIMENSION` unit is one or more letters, non-ASCII code points or escapes
(digits and `-` in units stay unsupported). So `.a\:b`, `.é`, `\9` and
`10px\9` are each lexed, not rejected.

The lexer keeps escapes as written. `decode_css_escapes` turns them into code
points: a hex escape of zero, a surrogate or a value above U+10FFFF becomes
U+FFFD. `html-to-layout` decodes type, class, ID and attribute selectors and
property names, so `.md\:flex` matches `class="md:flex"`. Custom property
names (`--x`) and declaration values are compared as written: decoding a value
would turn the `\9` hack into a tab and make a browser-specific declaration
apply.

### Failure

Lexing never panics. Input with no matching token (an unterminated string, a
stray `` ` `` or `$`, `#{`) is returned as an error:

- `try_tokenize_css(source) -> Result<Vec<Token>, LexerError>`
- `try_create_css_parser(source) -> Result<GrammarParser, LexerError>`

### Constructs real frameworks write

These are in `css.grammar` and `css.tokens` (issue #23270), chosen by how often
their absence dropped a construct in 809 stylesheets from npm:

| construct | example |
|---|---|
| attribute matchers, `>`, `~`, `\|` in pseudo-class arguments | `:not([type=date])`, `:has(>a)` |
| functional pseudo-elements | `::part(x)` |
| a percentage as a whole selector, for `@keyframes` | `0%, 50% {}` |
| parentheses, `url()`, `<` and `>` inside a function | `calc((1px + 2px) * 2)` |
| an empty custom property | `--x:;` |
| custom property names starting with a digit | `--00-l` |
| `url()` and `<` in an at-rule prelude | `@import url(a.css);`, `(width<48rem)` |

The grammar does not know which at-rule a block belongs to, so it accepts a
percentage selector anywhere; it is never part of a larger selector, and a
selector matcher must not match it. `<` is its own token, `LESS`.

### Error recovery (Rust)

`parse_css_recovering` follows CSS Syntax Level 3, "consume a list of rules"
and "consume a block's contents": **one construct the parser does not accept
is dropped alone**, never the stylesheet.

| what is wrong | what is dropped |
|---|---|
| a declaration | that declaration, up to and including its `;` |
| a selector list, or a qualified rule with no block | that rule and its block |
| an at-rule prelude | that at-rule and its block |
| a rule nested past the depth limit | that rule |
| `;` or `}` at the top level | it is part of the next rule's prelude, so that rule |

- **Component values nest.** `{}`, `[]`, `()` and `name(` pair up; a `;` or
  `}` inside a pair does not end anything, and a closer that matches no open
  pair is an ordinary token.
- **End of input closes everything.** An unclosed block, function or bracket,
  and an at-rule with no `;`, end at end of input and are kept.
- `<!--` and `-->` between top-level rules are skipped.
- **Tokenization does not fail.** The recovering lexer
  (`try_tokenize_css_recovering_with_options`) turns text no token matches
  into a `DELIM` token, an unterminated string into `BAD_STRING` and a
  malformed unquoted `url(` into `BAD_URL`. No grammar rule names these, so
  they drop the construct holding them. The only lexer errors left are the
  size limits.
- **The grammar stays the judge.** Recovery only finds where each construct
  begins and ends. Each selector list, at-rule prelude and declaration is then
  accepted or refused by the same `css.grammar` rules as the strict parser, at
  the depth it sits at, and descendant selectors are split the same way.
- **Agreement.** A stylesheet the strict parser accepts gives the identical
  tree and drops nothing.
- **Cost.** Linear in the tokens: brackets are paired once, each construct is
  cut out once and parsed once, and the walk over nested blocks keeps its own
  stack instead of recursing.

The tree holds `}`, `)`, `]` tokens that the source did not write only where
end of input closed something. The result also lists what was dropped (kind,
line, column, and whether the depth limit was the reason), without quoting the
source (CWE-209).

### Resource limits (Rust)

| limit | default | rejected when |
|---|---|---|
| `MAX_CSS_SOURCE_BYTES` | 2,097,152 (2 MiB) | the source is longer, counted before the byte order mark is removed |
| `MAX_CSS_TOKENS` | 262,144 | the source lexes to more tokens, not counting EOF |
| `MAX_RULE_DEPTH` | 128 | grammar recursion goes deeper (parse error) |

A source at a limit is accepted; one past it is rejected with a `LexerError`
whose message is `SOURCE_TOO_LARGE_MESSAGE` or `TOO_MANY_TOKENS_MESSAGE`, at
line 1, column 1. Nothing is truncated. The byte limit is checked before any
work and bounds the lexer's memory. The token limit bounds the parser, which
needs roughly 1.6 KB per token at its peak, and with it the number of rules (a
rule takes at least three tokens).

The byte and token limits are **defaults**, not fixed. Some sites and desktop
apps ship single stylesheets above 2 MiB, and a consumer that accepts the
memory cost can raise them:

- `try_tokenize_css_with_options(source, &CssLexerOptions { max_source_bytes, max_tokens })`
- `try_create_css_parser_with_options(source, &CssParserOptions { max_source_bytes, max_tokens })`

`Default` for both option types is the table above, and the functions without
options use it. Raising `max_tokens` raises peak parser memory by about 1.6 KB
per token; the default stays low for that reason until the per-token cost falls.
The depth limit is not configurable: it protects the native stack. It is set so
that reaching it fits a 1 MiB stack, the `wasm32` default, in debug builds
(about 890 KiB measured) as well as release (about 180 KiB). It allows 24
nested qualified rules or 29 nested `@media` blocks.

There is no panicking wrapper. A consumer drops the stylesheet or `style`
attribute that failed and keeps rendering the page. Recovery that drops only
the bad construct (CSS Syntax Level 3 error tokens) is not yet implemented; the
`errors:` section of `css.tokens` is not read by the lexer.

## Grammar Design (`css.grammar`)

~45-50 rules covering full CSS3 selector and rule syntax.

### Structure

```
stylesheet
├── rule (repeated)
│   ├── at_rule: AT_KEYWORD prelude (SEMICOLON | block)
│   └── qualified_rule: selector_list block
│       ├── selector_list: complex_selector { COMMA complex_selector }
│       │   └── complex_selector: compound_selector { combinator compound_selector }
│       │       └── compound_selector: type_selector? subclass_selector* pseudo_element*
│       └── block: LBRACE block_contents RBRACE
│           └── block_item: SEMICOLON | declaration | qualified_rule | at_rule
│               └── declaration: property COLON value_list [priority] (SEMICOLON | &RBRACE)
│                   └── value: DIMENSION | PERCENTAGE | NUMBER | STRING | IDENT | HASH | function_call | ...
```

### Key Design Decisions

1. **Descendant combinator**: CSS uses whitespace as a combinator, but whitespace
   is skipped by the lexer. Adjacent `compound_selector` nodes in the parse tree
   imply descendant relationship. The grammar alone cannot see the gap, so it
   reads `.a .b` as one compound, the same as `.a.b`. The Rust parser therefore
   splits every `compound_selector` wherever a simple or subclass selector has
   whitespace in front of its first token, using the lexer's
   `TOKEN_PRECEDED_BY_SPACE` flag (spec F11). That flag also covers comments,
   which are not whitespace in CSS, so the parser first clears it where the gap
   holds only comments: `.a/**/.b` is one compound. The split runs as a
   post-parse step, so the grammar stays usable by ports whose parser engines
   have no adjacency predicates. Those ports still merge the two.
   Selectors inside functional pseudo-class arguments (`:not(...)`) are kept
   as flat tokens and are not split.

**Final semicolon and empty declarations.** The last declaration in a block
may omit its `;` (`p{color:red}`), and stray `;` inside a block are empty
declarations (`p{;;color:red;;}`). A `;` is still required between two
declarations: `a{b:c d:e}` is a parse error. The omission is spelled
`&RBRACE`, a positive lookahead, so `}` still belongs to `block`.

**What the strict entry point refuses.** `try_create_css_parser(..).parse()`
is all-or-nothing: any grammar error rejects the whole stylesheet. Among
others these are errors: an unclosed block, an unmatched `}`, a `;` at the
top level, an empty value (`a{color:}`), and a construct this grammar does not
describe. Untrusted stylesheets use the recovering entry point below.

2. **`!important`**: Parsed as `BANG "important"` — the `BANG` token followed by
   a literal match on the IDENT value `"important"`.

3. **At-rule prelude**: Unified as `{ at_prelude_token }` — any sequence of
   tokens. The grammar doesn't distinguish `@media` preludes from `@import`
   preludes. Semantic analysis differentiates them post-parse.

4. **CSS nesting**: `AMPERSAND` token (`&`) enables nested selector references.
   `block_contents` allows `qualified_rule` inside blocks.

5. **Calc expressions**: Operator precedence encoded in grammar structure
   (additive > multiplicative > primary), similar to Starlark's expression grammar.

6. **`:nth-child()` An+B**: Parsed via `an_plus_b` rule matching patterns like
   `2n+1`, `-n`, `odd`, `even`.

## Python Packages

### `css-lexer` (thin wrapper)

- `tokenize_css(source: str) -> list[Token]`
- Loads `css.tokens` from `code/grammars/`
- ~40 test cases targeting compound tokens, at-keywords, functions, comments, error tokens

### `css-parser` (thin wrapper)

- `parse_css(source: str) -> ASTNode`
- Loads `css.grammar` from `code/grammars/`
- Includes forgiving selector list logic for `:is()`, `:where()`, `:not()`, `:has()`
- ~30 test cases targeting selectors, at-rules, values, calc, nesting

## Test Strategy

### Lexer Tests (~40 cases)

1. **Basic tokens**: identifiers, numbers, strings, hash, at-keywords
2. **Compound tokens** (primary stress test): DIMENSION vs NUMBER+IDENT disambiguation
3. **Function tokens**: FUNCTION vs IDENT, URL_TOKEN vs FUNCTION
4. **Multi-line comments**: single-line, multi-line, between tokens
5. **Operators**: priority ordering (`::` vs `:`, `~=` vs `~`)
6. **Error tokens**: unclosed strings, unclosed URLs
7. **Vendor prefixes**: `-webkit-transform`, `-moz-user-select`
8. **Custom properties**: `--main-color`, `--bg`
9. **Complex inputs**: full CSS rules, selectors, declarations

### Parser Tests (~30 cases)

1. **Simple rules**: empty rules, single declaration, multiple declarations
2. **Selectors**: type, class, ID, attribute, pseudo-class, pseudo-element, combinators
3. **At-rules**: `@import`, `@charset`, `@media` (with nested rules), `@keyframes`, `@font-face`
4. **Values**: dimensions, percentages, functions (rgb, calc, var), `!important`
5. **Nesting**: CSS nesting with `&`
6. **Forgiving selectors**: `:is()`, `:where()` with mixed valid/invalid selectors
7. **Edge cases**: empty stylesheet, comments only, deeply nested structures

## Verification

```bash
# Infrastructure backward compatibility
cd code/packages/python/lexer && uv run pytest -v
cd code/packages/python/grammar-tools && uv run pytest -v
cd code/packages/python/json-lexer && uv run pytest -v
cd code/packages/python/json-parser && uv run pytest -v

# CSS packages
cd code/packages/python/css-lexer && uv run pytest -v --tb=short
cd code/packages/python/css-parser && uv run pytest -v --tb=short

# Build tool
./build-tool -dry-run
```

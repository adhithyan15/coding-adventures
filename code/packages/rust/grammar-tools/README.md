# grammar-tools (Rust)

Parser and validator for `.tokens` and `.grammar` files — the bridge between human-readable grammar specifications and machine-usable parse tables.

## What it does

This crate reads two kinds of grammar files:

1. **`.tokens` files** describe the lexical grammar — the "words" of a language (e.g., `NUMBER`, `PLUS`, `IF`).
2. **`.grammar` files** describe the syntactic grammar in EBNF — the "sentences" of a language (e.g., `expression = term { PLUS term }`).

It produces structured Rust types that downstream tools (lexer generators, parser generators, syntax highlighters) can consume.

## Where it fits in the stack

```
                  Layer 7: Grammar Tools (this crate)
                     |
    .tokens files ---+--- .grammar files
         |                      |
    TokenGrammar          ParserGrammar
         |                      |
    lexer generator      parser generator
         |                      |
         +-------> compiler <---+
```

Grammar tools sits at layer 7 of the computing stack — it provides the specification layer that drives code generation for lexers and parsers.

## Usage

```rust
use grammar_tools::token_grammar::parse_token_grammar;
use grammar_tools::parser_grammar::parse_parser_grammar;
use grammar_tools::cross_validator::cross_validate;

// Parse the token grammar
let tokens = parse_token_grammar(r#"
NUMBER = /[0-9]+/
PLUS   = "+"
"#).unwrap();

// Parse the parser grammar (EBNF)
let grammar = parse_parser_grammar(r#"
expression = NUMBER { PLUS NUMBER } ;
"#).unwrap();

// Cross-validate: check that both files are consistent
let issues = cross_validate(&tokens, &grammar);
assert!(issues.is_empty());
```

### Token-adjacency predicates (F11)

A `.grammar` can test the *gap* in front of the next token with zero-width
`@` predicates. They read flags the lexer records on each token, consume
nothing and add nothing to the tree:

```text
return_statement = "return" [ @no_newline_before expression ] SEMICOLON ;  # ECMAScript
command_arg      = @space_before MINUS @no_space_before primary ;          # Ruby `f -1`
```

The six predicates are `@space_before`, `@no_space_before`,
`@newline_before`, `@no_newline_before`, `@space_after_next` and
`@no_space_after_next` (`!@p` equals `@no_p`). They parse to
`GrammarElement::AdjacencyPredicate`, compile to a fully qualified
`AdjacencyPredicate::…` path (so grammars without predicates regenerate
byte-identically), and validation rejects a repetition built only from
zero-width elements. Unknown names are parse errors. See
`code/specs/F11-grammar-token-adjacency-predicates.md`.

### Automatic insertion: `@asi` (F11, LANG84 E6)

`@asi(T, C…)` writes ECMAScript's Automatic Semicolon Insertion as a grammar
element:

```text
statement_end = SEMICOLON | @asi(SEMICOLON, RBRACE) ;
```

It parses to `GrammarElement::AutoInsert { token, closers }`. When it parses
input, it inserts a zero-width `T` before a line break, before a closer, or
at the end of the input. `T` and the closers must be UPPERCASE token names on
one line. `T` cannot be `NEWLINE` or `EOF`. Closers cannot repeat or include
`T`. Each malformed spelling has its own error. Validation counts the names
as token references and treats the element as nullable.

### Line-start guards and refusal transitions (LANG84 E1, E8)

A `.tokens` definition can say *where* it may match, and a transition rule
can stop the lexer on a construct the grammar does not support yet:

```text
EMBDOC  = /=begin[^\n]*\n(?:[^\n]*\n)*?=end[^\n]*/  @line_start
SHEBANG = /#![^\n]*/                                   @input_start

transitions:
  on (SLASH | LEFT_SHIFT | PERCENT) in beg -> refuse
  on SLASH in arg if space_before && !space_after -> refuse
```

- `@line_start` holds at offset 0 or right after a `\n`; `@input_start` only
  at offset 0. Parsed into `TokenDefinition::guard` (`TokenGuard`).
- `-> refuse` (`TransitionAction::Refuse`) must be a rule's only action.
- `if` conditions are `space_before`, `space_after` and `line_start`, each
  optionally negated with `!` and joined with `&&`
  (`ModeTransition::conditions`).
- `@column(…)` and `line_terminators:` are specified but rejected as not
  implemented yet. See `code/specs/LANG84-grammar-driven-versioned-frontends.md`
  (E1, E8) and the F10 amendment.

### Re-lexing rules: `relex:` (F12)

A `.grammar` file may end its rules with a section that tells the parser
to re-read a token in another lexer mode where the grammar expects a
different one:

```text
relex:
  SLASH from REGEX in mode div
  RBRACE from TEMPLATE_MIDDLE | TEMPLATE_TAIL in mode default
```

`parse_parser_grammar_with_relex` returns the grammar and the rules
(`relex::RelexRule`); `parse_parser_grammar` refuses a file with the
section rather than drop rules that change what the parser accepts.
`validate_relex_rules` and `cross_validate_relex` check the names against
the token grammar, and `compile_parser_grammar_with_relex` adds a
`relex_rules()` function to the generated module (output for a grammar
without the section is unchanged). Malformed lines, duplicates, `EOF` and
`LEX_ERROR`, and oversized sections are refused with line numbers. See
`code/specs/F12-parser-driven-lexical-goals.md` §3.

## Modules

- **`token_grammar`** — Parse `.tokens` files into `TokenGrammar` structs. Includes validation for duplicate names, invalid regex, and naming conventions.
- **`parser_grammar`** — Parse `.grammar` files (EBNF) into `ParserGrammar` structs using a hand-written recursive descent parser. Includes validation for undefined references, duplicates, and unreachable rules.
- **`cross_validator`** — Check that `.tokens` and `.grammar` files reference each other consistently.
- **`relex`** — The F12 `relex:` section: `RelexRule`, its parser and validators.

## Running tests

```bash
cargo test -p grammar-tools
```

# coding-adventures-ruby-lexer

Ruby lexer driven by a **TOML-encoded state machine**.  Phase 1 of
the multi-phase plan in
[code/specs/ruby-parser.md](../../../specs/ruby-parser.md).

## How it works

The state machine lives in [`ruby-1.8.lexer.states.toml`](./ruby-1.8.lexer.states.toml)
— a hand-authored TOML file using the
`state-machine-markup-deserializer/v1` schema.  It declares the
states (`data`, `ident_body`, `int_body`, `string_d_body`,
`comment_body`, the multi-character-operator peek states, etc.),
the transitions between them, and the **portable action verbs**
the runtime fires (`emit(<TokenName>)`, `append_text(current)`,
`clear_text`, `parse_error(<code>)`).

This crate:

1. Loads the TOML at build via `include_str!`.
2. Parses it through `state_machine_markup_deserializer::from_states_toml`.
3. Builds an `EffectfulStateMachine` from the typed definition.
4. Drives it character-by-character; on each step the engine
   returns a list of effect strings.  The action interpreter in
   this crate turns those into `lexer::token::Token` values.

```
ruby-1.8.lexer.states.toml   (source of truth, hand-authored)
     │
     ▼  state_machine_markup_deserializer::from_states_toml
StateMachineDefinition       (typed AST of the TOML)
     │
     ▼  state_machine::EffectfulStateMachine::from_definition
EffectfulStateMachine        (engine, runs states + transitions)
     │
     ▼  step()  → emits effect strings on every character
action interpreter (ruby-lexer/src/lib.rs)
     │
     ▼  Vec<Token>
ruby-parser consumes the tokens
```

## Phase 1 scope (what this crate covers today)

- Identifiers (keywords distinguished by the action interpreter)
- Integers (decimal only — `0x` / `0b` / `0o` arrive in a later phase)
- Strings (`"..."` and `'...'`) — no interpolation yet
- Line comments (`# ...`)
- Operators: `+`, `-`, `*`, `/`, `%`, `==`, `!=`, `<`, `>`, `<=`,
  `>=`, `=`, `!`, `&&`, `||`, `=>`, `**`
- Punctuation: `( ) [ ] { } , ; : :: .`
- Newlines emitted as `Newline` tokens (Ruby treats them as
  statement terminators)
- Method-name `?` / `!` suffixes (`empty?`, `save!`)

## Out of Phase 1 (later phases per
[ruby-parser.md](../../../specs/ruby-parser.md))

- Heredocs, `%w[]` / `%q{}` / `%r{}` percent literals
- String interpolation `"a#{expr}b"`
- Regex `/.../` (needs parser-feedback to disambiguate `f /x/`)
- Parser-driven local-variable lexing (Phase 2)
- Hash shorthand, lambdas, keyword args (later eras: 1.9.1+)

## LANG84 release token tables (grammar-driven replacement)

LANG84 replaces this hand-written lexer with per-release token grammars,
`code/grammars/ruby/ruby<release>.tokens`, run by the generic
`lexer::grammar_lexer::GrammarLexer`. The compiled tables live in
`src/_grammar.rs`, generated (never hand-edited) by

```sh
grammar-tools generate-rust-compiled-grammars ruby
```

and exposed as `coding_adventures_ruby_lexer::releases`:

```rust
use coding_adventures_ruby_lexer::releases;

assert!(releases::SUPPORTED_RELEASES.contains(&"3.3.6"));
let grammar = releases::token_grammar("3.3.6").unwrap(); // exact IDs only
assert!(releases::token_grammar("2.7.8").is_none());     // no pair yet
```

Releases with identical token files share one compiled module
(`releases::grammar_class`). Slice R0 (numbers, names, variables, keywords,
operators, comments, separators) is in place for 0.49, 0.50 and 3.3.5–3.3.7.
On 3.3.5–3.3.7, slice R1b adds `=begin`/`=end` and `__END__` (E1 line-start
skip patterns) and refuses every literal opener the pairs cannot lex.
`ruby-parser`'s `tokenize_ruby_at` / `parse_ruby_at` are the entry points
that apply budgets and typed errors. The state-machine lexer described above
is unchanged and still serves every existing caller until the later slices
reach parity (LANG84 phase 3.10).

## Budget and cost (#18814)

Source text is untrusted.  Every entry point refuses more than
`MAX_SOURCE_BYTES` (1 MiB — the most the parser's release API lets even a
trusted caller parse) before lexing any of it:

| entry point | over budget |
|-------------|-------------|
| `RubyLexer::push` | `Err(RubyLexError::Budget { .. })`; counts every call's bytes, and a refused call changes nothing |
| `tokenize_ruby_for_version` | `Err(RubyLexError::Budget { .. })`, checked before the era |
| `tokenize_ruby`, `tokenize_ruby_with_oracle` | `budget_refusal_tokens`: a synthetic `RUBY_LEX_BUDGET_EXCEEDED` token carrying the message, then `Eof` — fails closed, since no grammar matches it |
| `tokenize_ruby_diag` | the same tokens, plus one `lex-error:` diagnostic naming the budget |

Lexing is linear in the source: the state machine takes one step per
character, and every post-pass over the tokens (the era fusions `..`,
`0x1F`, `1.5e-3`, `>>=`, `+=`, `->`, `2r`, `&.`, the statement-end
marking, and the removal of heredoc tag names) is a single sweep.  The fusions compact the token vector in place
rather than calling `Vec::remove` once per fusion, which made them
quadratic until #18814 (80 000 lines of `a&.b` took ~153 s; they now take
~2 s in a debug build, and a whole megabyte ~6.5 s).

The engine is built with `without_trace()`: the lexer never reads a step
trace, so none is kept and engine memory does not grow with the source.

```rust
use coding_adventures_ruby_lexer::{tokenize_ruby_for_version, RubyLexError, MAX_SOURCE_BYTES};

let huge = " ".repeat(MAX_SOURCE_BYTES + 1);
assert!(matches!(
    tokenize_ruby_for_version(&huge, "3.3"),
    Err(RubyLexError::Budget { which: "source bytes", .. })
));
```

## Usage

```rust
use coding_adventures_ruby_lexer::{tokenize_ruby, RubyLexer};

// One-shot convenience.
let tokens = tokenize_ruby("def factorial(n)\n  n * factorial(n - 1)\nend\n");

// Or drive the lexer directly:
let mut lexer = RubyLexer::new("1.8").unwrap();
lexer.push("foo + 1").unwrap();
lexer.finish().unwrap();
let tokens = lexer.drain_tokens();
let diagnostics = lexer.diagnostics();  // non-fatal lex errors
```

## Adding a new Ruby version

1. Author a `ruby-<ver>.lexer.states.toml` at the crate root.
2. Wire it into `src/machine.rs::definition_for_version`.
3. Note the syntax additions in
   [`code/specs/ruby-version-evolution.md`](../../../specs/ruby-version-evolution.md).

## Tests

`cargo test -p coding-adventures-ruby-lexer` runs the unit suite,
including a factorial-program tokenization smoke test and several
operator-precision tests.

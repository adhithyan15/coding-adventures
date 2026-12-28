## Unreleased — a newline or `;` ends a statement before `-`, `+`, `(` and after a lone name or a `rescue` list (#18798)

- A keyword in method-name position (`5.then`, `obj&.do`, `A::begin`) no longer opens a statement, so `x = 5.then foo` ⏎ `bar` keeps `foo` as the call's argument instead of splitting after `then` (#18798 third review).

### Fixed (re-review of #18798)

- **A statement starts after an opener on the same line too.**  Step 4
  only ended a name or keyword that was first on its line, so `xs.each {
  |x| foo; bar }`, `wrap { yield; cleanup }`, `{ |x| next; bar }`, `begin
  foo; bar end`, `loop do foo; bar end`, `-> { foo; bar }`, `[1].each {
  puts; puts 2 }` and `if c then return; x end` silently read the second
  statement as the first one's argument.  One predicate,
  `opens_statement` (`{`, a block's closing `|`, `do`, `then`, `else`,
  `begin`, `ensure`, `rescue`, a step-2 `;`), now decides for lone names
  and the line-ending keywords alike.  Test
  `a_statement_starts_after_an_opener_on_the_same_line`.
- **`super` and `yield` end an expression**, so a `-`, `+`, `(` or `[`
  that starts the next line is a new statement (`x = super` ⏎ `-1` read
  as `super - 1`).  Test `super_and_yield_end_an_expression`.

### Fixed (security review of #18798)

- **A keyword that ends its line ends its argument list.**  `super`,
  `yield`, `return`, `break` and `next` take a paren-less argument list,
  and the lone-name rule only covered names: `super` ⏎ `puts "hi"` (the
  common `initialize` shape) read as `super(puts)` then `"hi"`, and since
  `;` became a line break, `super; setup` / `yield; foo` / `return; 42`
  read as `super(setup)` / `yield(foo)` / `return 42`.  Step 4 (now
  `ends_its_statement`) puts a synthetic `;` after such a keyword too:
  `super` wherever it ends a line (it can be a value, `x = super`) unless
  it is a method name (`obj.super`, `def super`, `:super`); the other four
  only where a statement starts.  Test
  `a_keyword_ending_its_line_ends_its_argument_list`.
- **The pass is linear.**  Each synthetic `;` was a `Vec::insert`, so the
  pass was O(tokens × insertions); `;`-in-block-parameters and
  closing-bar lookups were O(n × blocks).  The insertions are now spliced
  in by one rebuild (`insert_statement_ends`), the block-parameter ranges
  are walked with one pointer, the closing bars are a `HashSet`, and the
  bar search stops at the first unclosed `|`.  Test
  `many_statement_ends_lex_in_bounded_time` (200k lines, ~2 s for the whole
  lex in a debug build).

### Added

- **`mark_statement_ends`**, the lexer's last pass (after every era
  fusion, so a lambda arrow `->` is never a minus).  It replaces
  `tag_line_start_brackets` and runs four steps:
  1. a `;` between statements becomes a `Newline` token (value `;`), so
     `x = 1; puts x` and `def risky; raise "x"; rescue => e; 1; end` lex
     as the same programs on several lines (a `;` used to stop the
     parse).  The `;` that starts block-local names (`do |x; y|`) stays a
     `Semicolon`;
  2. a `rescue` line with no `=>` gets a synthetic `;` after its class
     list, or after a bare `rescue` (a trailing comma continues the list
     onto the next line);
  3. a `(`, `-` or `+` that starts a line after a complete expression is
     re-tagged `( line start` / `- line start` / `+ line start` (type
     kept), alongside the existing `[ line start`;
  4. a name alone on its line, where a statement starts, gets a synthetic
     `;` when the next line could be read as its argument.
- Constants `LINE_START_LPAREN`, `LINE_START_MINUS`, `LINE_START_PLUS`,
  `STATEMENT_END`; synthetic tokens carry `TOKEN_SYNTHETIC`.
- `source_spelling(token)`: what the source wrote for a token (`None` for a
  synthetic `;`, the bare character for a line-start tag), for tools that
  compare this lexer with another.

### Changed

- `ends_expression` counts a `Name` token only when it spells an
  identifier or a sigil variable: the operators the lexer leaves on `Name`
  tokens (`&&`, `||`, `=>`, `?`, `|`, `->`) do not end an expression, so
  `x = a &&` ⏎ `-b` is one expression.
- The `newline_is_significant` test expects the synthetic `;` in `a` ⏎ `b`.

Tests: `paren_and_signs_starting_a_statement_are_retagged`,
`paren_and_signs_that_continue_an_expression_are_left_alone`,
`a_name_alone_on_its_line_ends_its_statement`,
`a_rescue_line_without_a_binding_ends_with_a_semicolon`,
`a_semicolon_between_statements_is_a_line_break`,
`source_spelling_undoes_the_tags`.


## Unreleased — a modifier after a bare jump keyword (#18798)

- `tag_modifier_keywords` retags `if`/`unless`/`while`/`until` that follow a
  bare `return`, `break` or `next` on the same line, as Ruby reads them.
  `next if c` ⏎ `puts i` ⏎ `end` used to read the `if` as an `if` statement
  that was `next`'s argument.  Test
  `modifier_after_a_bare_jump_keyword_is_retagged`.


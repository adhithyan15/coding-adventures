---
category: Cryptography & security review
---

# A regex alternation whose branches overlap inside a repeat is exponential, so make the branches disjoint and gate it with hostile inputs

### What went wrong

24 token patterns had two ways to consume the same text inside a `*`:

- `"""([^"\\]|\\.|\n)*"""`: the negated class already matches a newline.
- `\$"([^"\\{]|\\.|\{\{|\}\})*"`: `}}` matches as one branch or two.

In a backtracking engine an unterminated literal costs 2^n. About forty bytes
could hang a Python, JavaScript or Ruby lexer. Rust `regex` is immune, so tests
on the Rust side never showed it.

### What to do

- Make branches disjoint (`[^"\\\n]|\\.|\n`). Do not just delete the `\n`
  branch: in Haskell's `regex-tdfa` (newline-sensitive by default) a negated
  class does **not** match a newline, so that changes what is accepted.
- Check every engine that ships the pattern. The Lua lexers translate a regex
  into a Lua pattern and drop optional groups, so a rewrite that is equivalent
  in PCRE can be wrong there.
- `code/scripts/token_regex_redos.py` runs every `.tokens` regex against
  hostile inputs. It is local only (CI does not run it), so run it before
  pushing any change to `code/grammars/**/*.tokens` or to a checked-in copy of
  a grammar inside a lexer package (about 20 s). It does not scan hand-written
  lexer or preprocessor regexes, so review those by hand:

  ```sh
  python3 code/scripts/token_regex_redos.py
  ```

- A `.tokens` fix must also reach the checked-in generated copies; `git grep`
  for the pattern in each language's escaping.

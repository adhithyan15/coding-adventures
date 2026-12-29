---
category: Rust
---

# Widening what a lexer accepts sends new bytes into downstream code that slices strings by index

**What happened.** #23118 made the CSS lexer accept non-ASCII identifiers.
Two panics in `html-to-layout` that had been unreachable became reachable at
once: `parse_hex_color` sliced `#é1` (three bytes) as three hex digits, and the
`content:` scanner ended a slice one byte inside `é`. Both showed up only
because the lexer's hostile corpus was also run through the whole cascade.

**Do differently.** When a tokenizer's accepted alphabet grows, treat every
consumer of its token values as taking new input. Run the corpus, including
multi-byte pieces, through the consumer and not only the lexer, and look for
`&s[a..b]` whose offsets are counted in bytes.

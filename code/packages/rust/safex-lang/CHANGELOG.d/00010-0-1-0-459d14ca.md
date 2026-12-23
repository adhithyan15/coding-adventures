## 0.1.0

SafeX milestone M4: the source front end.

- `code/grammars/safex/safex.tokens` and `safex.grammar`, lexed and parsed by
  the shared grammar toolchain; no hand-written lexer or parser.
- A typed tree with byte spans, the language rules of SAFEX20 §4 and §7.3,
  lowering to the `safex-vm` IR, `explain`, and a canonical printer.
- Constructs the VM build cannot run are refused with `SFX-NYI-001`.
- Lexical safety: invisible, bidi and format characters and controls are
  refused; mixed-script and look-alike literals warn.
- Limits on source size (64 KiB), token count and nesting depth (32), the
  last measured before the recursive parser runs.
- Tests: every diagnostic code but the internal one, hostile inputs, two
  seeded generator laws (12,000 cases each), a layering check with a negative
  control, and the `parse_source` fuzz target.

No safety claim is live: see SAFEX21 §12.

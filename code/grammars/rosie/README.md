# Rosie R0a canonical syntax pair

This pair recognizes a single quoted literal or explicit nonempty raw brace
groups containing literal/raw children. `OTHER` preserves unsupported source for
the full-input refusal. Printable-ASCII data, escape decoding and limits belong
to the bounded wrapper after shared recognition.

Parentheses and ambient unbraced sequences have cooked semantics in Rosie and
are outside R0a. These grammar files must not be treated as full RPL syntax or
as a regex grammar. See [SAFEX28 section 2.1](../../specs/SAFEX28-rosie-frontend.md)
and the [wrapper/companion ledger](../../packages/rust/safex-rosie/README.md).

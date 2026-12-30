# Pomsky P0a canonical syntax pair

`pomsky.tokens` and `pomsky.grammar` recognize quoted literal sequences only,
using the repository grammar toolchain. They do not encode full Pomsky or regex
semantics. The entry rule requires at least one literal and complete input.
`OTHER` keeps unsupported text visible to that check.

See [SAFEX27 §2.1](../../specs/SAFEX27-pomsky-frontend.md#21-first-delivery-slice-p0a-syntax-only)
and the [consumer/companion ledger](../../packages/rust/safex-pomsky/README.md)
for pinned syntax sources, projections, independent fixtures, limits and regeneration.

All three pairs end a source at an unclosed quote: `UNTERMINATED` takes the
rest, and no grammar rule accepts it. Without it every later quote restarted a
failing scan to the end of the source, which made lexing quadratic. A token
pattern that can fail after a long scan, followed by a one-byte fallback, has
this shape and needs such a token.

The separate `pomsky-cpu.tokens` / `pomsky-cpu.grammar` pair describes P0c flat
literal/positive-ASCII-set atoms for checked CPU lowering. It does not widen the
P0a syntax-only pair. ASCII membership, strict range endpoints, global budgets
and checked execution are semantic obligations of SAFEX27 §2.3, not grammar
acceptance certificates. Native projections are checked against grammar-tools.

The separate `pomsky-choice.tokens` / `pomsky-choice.grammar` pair is the opt-in
P0d profile: recursive explicit groups, literal/set sequence and parenthesized
choices. The Rust consumer regenerates `_choice_tokens.rs` and
`_choice_grammar.rs` with grammar-tools and checks exact projection identity.
Its independent `p0d-syntax.json` ledger binds selected upstream sources and
authored nested/group/Unicode byte ranges. Equal positive arm widths, CR-data
refusal, global budgets and checked VM admission are semantic consumer checks.
The two earlier pairs and their consumer profiles remain unchanged.

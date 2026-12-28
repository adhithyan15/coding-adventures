# Pomsky P0a canonical syntax pair

`pomsky.tokens` and `pomsky.grammar` recognize quoted literal sequences only,
using the repository grammar toolchain. They do not encode full Pomsky or regex
semantics. The entry rule requires at least one literal and complete input.
`OTHER` keeps unsupported text visible to that check.

See [SAFEX27 §2.1](../../specs/SAFEX27-pomsky-frontend.md#21-first-delivery-slice-p0a-syntax-only)
and the [consumer/companion ledger](../../packages/rust/safex-pomsky/README.md)
for pinned syntax sources, projections, independent fixtures, limits and regeneration.

The separate `pomsky-cpu.tokens` / `pomsky-cpu.grammar` pair describes P0c flat
literal/positive-ASCII-set atoms for checked CPU lowering. It does not widen the
P0a syntax-only pair. ASCII membership, strict range endpoints, global budgets
and checked execution are semantic obligations of SAFEX27 §2.3, not grammar
acceptance certificates. Native projections are checked against grammar-tools.

# Pomsky P0a canonical syntax pair

`pomsky.tokens` and `pomsky.grammar` recognize quoted literal sequences only,
using the repository grammar toolchain. They do not encode full Pomsky or regex
semantics. The entry rule requires at least one literal and complete input.
`OTHER` keeps unsupported text visible to that check.

See [SAFEX27 §2.1](../../specs/SAFEX27-pomsky-frontend.md#21-first-delivery-slice-p0a-syntax-only)
and the [consumer/companion ledger](../../packages/rust/safex-pomsky/README.md)
for pinned syntax sources, projections, independent fixtures, limits and regeneration.

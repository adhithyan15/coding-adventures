# mosaic-kernel-text

The contract of the kernel primitives `Text` and `Heading` (UI97 brick 4).

Contract: [`mosaic-kernel-text.warrant`](mosaic-kernel-text.warrant).
Implementation: [`mosaic-kit`](../../../packages/rust/mosaic-kit/README.md) and
[`mosaic-semantics`](../../../packages/rust/mosaic-semantics/README.md).
Showcase: MosaicBook, Kernel / Text and Kernel / Heading.

**Checked today:** the `v1` part of the file parses and type-checks (the
repository's Warrant sweep).
**Not checked:** the `--|` interface lines, which are proposed syntax (VER38
section 3), and the examples and claims against the crates. No evidence harness
is bound; the crates' own tests carry the evidence:

| Promise | Test |
|---|---|
| accessible name equals drawn text | `mosaic-kit-fake/tests/text.rs` (property, with a failing kit as its control) |
| cleaned, capped, tagged | `mosaic-kit/tests/shown_text.rs`, `text_fuzz.rs` |
| allocation cap | `mosaic-kit/tests/shown_text.rs` |
| levels 1 to 3 | `mosaic-semantics/tests/properties.rs` (every `u8`) |
| empty text, skipped levels | `mosaic-a11y-check/tests/checker.rs` |

One file covers both primitives: they differ only in the role and the level.

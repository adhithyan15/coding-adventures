# mosaic-kernel-containers

The contract of the kernel primitives `Column`, `Row` and `Group` (UI97
brick 5).

Contract:
[`mosaic-kernel-containers.warrant`](mosaic-kernel-containers.warrant).
Implementation: [`mosaic-kit`](../../../packages/rust/mosaic-kit/README.md) and
[`mosaic-semantics`](../../../packages/rust/mosaic-semantics/README.md).
Showcase: MosaicBook, Kernel / Column, Kernel / Row and Kernel / Group.

**Checked today:** the `v1` part of the file parses and type-checks (the
repository's Warrant sweep).
**Not checked:** the `--|` interface lines, which are proposed syntax (VER38
section 3), and the examples and claims against the crates. No evidence harness
is bound; the crates' own tests carry the evidence:

| Promise | Test |
|---|---|
| reading order equals insertion order | `mosaic-kit-fake/tests/containers.rs` (property, with a reordering kit as its control) |
| the three caps, at and one over | `mosaic-kit/tests/containers.rs` |
| what fits can be mounted | `mosaic-kit-fake/tests/containers.rs` (deepest tree on a small stack) |
| a named group's start and end | `mosaic-a11y-check/tests/reader.rs` |
| empty, unnamed-by-loss and too deep | `mosaic-a11y-check/tests/checker.rs` |
| every action is out of grant | `mosaic-agent/tests/containers.rs` |

One file covers the three primitives: they share the children and the bounds
and differ only in layout and in whether there may be a name.

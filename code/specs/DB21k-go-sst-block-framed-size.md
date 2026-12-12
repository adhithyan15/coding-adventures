# DB21k — Report a checked SST payload-plus-trailer length

Expose FramedSize(payloadBytes uint64) (uint64, error) from the existing
standalone Go SST block trailer package. Return the size of the opaque
payload plus the five-byte uncompressed trailer. The payload length may be
zero through the current 1 MiB limit, inclusive. An oversized length returns
zero and the existing typed ErrPayloadTooLarge, before performing addition.

The operation inspects no buffers, performs no allocation or I/O, and can
be used before narrowing a size for a bounded file operation. Reuse the
same size rule from Encode while preserving its result bytes, existing
Decode error precedence, and the standalone CRC-only package dependency.

Verify exact size against decoded and encoded representative blocks,
including empty and maximum. Check the largest unsigned input and edge
values before/after the width limit on native and 32-bit. Retain fuzz,
negative controls, both build recipes, race, vet, Windows compilation,
portable fixture evidence and the unchanged affected dependency graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846

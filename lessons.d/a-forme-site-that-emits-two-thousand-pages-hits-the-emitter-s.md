---
category: TypeScript / JavaScript
---

# A Forme site that emits two thousand pages hits the emitter's 32 MiB content cap before any other limit, so page bytes are a build constraint, not only a Lighthouse one

Generating a page for every package (PF-020b, 2,073 pages) produced 33.8 MB of
HTML on the first render, and `forme-emit-site-fs` refused it:
`site page content exceeds the 33554432-byte UTF-8 limit`. The cap
(`MAX_SITE_CONTENT_BYTES`, 32 MiB) is a hard-coded safety limit, not a
configuration option, so the only fix available to a site is smaller pages.

What worked, in order of bytes saved per page: group rows that say the same thing
(lanes with identical floor-check results or dependency order share one table
row), drop boilerplate sentences and the repeated legend, leave out the Open Graph
tags on generated pages, and shorten markup (`<section aria-labelledby>` carrying
one id). The 2,073 pages went from 14.9 KB to 12.3 KB median and the site to
28.7 MB. Relative links would have saved more, but the link checker refuses them.

Two more costs scale with the same bytes. Forme hashes every page with a BLAKE2b
written in TypeScript (about 1 MB/s), so a clean build went from 16 s to 60 s, and
an unchanged rebuild is no faster, because the emit stage hashes everything again.
And a README that quotes the literal text `forme-asset:` is refused by the emitter
as a malformed placeholder; neutralise the colon (`&#58;`) in generated text.

Do differently: before generating pages from data, sum the bytes (render once in a
script) and compare with the cap and with about 1 MB/s of hashing. Keep a
generated page under about 12 KB on average and expect headroom of only a few
hundred more pages. A configurable cap, and a native BLAKE2b, are the real fixes.

---
category: Rust
---

# A memory bound must never shorten a value the page will send back

Bounding what the browser projections copy first cut long text to a prefix
everywhere, values included. A form would then submit something the page never
held, with only a diagnostic nobody had to read.

Decide for each field whether it is shown or sent back. Shown text may be a
prefix. A value is shared (one handle per node) or whole, or else explicitly
unavailable, and the code that sends it must refuse. Test it end to end with
the budget already spent.

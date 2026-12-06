### Fixed: bounded font-declaration scanning (#20430)

The loader and glyph wrapper reader now share one forward-only static fontspec
scanner. It handles comments, escaped symbols and grouped options, and refuses
malformed declarations instead of repeatedly scanning their suffixes or
silently returning a clean inventory. Glyph reports explicitly retain referenced
fonts whose coverage is unmeasured.

Validation: TypeScript build; 46 scanner/glyph tests; deterministic inspection
bounds through both production callers, retaining the original 32,000-head
hostile cases; 100% scanner line coverage and 98.06% across the scanner/glyph
modules. All 23 real book font/wrapper inventories match the captured baseline;
actual glyph gaps and unmeasured font uses remain zero.

### VER35dz: decode bounded raw coverage filename strings

Added a pure original-ELF-byte filename table decoder atop unchanged raw
envelopes. Preflight canonical unsigned prefixes, exact wire sizes and all
per-unit/aggregate count and decoded-byte budgets before decompression.
Bounded zlib output requires exact size/stream completion without trailing
or dictionary input; literal tables are exact too. Retain raw UTF8 labels,
including empty/duplicate values, without path normalization or authority.
Frozen original/derived identities and direct actual/combined-limit controls
preserve unqualified source/reference/region/origin/effect/eligibility states.
No native execution/parser, new executor/store/provider, registry/key/account/
F13 or package qualification operation.

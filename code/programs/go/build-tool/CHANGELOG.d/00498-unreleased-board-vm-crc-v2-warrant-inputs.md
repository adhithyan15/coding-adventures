## Unreleased — Board VM CRC v2 Warrant inputs (BVM11c)

- Registers the neutral `board-vm-crc` Warrant adopter and v2 fixture so edits to
  the spec or any fixture file select both `rust/warrant-corpus-gen` and
  `python/warrant-oracle`.
- Routes the Python CRC reference checker only to `python/warrant-oracle`, and
  the shared process supervisor to `python/warrant-oracle` alongside its
  existing `rust/warrant-grammar` consumer; the Warrant document selects both
  packages as well as the corpus consumers.
- Extends the exact-path tests for fixture artifacts, language filters, and
  lookalike paths. No native lane binding is introduced.

# Changelog

All notable changes to `tilemap-chunk2d` will be documented in this file.

## [0.1.0] - 2026-12-24

### Added
- `ChunkedTilemap` fixed-capacity (`1..=64`) 2D `16x16` (`CHUNK_AREA = 256`) chunked tilemap arena with deterministic slot lookup, load/unload, `u64` `dirty_mask` tracking (`mark_dirty`, `mark_clean`, `clear_dirty`, `dirty_chunks`), and Euclidean `world_to_chunk_local` mapping.
- `TileCell { tile_id: u16, flags: u8, variant: u8 }` and cross-chunk pure-integer 4-bit cardinal (`autotile_mask4`) and 8-bit Wang/blob corner-gated (`autotile_mask8`) neighbor bitmasking using checked arithmetic.
- Zero-allocation viewport-clipped `emit_visible_tiles` lowering non-empty visible tiles into `game-render-list::RenderList` as `DrawCommand::TileSpan` in canonical `(chunk_y, chunk_x)` order.
- Bounded canonical little-endian `GTM1` chunk codec (`encode_chunk` / `decode_chunk`) with automatic RLE/raw selection, `SHA-256` trailer verification, atomic destination preservation on decode error, and deterministic `map_digest()` `SHA-256`.
- Warrant contract `code/specs/tilemap-chunk2d.warrant`, `assurance-profile.json`, `assurance_report.json`, `required_capabilities.json` (`"capabilities": []`), `effect_certificate.json` (`proved`), and conformance/hostile-input/TAP-14 microbenchmark/runtime-capability test suites.

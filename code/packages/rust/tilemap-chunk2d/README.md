# `tilemap-chunk2d` (`ITEM-44`)

Pure Tier 0, zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% pure-integer deterministic 2D chunked tilemap arena, cross-chunk autotiling, viewport-clipped `DrawCommand::TileSpan` emission into `game-render-list::RenderList`, and canonical `GTM1` binary chunk codec.

## Capabilities

1. **Fixed-Capacity Deterministic Chunk Arena (`MAX_CHUNKS = 64`, `CHUNK_DIM = 16`, `CHUNK_AREA = 256`)**:
   - Euclidean `world_to_chunk_local(wx, wy)` mapping for signed `i32` world coordinates.
   - `TileCell { tile_id: u16, flags: u8, variant: u8 }` (`tile_id == 0` is empty).
   - `u64` `dirty_mask` tracking (`is_dirty`, `mark_dirty`, `mark_clean`, `clear_dirty`, `dirty_chunks`).
2. **Cross-Chunk Pure-Integer Autotiling**:
   - `autotile_mask4(wx, wy, match_tile_id)` (`N=1, E=2, S=4, W=8`).
   - `autotile_mask8(wx, wy, match_tile_id)` (8-bit Wang/blob mask with corner gating).
3. **Viewport-Clipped Render Emission (`0 B` heap allocation)**:
   - `emit_visible_tiles(&self, &mut RenderList, &EmitParams)` clips loaded chunks against integer pixel viewport bounds in `i64` and emits `DrawCommand::TileSpan` in canonical `(chunk_y, chunk_x)` order.
4. **Canonical `GTM1` Binary Codec & `map_digest()`**:
   - `encode_chunk` / `decode_chunk` with `GTM1` header, automatic RLE/raw payload (`<= 1024 B`), trailing `SHA-256` checksum, and atomic destination preservation on any decode error.
   - `map_digest()` computes a canonical `(chunk_y, chunk_x)`-ordered `SHA-256` over all loaded chunks.

## Verification

```powershell
cargo +1.100.0 fmt -p tilemap-chunk2d -- --check
cargo +1.100.0 clippy --locked -p tilemap-chunk2d --all-targets -- -D warnings
cargo +1.100.0 test --locked -p tilemap-chunk2d --release
```

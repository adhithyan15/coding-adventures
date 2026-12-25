# game-asset-pack (`GBL-055` / `ITEM-33`)

Pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% pure-integer/byte deterministic portable asset identity, canonical relative path validation, and bounded `GAP1` binary pack codec built over `coding_adventures_sha256`.

---

## Overview

1. **Content-Addressed Identity & Strict Path Validation (`AssetId`, `AssetKind`, `validate_asset_path`):**
   - `AssetKind`: `Tilemap = 1`, `SpriteSheet = 2`, `Palette = 3`, `AudioPatch = 4`, `LevelData = 5`, `ShaderOrScript = 6`, `BinaryBlob = 7`.
   - `AssetId([u8; 32])`: FIPS 180-4 SHA-256 over canonical domain tag + `kind` + length-prefixed `path` + length-prefixed `payload`.
   - `validate_asset_path(&str)` enforces `1..=128` lowercase ASCII `[a-z0-9._/-]` bytes and rejects leading/trailing `/`, `//`, `.` and `..` traversal segments (`CWE-22`), `\`, `:`, NUL, control characters, uppercase, and non-ASCII.
2. **Bounded `AssetPack` & Canonical `GAP1` Wire Codec (`encode`, `decode`):**
   - Caller-configured capacity bounded by `MAX_ASSETS = 1_024`, `MAX_PAYLOAD_BYTES = 1_048_576` (1 MiB), and `MAX_WIRE_BYTES = 1_222_704`.
   - Inline `[u8; 128]` path storage and pre-allocated contiguous payload buffer: `clear`, `insert`, `get_by_path`, `get_by_id`, `encode`, and `decode` perform **0 B** of heap allocation.
   - Canonical path-sorted manifest + sorted contiguous payload layout ensures bit-identical `GAP1` output regardless of insertion order.
   - Two-pass `decode` validates trailing pack SHA-256, header bounds, path safety, strict canonical sort order, checked `offset + len` (`CWE-190`), non-overlapping packed offsets, and every entry's `AssetId` before touching `dest`, preserving `dest` atomically on any `Err`.

---

## Usage

```rust
use game_asset_pack::{decode, encode, validate_asset_path, AssetKind, AssetPack};

validate_asset_path("tiles/overworld.tmx")?;

let mut pack = AssetPack::new(16, 4096)?;
let tile_id = pack.insert(AssetKind::Tilemap, "tiles/overworld.tmx", b"\x01\x02\x03\x04")?;
let pal_id = pack.insert(AssetKind::Palette, "palettes/day.pal", b"\xFF\x00\xAA")?;

assert_eq!(pack.get_by_path("tiles/overworld.tmx").unwrap().id(), tile_id);
assert_eq!(pack.get_by_id(&pal_id).unwrap().path(), "palettes/day.pal");

let mut wire = vec![0u8; pack.encoded_size()?];
let written = encode(&pack, &mut wire)?;

let mut decoded = AssetPack::new(16, 4096)?;
decode(&wire[..written], &mut decoded)?;
assert_eq!(decoded, pack);
# Ok::<(), game_asset_pack::AssetError>(())
```

---

## Verification

```text
cargo fmt -p game-asset-pack -- --check
cargo clippy --locked -p game-asset-pack --all-targets -- -D warnings
cargo test --locked -p game-asset-pack
cargo test --locked -p game-asset-pack --release
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```

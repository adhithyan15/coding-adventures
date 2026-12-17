# game-replay-checkpoint (`GBL-051` / `ITEM-30`)

Pure Tier 0 (`"capabilities": []`), 100% pure-integer, zero-allocation-hot-loop deterministic replay log, versioned binary wire codec (`GRC1` v1), and SHA-256-integrity checkpoint ring built over `game-input-frame` (`GBL-050`), `game-clock` (`GAME10`), and `coding_adventures_sha256`.

## Architectural Guarantees

- **`CAP001` / `CAP002`**: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero ambient OS capabilities (`"capabilities": []`), and zero third-party dependencies.
- **100% Pure Integer**: Zero floating-point operations or `libm` dependencies anywhere in the crate.
- **Zero Hot-Loop Heap Allocation (`VER07`)**: `ReplayLog` (`push_frame`, `get_frame`, `frames_for_tick`, `clear_reset`), `encode_replay_into`, `decode_replay_into`, and `CheckpointStore` (`save_checkpoint`, `load_checkpoint_into`, `latest_at_or_before`, `verify_checkpoint`, `truncate_after`, `clear_reset`) all perform `0` bytes of heap allocation after initialization.
- **Tamper-Evident Binary Wire Codec (`CWE-345` / `CWE-20` / `CWE-400`)**:
  - Strict little-endian `GRC1` v1 wire format bounded to `95..=4_194_304` bytes (`MAX_WIRE_BYTES = 4 MiB`).
  - Trailing 32-byte FIPS 180-4 SHA-256 checksum verified before parsing payload fields.
  - Rejects truncated inputs, trailing garbage, invalid magic/version, out-of-bounds `fixed_dt_ns` or `max_players`, invalid axis values (`-32768`), non-monotonic ticks, duplicate `(tick, player_id)` entries, and capacity overflows—atomically leaving destination logs and buffers untouched on `Err`.
- **SHA-256-Sealed Checkpoint Ring**:
  - Pre-allocated flat ring buffer (`<= MAX_CHECKPOINTS = 64` slots, `<= MAX_CHECKPOINT_BYTES = 262_144` bytes per slot).
  - Every `load_checkpoint_into` verifies the stored SHA-256 digest before copying and leaves `out_buf` untouched if corrupted or undersized.
  - Exposes `latest_at_or_before` for deterministic rollback/seek and `verify_desync` for constant-time digest verification.

## Usage Example

```rust
use game_clock::GameClockConfig;
use game_replay_checkpoint::{
    decode_replay_into, encode_replay_into, hash_bytes_sha256, verify_desync,
    CheckpointStore, ReplayFrame, ReplayHeader, ReplayLog, AXIS_COUNT,
};

let clock_cfg = GameClockConfig::standard_60hz();
let init_sha = hash_bytes_sha256(b"initial-world-state").unwrap();
let header = ReplayHeader::from_clock_config(1, 42, &clock_cfg, 2, init_sha).unwrap();

let mut log = ReplayLog::new(header, 128).unwrap();
let frame = ReplayFrame::new(0, 1, 0b101, [0; AXIS_COUNT], Some(init_sha)).unwrap();
log.push_frame(frame).unwrap();

let mut wire = vec![0u8; log.encoded_size().unwrap()];
let n = encode_replay_into(&log, &mut wire).unwrap();

let mut decoded = ReplayLog::new(header, 128).unwrap();
decode_replay_into(&wire[..n], &mut decoded).unwrap();
assert_eq!(decoded, log);

let mut ckpts = CheckpointStore::new(8, 256).unwrap();
let slot = ckpts.save_checkpoint(0, b"snapshot-0").unwrap();
let mut out = [0u8; 256];
let info = ckpts.load_checkpoint_into(slot, &mut out).unwrap();
verify_desync(&info.payload_sha256, &hash_bytes_sha256(&out[..info.payload_len]).unwrap()).unwrap();
```

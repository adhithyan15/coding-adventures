# save2d-slot-codec

Pure, deterministic, 100% pure-integer (zero `f32`/`f64`/`libm`), zero-heap-allocation-hot-path multi-slot 2D save-game codec (`GSS1` / `GSB1`) with schema versioning, FIPS 180-4 SHA-256 authentication, and atomic slot preservation (`ITEM-43`).

---

## Overview

1. **Bounded Pre-Allocated `SaveBank`:**
   - Caller-configured `slot_cap` in `1..=MAX_SLOTS` (`16`, `CWE-400`) and `max_payload_bytes` in `1..=MAX_SLOT_PAYLOAD` (`65_536` = 64 KiB, `CWE-400`).
   - Fixed inline `SlotMeta` array (`slot_id`, `occupied`, `schema_version`, `playtime_ticks`, `save_seq`, `FixedLabel`, `payload_len`, `payload_digest`).
   - `FixedLabel` enforces `<= 32` printable ASCII bytes (`0x20..=0x7E`, `CWE-117` safe).
   - `write_slot`, `read_slot`, `delete_slot`, `copy_slot`, `bank_digest`, `encode_slot`, `encode_bank`, and `decode_bank` perform **0 B** of heap allocation after `SaveBank::new`.
2. **Canonical `GSS1` & `GSB1` Wire Codecs:**
   - `GSS1` (little-endian): `b"GSS1"`, `wire_version = 1`, `slot_id`, `schema_version`, `playtime_ticks`, `save_seq`, `label_len`, `label_bytes`, `payload_len`, `payload_bytes`, trailing 32-byte SHA-256 digest.
   - `GSB1` (little-endian): `b"GSB1"`, `wire_version = 1`, `slot_cap`, `max_payload_bytes`, `occupied_mask: u16`, ascending occupied slot records, trailing 32-byte bank SHA-256 digest.
   - **Atomic Destination Preservation:** Any error in `decode_slot`, `decode_bank`, `write_slot`, or `copy_slot` leaves the destination `SaveBank` or caller output slice 100% untouched.
3. **Schema Versioning & Pure-Integer Migration:**
   - `SchemaRange::new(min_supported, current)` rejects too-old or future schemas with `SaveError::UnsupportedSchemaVersion`.
   - `decode_slot_with_migration` and `decode_bank_with_migration` invoke a caller-supplied `SaveMigration` / `MigrationFn` hook when `schema_version < current`.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; no filesystem, network, clock, process, environment, or threading access.
- **`CAP002` (Zero Unsafe & Zero Floats):** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, and 100% pure integer arithmetic.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.

---

## Usage

```rust
use save2d_slot_codec::{
    decode_slot, FixedLabel, SaveBank, SchemaRange,
};

let mut bank = SaveBank::new(4, 1024)?;
let label = FixedLabel::from_ascii_str("Slot 1 - Forest")?;
bank.write_slot(0, 1, 12_345, 7, &label, b"player_x=120;hp=100")?;

let mut wire = vec![0_u8; bank.encoded_slot_len(0)?];
let written = bank.encode_slot(0, &mut wire)?;

let mut decoded_payload = [0_u8; 1024];
let meta = decode_slot(&wire[..written], SchemaRange::exact(1)?, &mut decoded_payload)?;
assert_eq!(meta.label.as_str(), "Slot 1 - Forest");
assert_eq!(&decoded_payload[..meta.payload_len as usize], b"player_x=120;hp=100");
# Ok::<(), save2d_slot_codec::SaveError>(())
```

---

## Testing

```text
cargo fmt -p save2d-slot-codec -- --check
cargo clippy --locked -p save2d-slot-codec --all-targets -- -D warnings
cargo test --locked -p save2d-slot-codec --release
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```

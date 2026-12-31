# inventory-loot2d (ITEM-49)

Pure Tier 0 deterministic, 100% integer, zero-heap-allocation fixed-capacity 2D game inventory, equipment stat aggregation, weighted loot table, and canonical `GIL1` SHA-256 snapshot codec.

## Architecture

- **Pure Tier 0 Rust**: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero floating-point (`f32`/`f64`/`libm`), zero panics/unwraps, zero ambient capabilities (`capabilities: []`), and `0 B` heap allocation on all hot paths.
- **Fixed-Capacity Inventory (`Inventory`)**:
  - `MAX_SLOTS = 32` bag slots (`ItemStack { item_id: u16, qty: u16 }` with `qty > 0` invariant).
  - `MAX_EQUIP_SLOTS = 8` equipment slots (`EquipSlot`).
  - `MAX_ITEM_DEFS = 64` registered item definitions (`ItemDef`).
  - Atomic `add_item`, `remove_item`, `split_or_move_slot`, `equip`, `unequip`, and overflow-safe `total_stat_bonuses`.
  - `PartialEq` / `Eq` compares live definitions, live bag slots, and live equipment slots only.
- **Deterministic Weighted Loot (`LootTable`)**:
  - `MAX_LOOT_ENTRIES = 32` entries (`LootEntry { item_id, weight, min_qty, max_qty }`).
  - Checked total weight accumulation (`CWE-369` zero-weight / empty-table rejection) and deterministic `roll_loot(seed, roll_index)` via SplitMix64.
- **Canonical `GIL1` Snapshot Codec & SHA-256 Digest**:
  - `encode_inventory`, `decode_inventory` (atomic destination preservation on any error), `from_snapshot`, and `inventory_digest()` (`[u8; 32]` via `coding_adventures_sha256`).

## Usage

```rust
use inventory_loot2d::{
    encode_inventory, from_snapshot, EquipSlot, Inventory, ItemDef, LootEntry, LootTable,
    MAX_SNAPSHOT_BYTES,
};

let mut inv = Inventory::new();
inv.register_item(ItemDef {
    id: 1,
    max_stack: 1,
    equip_slot: Some(EquipSlot::Weapon),
    atk_bonus: 12,
    def_bonus: 0,
    spd_bonus: 2,
}).unwrap();

inv.add_item(1, 1).unwrap();
inv.equip(0).unwrap();
let bonuses = inv.total_stat_bonuses().unwrap();
assert_eq!(bonuses.atk, 12);

let mut table = LootTable::new();
table.add_entry(LootEntry { item_id: 1, weight: 100, min_qty: 1, max_qty: 1 }).unwrap();
let drop = table.roll_loot(42, 0).unwrap();
assert_eq!(drop.item_id, 1);

let mut buf = [0_u8; MAX_SNAPSHOT_BYTES];
let len = encode_inventory(&inv, &mut buf).unwrap();
let restored = from_snapshot(&buf[..len]).unwrap();
assert_eq!(inv, restored);
```

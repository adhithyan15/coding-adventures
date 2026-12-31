//! Runtime capability conformance gate (`VER08b`) for `inventory-loot2d`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates the `Inventory`, `LootTable`, and `GIL1` snapshot buffer during
//! Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use inventory_loot2d::{
    decode_inventory, encode_inventory, validate_equip_slot_index, validate_loot_weight,
    validate_max_stack, validate_qty, validate_qty_range, validate_slot_index, EquipSlot,
    Inventory, InventoryError, ItemDef, LootEntry, LootTable, StatBonuses, MAX_EQUIP_SLOTS,
    MAX_SLOTS, MAX_SNAPSHOT_BYTES,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let mut inv = Inventory::new();
    inv.register_item(ItemDef {
        id: 1,
        max_stack: 10,
        equip_slot: None,
        atk_bonus: 0,
        def_bonus: 0,
        spd_bonus: 0,
    })
    .expect("reg 1");
    inv.register_item(ItemDef {
        id: 2,
        max_stack: 1,
        equip_slot: Some(EquipSlot::Weapon),
        atk_bonus: 12,
        def_bonus: 1,
        spd_bonus: 3,
    })
    .expect("reg 2");

    let table = LootTable::from_entries(&[LootEntry {
        item_id: 1,
        weight: 10,
        min_qty: 1,
        max_qty: 3,
    }])
    .expect("table");

    let mut dst = Inventory::new();
    let mut buf = [0_u8; MAX_SNAPSHOT_BYTES];

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_slot_index(0).is_ok()
            && validate_slot_index(MAX_SLOTS) == Err(InventoryError::InvalidSlot)
            && validate_equip_slot_index(MAX_EQUIP_SLOTS - 1).is_ok()
            && validate_equip_slot_index(MAX_EQUIP_SLOTS) == Err(InventoryError::InvalidEquipSlot)
            && validate_max_stack(0) == Err(InventoryError::InvalidMaxStack)
            && validate_qty(0) == Err(InventoryError::InvalidQuantity)
            && validate_qty_range(2, 1) == Err(InventoryError::InvalidQuantityRange)
            && validate_loot_weight(0) == Err(InventoryError::InvalidWeight);
        checks.push(check("warrant contract validators", validators_ok));

        let inv_ok = inv.add_item(1, 5).is_ok()
            && inv.add_item(2, 1).is_ok()
            && inv.equip(1).is_ok()
            && inv.total_stat_bonuses()
                == Ok(StatBonuses {
                    atk: 12,
                    def: 1,
                    spd: 3,
                })
            && table.roll_loot(42, 0).is_ok();
        checks.push(check("inventory + equip + loot roll zero-alloc", inv_ok));

        let snap_ok = match encode_inventory(&inv, &mut buf) {
            Ok(len) => {
                decode_inventory(&buf[..len], &mut dst).is_ok()
                    && dst == inv
                    && dst.inventory_digest() != [0_u8; 32]
            }
            Err(_) => false,
        };
        checks.push(check("GIL1 snapshot + sha256 digest zero-alloc", snap_ok));

        let hostile_ok = inv.remove_item(1, 99) == Err(InventoryError::InsufficientItems);
        checks.push(check("hostile input bounds enforced", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/inventory-loot2d",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}

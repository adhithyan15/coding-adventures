//! Conformance test suite for `inventory-loot2d` (ITEM-49).

#![forbid(unsafe_code)]

use inventory_loot2d::{
    encode_inventory, from_snapshot, validate_equip_slot_index, validate_loot_weight,
    validate_max_stack, validate_qty, validate_qty_range, validate_slot_index, EquipSlot,
    Inventory, InventoryError, ItemDef, ItemStack, LootEntry, LootTable, StatBonuses,
    MAX_EQUIP_SLOTS, MAX_ITEM_DEFS, MAX_LOOT_ENTRIES, MAX_SLOTS, MAX_SNAPSHOT_BYTES,
};

fn sword_def(id: u16) -> ItemDef {
    ItemDef {
        id,
        max_stack: 1,
        equip_slot: Some(EquipSlot::Weapon),
        atk_bonus: 15,
        def_bonus: 2,
        spd_bonus: -1,
    }
}

fn shield_def(id: u16) -> ItemDef {
    ItemDef {
        id,
        max_stack: 1,
        equip_slot: Some(EquipSlot::Shield),
        atk_bonus: 0,
        def_bonus: 12,
        spd_bonus: -2,
    }
}

fn potion_def(id: u16) -> ItemDef {
    ItemDef {
        id,
        max_stack: 10,
        equip_slot: None,
        atk_bonus: 0,
        def_bonus: 0,
        spd_bonus: 0,
    }
}

#[test]
fn warrant_validators_match_spec() {
    assert_eq!(validate_slot_index(0), Ok(true));
    assert_eq!(validate_slot_index(MAX_SLOTS - 1), Ok(true));
    assert_eq!(
        validate_slot_index(MAX_SLOTS),
        Err(InventoryError::InvalidSlot)
    );

    assert_eq!(validate_equip_slot_index(0), Ok(true));
    assert_eq!(validate_equip_slot_index(MAX_EQUIP_SLOTS - 1), Ok(true));
    assert_eq!(
        validate_equip_slot_index(MAX_EQUIP_SLOTS),
        Err(InventoryError::InvalidEquipSlot)
    );

    assert_eq!(validate_max_stack(1), Ok(true));
    assert_eq!(validate_max_stack(u32::from(u16::MAX)), Ok(true));
    assert_eq!(validate_max_stack(0), Err(InventoryError::InvalidMaxStack));
    assert_eq!(
        validate_max_stack(u32::from(u16::MAX) + 1),
        Err(InventoryError::InvalidMaxStack)
    );

    assert_eq!(validate_qty(1), Ok(true));
    assert_eq!(validate_qty(0), Err(InventoryError::InvalidQuantity));

    assert_eq!(validate_qty_range(1, 10), Ok(true));
    assert_eq!(
        validate_qty_range(0, 10),
        Err(InventoryError::InvalidQuantityRange)
    );
    assert_eq!(
        validate_qty_range(11, 10),
        Err(InventoryError::InvalidQuantityRange)
    );

    assert_eq!(validate_loot_weight(1), Ok(true));
    assert_eq!(validate_loot_weight(0), Err(InventoryError::InvalidWeight));
    assert_eq!(
        validate_loot_weight(u64::from(u32::MAX) + 1),
        Err(InventoryError::InvalidWeight)
    );
}

#[test]
fn add_remove_and_split_move_atomic() {
    let mut inv = Inventory::new();
    inv.register_item(potion_def(10)).expect("register potion");
    inv.register_item(sword_def(20)).expect("register sword");

    inv.add_item(10, 15).expect("add 15 potions");
    assert_eq!(
        inv.slot(0),
        Some(ItemStack {
            item_id: 10,
            qty: 10
        })
    );
    assert_eq!(
        inv.slot(1),
        Some(ItemStack {
            item_id: 10,
            qty: 5
        })
    );

    // Split 3 from slot 0 -> slot 2
    inv.split_or_move_slot(0, 2, 3).expect("split 3");
    assert_eq!(
        inv.slot(0),
        Some(ItemStack {
            item_id: 10,
            qty: 7
        })
    );
    assert_eq!(
        inv.slot(2),
        Some(ItemStack {
            item_id: 10,
            qty: 3
        })
    );

    // Merge 3 from slot 2 -> slot 1 (5 + 3 = 8 <= 10)
    inv.split_or_move_slot(2, 1, 3).expect("merge 3");
    assert_eq!(inv.slot(2), None);
    assert_eq!(
        inv.slot(1),
        Some(ItemStack {
            item_id: 10,
            qty: 8
        })
    );

    // Merge exceeding max_stack fails atomically
    let before = inv.clone();
    assert_eq!(
        inv.split_or_move_slot(0, 1, 5),
        Err(InventoryError::StackLimitExceeded)
    );
    assert_eq!(inv, before);

    // Remove more than held fails atomically
    assert_eq!(
        inv.remove_item(10, 16),
        Err(InventoryError::InsufficientItems)
    );
    assert_eq!(inv, before);

    // Remove 12 leaves 3 in slot 1
    inv.remove_item(10, 12).expect("remove 12");
    assert_eq!(inv.slot(0), None);
    assert_eq!(
        inv.slot(1),
        Some(ItemStack {
            item_id: 10,
            qty: 3
        })
    );
}

#[test]
fn equip_unequip_and_stat_bonuses() {
    let mut inv = Inventory::new();
    inv.register_item(sword_def(1)).expect("sword");
    inv.register_item(shield_def(2)).expect("shield");
    inv.register_item(ItemDef {
        id: 3,
        max_stack: 1,
        equip_slot: Some(EquipSlot::Weapon),
        atk_bonus: 25,
        def_bonus: 0,
        spd_bonus: 3,
    })
    .expect("greatsword");

    inv.add_item(1, 1).expect("add sword");
    inv.add_item(2, 1).expect("add shield");
    inv.add_item(3, 1).expect("add greatsword");

    inv.equip(0).expect("equip sword");
    inv.equip(1).expect("equip shield");
    assert_eq!(inv.equipped(EquipSlot::Weapon), Some(1));
    assert_eq!(inv.equipped(EquipSlot::Shield), Some(2));
    assert_eq!(
        inv.total_stat_bonuses().expect("bonuses"),
        StatBonuses {
            atk: 15,
            def: 14,
            spd: -3,
        }
    );

    // Swap weapon slot 2 (greatsword) with equipped sword
    inv.equip(2).expect("swap weapon");
    assert_eq!(inv.equipped(EquipSlot::Weapon), Some(3));
    assert_eq!(inv.slot(2), Some(ItemStack { item_id: 1, qty: 1 }));
    assert_eq!(
        inv.total_stat_bonuses().expect("bonuses"),
        StatBonuses {
            atk: 25,
            def: 12,
            spd: 1,
        }
    );

    inv.unequip(EquipSlot::Weapon).expect("unequip");
    assert_eq!(inv.equipped(EquipSlot::Weapon), None);
    assert_eq!(
        inv.total_stat_bonuses().expect("bonuses"),
        StatBonuses {
            atk: 0,
            def: 12,
            spd: -2,
        }
    );
}

#[test]
fn live_slot_partial_eq_ignores_dead_slots() {
    let mut a = Inventory::new();
    a.register_item(potion_def(1)).expect("reg 1");
    a.register_item(potion_def(2)).expect("reg 2");
    a.add_item(1, 5).expect("add");
    a.add_item(2, 3).expect("add");
    a.remove_item(2, 3).expect("remove");

    let mut b = Inventory::new();
    // Register in opposite order to verify order-independent def equality
    b.register_item(potion_def(2)).expect("reg 2");
    b.register_item(potion_def(1)).expect("reg 1");
    b.add_item(1, 5).expect("add");

    assert_eq!(a, b);
    assert_eq!(a.inventory_digest(), b.inventory_digest());
}

#[test]
fn loot_table_deterministic_and_weighted() {
    let entries = [
        LootEntry {
            item_id: 100,
            weight: 90,
            min_qty: 1,
            max_qty: 5,
        },
        LootEntry {
            item_id: 200,
            weight: 10,
            min_qty: 1,
            max_qty: 1,
        },
    ];
    let table = LootTable::from_entries(&entries).expect("loot table");
    assert_eq!(table.entry_count(), 2);
    assert_eq!(table.total_weight(), 100);

    let r0 = table.roll_loot(0x1234_5678, 0).expect("roll 0");
    assert_eq!(r0, table.roll_loot(0x1234_5678, 0).expect("deterministic"));

    let mut seen_rare = false;
    for idx in 0..200_u64 {
        let drop = table.roll_loot(0xDEAD_BEEF, idx).expect("roll");
        if drop.item_id == 200 {
            seen_rare = true;
            assert_eq!(drop.qty, 1);
        } else {
            assert_eq!(drop.item_id, 100);
            assert!((1..=5).contains(&drop.qty));
        }
    }
    assert!(seen_rare);
}

#[test]
fn gil1_snapshot_roundtrip_max_capacity() {
    let mut inv = Inventory::new();
    for id in 0..MAX_ITEM_DEFS as u16 {
        let eq = if usize::from(id) < MAX_EQUIP_SLOTS {
            EquipSlot::from_u8(id as u8)
        } else {
            None
        };
        inv.register_item(ItemDef {
            id,
            max_stack: 20,
            equip_slot: eq,
            atk_bonus: id as i16,
            def_bonus: -(id as i16),
            spd_bonus: 1,
        })
        .expect("reg");
    }
    for slot in 0..MAX_SLOTS as u16 {
        inv.add_item(slot, 10).expect("add");
    }
    for slot in 0..MAX_EQUIP_SLOTS {
        inv.equip(slot).expect("equip");
    }

    let mut buf = [0_u8; MAX_SNAPSHOT_BYTES];
    let len = encode_inventory(&inv, &mut buf).expect("encode");
    assert!(len <= MAX_SNAPSHOT_BYTES);

    let restored = from_snapshot(&buf[..len]).expect("decode");
    assert_eq!(inv, restored);
    assert_eq!(inv.inventory_digest(), restored.inventory_digest());
    assert_eq!(MAX_LOOT_ENTRIES, 32);
}

//! Hostile-input, CWE-proofing, snapshot tampering, and deterministic fuzz
//! suite for `inventory-loot2d` (ITEM-49).

#![forbid(unsafe_code)]

use coding_adventures_sha256::sha256;
use inventory_loot2d::{
    decode_inventory, encode_inventory, from_snapshot, EquipSlot, Inventory, InventoryError,
    ItemDef, LootEntry, LootTable, MAX_EQUIP_SLOTS, MAX_ITEM_DEFS, MAX_LOOT_ENTRIES, MAX_SLOTS,
    MAX_SNAPSHOT_BYTES, SNAPSHOT_TRAILER_BYTES,
};

fn resign_snapshot(buf: &mut [u8]) {
    let payload_len = buf.len() - SNAPSHOT_TRAILER_BYTES;
    let hash = sha256(&buf[..payload_len]);
    buf[payload_len..].copy_from_slice(&hash);
}

#[test]
fn cwe_369_and_cwe_190_loot_table_guards() {
    let empty = LootTable::new();
    assert_eq!(empty.roll_loot(0, 0), Err(InventoryError::EmptyLootTable));

    let mut table = LootTable::new();
    assert_eq!(
        table.add_entry(LootEntry {
            item_id: 1,
            weight: 0,
            min_qty: 1,
            max_qty: 1,
        }),
        Err(InventoryError::InvalidWeight)
    );
    assert_eq!(
        table.add_entry(LootEntry {
            item_id: 1,
            weight: 10,
            min_qty: 0,
            max_qty: 1,
        }),
        Err(InventoryError::InvalidQuantityRange)
    );
    assert_eq!(
        table.add_entry(LootEntry {
            item_id: 1,
            weight: 10,
            min_qty: 5,
            max_qty: 3,
        }),
        Err(InventoryError::InvalidQuantityRange)
    );

    for i in 0..MAX_LOOT_ENTRIES as u16 {
        table
            .add_entry(LootEntry {
                item_id: i,
                weight: u32::MAX,
                min_qty: 1,
                max_qty: u16::MAX,
            })
            .expect("max weight entry");
    }
    assert_eq!(
        table.add_entry(LootEntry {
            item_id: 99,
            weight: 1,
            min_qty: 1,
            max_qty: 1,
        }),
        Err(InventoryError::LootTableFull)
    );
    // Roll with extreme weights & seeds must never overflow or panic
    let drop = table.roll_loot(u64::MAX, u64::MAX).expect("roll");
    assert!(drop.qty >= 1);
}

#[test]
fn cwe_400_and_cwe_20_inventory_bounds() {
    let mut inv = Inventory::new();
    assert_eq!(
        inv.register_item(ItemDef {
            id: 1,
            max_stack: 0,
            equip_slot: None,
            atk_bonus: 0,
            def_bonus: 0,
            spd_bonus: 0,
        }),
        Err(InventoryError::InvalidMaxStack)
    );

    for id in 0..MAX_ITEM_DEFS as u16 {
        inv.register_item(ItemDef {
            id,
            max_stack: 1,
            equip_slot: None,
            atk_bonus: 0,
            def_bonus: 0,
            spd_bonus: 0,
        })
        .expect("reg");
    }
    assert_eq!(
        inv.register_item(ItemDef {
            id: 0,
            max_stack: 1,
            equip_slot: None,
            atk_bonus: 0,
            def_bonus: 0,
            spd_bonus: 0,
        }),
        Err(InventoryError::DuplicateItem)
    );
    assert_eq!(
        inv.register_item(ItemDef {
            id: 999,
            max_stack: 1,
            equip_slot: None,
            atk_bonus: 0,
            def_bonus: 0,
            spd_bonus: 0,
        }),
        Err(InventoryError::ItemRegistryFull)
    );

    // Fill all 32 slots atomically, then reject 33rd
    inv.add_item(0, MAX_SLOTS as u16).expect("fill 32 slots");
    let full_snap = inv.clone();
    assert_eq!(inv.add_item(0, 1), Err(InventoryError::InventoryFull));
    assert_eq!(inv, full_snap);

    // Invalid slots / quantities / non-equippable
    assert_eq!(inv.add_item(0, 0), Err(InventoryError::InvalidQuantity));
    assert_eq!(inv.add_item(5000, 1), Err(InventoryError::UnknownItem));
    assert_eq!(inv.equip(0), Err(InventoryError::NotEquippable));
    assert_eq!(inv.equip(MAX_SLOTS), Err(InventoryError::InvalidSlot));
    assert_eq!(
        inv.split_or_move_slot(MAX_SLOTS, 0, 1),
        Err(InventoryError::InvalidSlot)
    );
    assert_eq!(
        inv.unequip(EquipSlot::Weapon),
        Err(InventoryError::EmptySlot)
    );
}

#[test]
fn gil1_bit_flip_sweep_and_resigned_hostile_snapshots() {
    let mut original = Inventory::new();
    original
        .register_item(ItemDef {
            id: 7,
            max_stack: 5,
            equip_slot: Some(EquipSlot::Ring),
            atk_bonus: 3,
            def_bonus: 4,
            spd_bonus: 5,
        })
        .expect("reg");
    original.add_item(7, 4).expect("add");
    original.equip(0).expect("equip");

    let mut valid = [0_u8; MAX_SNAPSHOT_BYTES];
    let len = encode_inventory(&original, &mut valid).expect("encode");
    let valid_slice = &valid[..len];

    // Sentinel destination must be preserved on every decode failure
    let mut sentinel = Inventory::new();
    sentinel
        .register_item(ItemDef {
            id: 42,
            max_stack: 9,
            equip_slot: None,
            atk_bonus: 1,
            def_bonus: 1,
            spd_bonus: 1,
        })
        .expect("sentinel reg");
    sentinel.add_item(42, 3).expect("sentinel add");
    let expected_sentinel = sentinel.clone();

    // 1. Every single bit flip in the entire snapshot must fail and preserve dst
    for byte_idx in 0..len {
        for bit in 0..8_u8 {
            let mut corrupted = valid_slice.to_vec();
            corrupted[byte_idx] ^= 1 << bit;
            assert!(
                decode_inventory(&corrupted, &mut sentinel).is_err(),
                "bit flip at byte {byte_idx} bit {bit} was accepted"
            );
            assert_eq!(sentinel, expected_sentinel);
        }
    }

    // 2. Truncated & overlong snapshots
    assert_eq!(
        decode_inventory(&valid_slice[..len - 1], &mut sentinel),
        Err(InventoryError::InvalidSnapshot)
    );
    assert_eq!(sentinel, expected_sentinel);

    let mut overlong = valid_slice.to_vec();
    overlong.push(0);
    assert_eq!(
        decode_inventory(&overlong, &mut sentinel),
        Err(InventoryError::InvalidSnapshot)
    );
    assert_eq!(sentinel, expected_sentinel);

    // 3. Re-signed hostile snapshots (valid SHA-256, invalid semantics)
    // 3a. Non-zero reserved byte
    let mut bad_res = valid_slice.to_vec();
    bad_res[9] = 1;
    resign_snapshot(&mut bad_res);
    assert_eq!(
        from_snapshot(&bad_res),
        Err(InventoryError::InvalidSnapshot)
    );

    // 3b. Invalid equip_slot tag on ItemDef (0x08..0xFE)
    let mut bad_eq_tag = valid_slice.to_vec();
    bad_eq_tag[10 + 4] = MAX_EQUIP_SLOTS as u8;
    resign_snapshot(&mut bad_eq_tag);
    assert_eq!(
        from_snapshot(&bad_eq_tag),
        Err(InventoryError::InvalidSnapshot)
    );

    // 3c. qty == 0 in bag slot
    let mut bad_qty_zero = valid_slice.to_vec();
    let bag_offset = 10 + 11;
    bad_qty_zero[bag_offset + 3] = 0;
    bad_qty_zero[bag_offset + 4] = 0;
    resign_snapshot(&mut bad_qty_zero);
    assert_eq!(
        from_snapshot(&bad_qty_zero),
        Err(InventoryError::InvalidSnapshot)
    );

    // 3d. qty > max_stack in bag slot
    let mut bad_qty_over = valid_slice.to_vec();
    bad_qty_over[bag_offset + 3] = 6;
    bad_qty_over[bag_offset + 4] = 0;
    resign_snapshot(&mut bad_qty_over);
    assert_eq!(
        from_snapshot(&bad_qty_over),
        Err(InventoryError::InvalidSnapshot)
    );

    // 3e. Unknown item_id in bag slot
    let mut bad_bag_id = valid_slice.to_vec();
    bad_bag_id[bag_offset + 1] = 99;
    resign_snapshot(&mut bad_bag_id);
    assert_eq!(
        from_snapshot(&bad_bag_id),
        Err(InventoryError::InvalidSnapshot)
    );

    // 3f. Mismatched equip_slot index in equip record
    let mut bad_eq_idx = valid_slice.to_vec();
    let eq_offset = bag_offset + 5;
    bad_eq_idx[eq_offset] = EquipSlot::Weapon.as_u8();
    resign_snapshot(&mut bad_eq_idx);
    assert_eq!(
        from_snapshot(&bad_eq_idx),
        Err(InventoryError::InvalidSnapshot)
    );
}

#[test]
fn deterministic_fuzz_2600_cases() {
    let mut state: u64 = 0x5EED_CAFE_BABE_1337;
    let mut next_u64 = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };

    let mut inv = Inventory::new();
    for id in 0..16_u16 {
        let eq = if id < 8 {
            EquipSlot::from_u8(id as u8)
        } else {
            None
        };
        inv.register_item(ItemDef {
            id,
            max_stack: if eq.is_some() { 1 } else { 10 },
            equip_slot: eq,
            atk_bonus: (id as i16) * 3 - 5,
            def_bonus: (id as i16) * 2,
            spd_bonus: 1,
        })
        .expect("reg");
    }

    let mut buf = [0_u8; MAX_SNAPSHOT_BYTES];
    for step in 0..2_600_u32 {
        let r = next_u64();
        let op = r % 6;
        let id = ((r >> 8) % 16) as u16;
        let qty = (((r >> 16) % 12) as u16).max(1);
        let s1 = ((r >> 24) % (MAX_SLOTS as u64)) as usize;
        let s2 = ((r >> 32) % (MAX_SLOTS as u64)) as usize;
        let eq = EquipSlot::from_u8(((r >> 40) % (MAX_EQUIP_SLOTS as u64)) as u8)
            .unwrap_or(EquipSlot::Weapon);

        match op {
            0 => {
                let _ = inv.add_item(id, qty);
            }
            1 => {
                let _ = inv.remove_item(id, qty);
            }
            2 => {
                let _ = inv.split_or_move_slot(s1, s2, qty);
            }
            3 => {
                let _ = inv.equip(s1);
            }
            4 => {
                let _ = inv.unequip(eq);
            }
            _ => {
                let len = encode_inventory(&inv, &mut buf).expect("encode");
                let decoded = from_snapshot(&buf[..len]).expect("decode");
                assert_eq!(inv, decoded, "roundtrip mismatch at step {step}");
                assert_eq!(inv.inventory_digest(), decoded.inventory_digest());
            }
        }

        // Verify live-slot qty > 0 invariant on every step
        for slot in 0..MAX_SLOTS {
            if let Some(stack) = inv.slot(slot) {
                assert!(stack.qty > 0);
            }
        }
        assert!(inv.total_stat_bonuses().is_ok());
    }
}

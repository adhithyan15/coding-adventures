//! # inventory-loot2d (ITEM-49)
//!
//! Pure Tier 0 deterministic, 100% integer, zero-heap-allocation fixed-capacity
//! 2D game inventory, equipment stat aggregation, weighted loot table, and
//! canonical `GIL1` SHA-256 snapshot codec.
//!
//! ## Design Invariants
//!
//! - **Pure Tier 0 Rust**: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//!   zero floating-point (`f32`/`f64`/`libm`), zero panics/unwraps, and `0 B`
//!   heap allocation on all hot paths.
//! - **Fixed Capacity**:
//!   - Bag slots: [`MAX_SLOTS`] (`32`)
//!   - Equipment slots: [`MAX_EQUIP_SLOTS`] (`8`)
//!   - Item definitions: [`MAX_ITEM_DEFS`] (`64`)
//!   - Loot table entries: [`MAX_LOOT_ENTRIES`] (`32`)
//! - **Live-Slot Invariants**:
//!   - Every occupied bag slot holds an [`ItemStack`] with `qty >= 1` and
//!     `qty <= def.max_stack`.
//!   - [`Inventory`] implements [`PartialEq`] and [`Eq`] over live definitions,
//!     live bag slots, and live equipment slots only.
//! - **Atomic Mutations**: `add_item`, `remove_item`, `split_or_move_slot`,
//!   `equip`, `unequip`, and `decode_inventory` validate all preconditions
//!   before mutating any state, preserving the destination on any error.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Zero-capability witness module generated from `required_capabilities.json`.
pub mod capabilities;

use coding_adventures_sha256::sha256;

/// Maximum number of bag slots in an [`Inventory`].
pub const MAX_SLOTS: usize = 32;

/// Maximum number of equipment slots in an [`Inventory`].
pub const MAX_EQUIP_SLOTS: usize = 8;

/// Maximum number of item definitions registered in an [`Inventory`].
pub const MAX_ITEM_DEFS: usize = 64;

/// Maximum number of weighted entries in a [`LootTable`].
pub const MAX_LOOT_ENTRIES: usize = 32;

/// Canonical `GIL1` snapshot magic bytes.
pub const SNAPSHOT_MAGIC: [u8; 4] = *b"GIL1";

/// Canonical `GIL1` snapshot format version.
pub const SNAPSHOT_VERSION: u16 = 1;

/// Size in bytes of the `GIL1` snapshot header.
pub const SNAPSHOT_HEADER_BYTES: usize = 10;

/// Size in bytes of one serialized [`ItemDef`] record in `GIL1`.
pub const SNAPSHOT_DEF_BYTES: usize = 11;

/// Size in bytes of one serialized bag slot record in `GIL1`.
pub const SNAPSHOT_BAG_BYTES: usize = 5;

/// Size in bytes of one serialized equipment slot record in `GIL1`.
pub const SNAPSHOT_EQUIP_BYTES: usize = 3;

/// Size in bytes of the trailing SHA-256 checksum in `GIL1`.
pub const SNAPSHOT_TRAILER_BYTES: usize = 32;

/// Minimum valid `GIL1` snapshot length in bytes (empty inventory).
pub const MIN_SNAPSHOT_BYTES: usize = SNAPSHOT_HEADER_BYTES + SNAPSHOT_TRAILER_BYTES;

/// Maximum valid `GIL1` snapshot length in bytes (full defs + bag + equip).
pub const MAX_SNAPSHOT_BYTES: usize = SNAPSHOT_HEADER_BYTES
    + (MAX_ITEM_DEFS * SNAPSHOT_DEF_BYTES)
    + (MAX_SLOTS * SNAPSHOT_BAG_BYTES)
    + (MAX_EQUIP_SLOTS * SNAPSHOT_EQUIP_BYTES)
    + SNAPSHOT_TRAILER_BYTES;

/// Errors returned by `inventory-loot2d` operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InventoryError {
    /// Bag slot index is outside `0..MAX_SLOTS`.
    InvalidSlot,
    /// Equipment slot index or tag is outside `0..MAX_EQUIP_SLOTS`.
    InvalidEquipSlot,
    /// Stack quantity is zero or outside `1..=u16::MAX`.
    InvalidQuantity,
    /// Loot quantity range has `min_qty == 0` or `min_qty > max_qty`.
    InvalidQuantityRange,
    /// Item definition `max_stack` is zero or outside `1..=u16::MAX`.
    InvalidMaxStack,
    /// Loot entry weight is zero or outside `1..=u32::MAX`.
    InvalidWeight,
    /// Referenced `item_id` is not registered in the inventory.
    UnknownItem,
    /// Attempted to register an `item_id` that already exists.
    DuplicateItem,
    /// Item definition registry has reached [`MAX_ITEM_DEFS`].
    ItemRegistryFull,
    /// Inventory bag has insufficient space for the requested addition or unequip.
    InventoryFull,
    /// Inventory or slot has fewer items than requested.
    InsufficientItems,
    /// Merging stacks would exceed the item's `max_stack`.
    StackLimitExceeded,
    /// Referenced bag or equipment slot is empty.
    EmptySlot,
    /// Destination slot is occupied by a different item during a partial split.
    SlotOccupied,
    /// Item has `equip_slot: None` and cannot be equipped.
    NotEquippable,
    /// Loot table has reached [`MAX_LOOT_ENTRIES`].
    LootTableFull,
    /// Loot table is empty or has zero total weight (`CWE-369`).
    EmptyLootTable,
    /// Integer arithmetic would overflow (`CWE-190`).
    ArithmeticOverflow,
    /// Caller-provided output buffer is smaller than the encoded snapshot.
    BufferTooSmall,
    /// Snapshot bytes are malformed, non-canonical, or fail SHA-256 verification.
    InvalidSnapshot,
}

/// Equipment slot identifier (`0..MAX_EQUIP_SLOTS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum EquipSlot {
    /// Primary weapon slot (`0`).
    Weapon = 0,
    /// Off-hand shield slot (`1`).
    Shield = 1,
    /// Headgear / helmet slot (`2`).
    Head = 2,
    /// Chest armor slot (`3`).
    Chest = 3,
    /// Leg armor slot (`4`).
    Legs = 4,
    /// Footwear slot (`5`).
    Feet = 5,
    /// Ring accessory slot (`6`).
    Ring = 6,
    /// Amulet accessory slot (`7`).
    Amulet = 7,
}

impl EquipSlot {
    /// All equipment slots in canonical index order.
    pub const ALL: [EquipSlot; MAX_EQUIP_SLOTS] = [
        EquipSlot::Weapon,
        EquipSlot::Shield,
        EquipSlot::Head,
        EquipSlot::Chest,
        EquipSlot::Legs,
        EquipSlot::Feet,
        EquipSlot::Ring,
        EquipSlot::Amulet,
    ];

    /// Converts a raw `u8` tag into an [`EquipSlot`], or `None` if `>= 8`.
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Weapon),
            1 => Some(Self::Shield),
            2 => Some(Self::Head),
            3 => Some(Self::Chest),
            4 => Some(Self::Legs),
            5 => Some(Self::Feet),
            6 => Some(Self::Ring),
            7 => Some(Self::Amulet),
            _ => None,
        }
    }

    /// Returns the canonical `u8` discriminant (`0..=7`).
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Returns the array index (`0..MAX_EQUIP_SLOTS`).
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// Static definition of an item kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemDef {
    /// Unique item identifier.
    pub id: u16,
    /// Maximum quantity per bag stack (must be `>= 1`).
    pub max_stack: u16,
    /// Optional equipment slot if this item can be equipped.
    pub equip_slot: Option<EquipSlot>,
    /// Attack bonus granted while equipped.
    pub atk_bonus: i16,
    /// Defense bonus granted while equipped.
    pub def_bonus: i16,
    /// Speed bonus granted while equipped.
    pub spd_bonus: i16,
}

/// Live item stack stored in a bag slot (`qty > 0` invariant).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemStack {
    /// Identifier of the item kind.
    pub item_id: u16,
    /// Stack quantity (strictly `>= 1`).
    pub qty: u16,
}

/// Aggregated pure-integer equipment stat bonuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatBonuses {
    /// Total attack bonus across all equipped items.
    pub atk: i32,
    /// Total defense bonus across all equipped items.
    pub def: i32,
    /// Total speed bonus across all equipped items.
    pub spd: i32,
}

/// Weighted entry in a [`LootTable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LootEntry {
    /// Identifier of the dropped item.
    pub item_id: u16,
    /// Selection weight (must be `>= 1`).
    pub weight: u32,
    /// Minimum dropped quantity (must be `>= 1` and `<= max_qty`).
    pub min_qty: u16,
    /// Maximum dropped quantity (must be `>= min_qty`).
    pub max_qty: u16,
}

/// Validates a bag slot index against `[0, MAX_SLOTS - 1]`.
pub const fn validate_slot_index(slot: usize) -> Result<bool, InventoryError> {
    if slot < MAX_SLOTS {
        Ok(true)
    } else {
        Err(InventoryError::InvalidSlot)
    }
}

/// Validates an equipment slot index against `[0, MAX_EQUIP_SLOTS - 1]`.
pub const fn validate_equip_slot_index(slot: usize) -> Result<bool, InventoryError> {
    if slot < MAX_EQUIP_SLOTS {
        Ok(true)
    } else {
        Err(InventoryError::InvalidEquipSlot)
    }
}

/// Validates `max_stack` against `[1, u16::MAX]`.
pub const fn validate_max_stack(max_stack: u32) -> Result<bool, InventoryError> {
    if max_stack >= 1 && max_stack <= u16::MAX as u32 {
        Ok(true)
    } else {
        Err(InventoryError::InvalidMaxStack)
    }
}

/// Validates a stack quantity against `[1, u16::MAX]`.
pub const fn validate_qty(qty: u32) -> Result<bool, InventoryError> {
    if qty >= 1 && qty <= u16::MAX as u32 {
        Ok(true)
    } else {
        Err(InventoryError::InvalidQuantity)
    }
}

/// Validates a loot quantity range `1 <= min_qty <= max_qty <= u16::MAX`.
pub const fn validate_qty_range(min_qty: u32, max_qty: u32) -> Result<bool, InventoryError> {
    if min_qty >= 1 && min_qty <= max_qty && max_qty <= u16::MAX as u32 {
        Ok(true)
    } else {
        Err(InventoryError::InvalidQuantityRange)
    }
}

/// Validates a loot entry weight against `[1, u32::MAX]`.
pub const fn validate_loot_weight(weight: u64) -> Result<bool, InventoryError> {
    if weight >= 1 && weight <= u32::MAX as u64 {
        Ok(true)
    } else {
        Err(InventoryError::InvalidWeight)
    }
}

/// Fixed-capacity deterministic inventory with item registry, bag slots, and equipment slots.
#[derive(Debug, Clone)]
pub struct Inventory {
    defs: [Option<ItemDef>; MAX_ITEM_DEFS],
    def_count: usize,
    slots: [Option<ItemStack>; MAX_SLOTS],
    equip: [Option<u16>; MAX_EQUIP_SLOTS],
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for Inventory {
    fn eq(&self, other: &Self) -> bool {
        if self.def_count != other.def_count {
            return false;
        }
        let mut i = 0;
        while i < self.def_count {
            match self.defs[i] {
                Some(def) => {
                    if other.item_def(def.id) != Some(def) {
                        return false;
                    }
                }
                None => return false,
            }
            i += 1;
        }
        let mut s = 0;
        while s < MAX_SLOTS {
            if self.slots[s] != other.slots[s] {
                return false;
            }
            s += 1;
        }
        let mut e = 0;
        while e < MAX_EQUIP_SLOTS {
            if self.equip[e] != other.equip[e] {
                return false;
            }
            e += 1;
        }
        true
    }
}

impl Eq for Inventory {}

impl Inventory {
    /// Creates an empty [`Inventory`] with zero definitions, bag stacks, or equipped items.
    pub const fn new() -> Self {
        Self {
            defs: [None; MAX_ITEM_DEFS],
            def_count: 0,
            slots: [None; MAX_SLOTS],
            equip: [None; MAX_EQUIP_SLOTS],
        }
    }

    /// Clears all definitions, bag slots, and equipment slots.
    pub fn clear(&mut self) {
        self.defs = [None; MAX_ITEM_DEFS];
        self.def_count = 0;
        self.slots = [None; MAX_SLOTS];
        self.equip = [None; MAX_EQUIP_SLOTS];
    }

    /// Returns the number of registered item definitions.
    pub const fn def_count(&self) -> usize {
        self.def_count
    }

    /// Returns the number of occupied bag slots.
    pub fn live_slot_count(&self) -> usize {
        let mut count = 0;
        let mut i = 0;
        while i < MAX_SLOTS {
            if self.slots[i].is_some() {
                count += 1;
            }
            i += 1;
        }
        count
    }

    /// Returns the number of occupied equipment slots.
    pub fn equip_count(&self) -> usize {
        let mut count = 0;
        let mut i = 0;
        while i < MAX_EQUIP_SLOTS {
            if self.equip[i].is_some() {
                count += 1;
            }
            i += 1;
        }
        count
    }

    /// Returns the [`ItemStack`] in bag `slot`, or `None` if empty or out of bounds.
    pub fn slot(&self, slot: usize) -> Option<ItemStack> {
        if slot < MAX_SLOTS {
            self.slots[slot]
        } else {
            None
        }
    }

    /// Returns the `item_id` equipped in `equip_slot`, or `None` if empty.
    pub fn equipped(&self, equip_slot: EquipSlot) -> Option<u16> {
        self.equip[equip_slot.index()]
    }

    /// Looks up a registered [`ItemDef`] by `item_id`.
    pub fn item_def(&self, item_id: u16) -> Option<ItemDef> {
        let mut i = 0;
        while i < self.def_count {
            if let Some(def) = self.defs[i] {
                if def.id == item_id {
                    return Some(def);
                }
            }
            i += 1;
        }
        None
    }

    /// Registers a new [`ItemDef`].
    ///
    /// Rejects `max_stack == 0`, duplicate `id`, or a full registry (`MAX_ITEM_DEFS`).
    pub fn register_item(&mut self, def: ItemDef) -> Result<(), InventoryError> {
        validate_max_stack(u32::from(def.max_stack))?;
        if self.item_def(def.id).is_some() {
            return Err(InventoryError::DuplicateItem);
        }
        if self.def_count >= MAX_ITEM_DEFS {
            return Err(InventoryError::ItemRegistryFull);
        }
        self.defs[self.def_count] = Some(def);
        self.def_count += 1;
        Ok(())
    }

    /// Atomically adds `qty` units of `item_id` into the bag.
    ///
    /// Existing partial stacks of `item_id` are topped up first in slot order,
    /// followed by empty slots, up to `def.max_stack` per slot. If the entire
    /// `qty` does not fit, returns [`InventoryError::InventoryFull`] without
    /// modifying the inventory.
    pub fn add_item(&mut self, item_id: u16, qty: u16) -> Result<(), InventoryError> {
        validate_qty(u32::from(qty))?;
        let def = self.item_def(item_id).ok_or(InventoryError::UnknownItem)?;
        let mut next_slots = self.slots;
        Self::plan_add_into_slots(&mut next_slots, def, qty, None)?;
        self.slots = next_slots;
        Ok(())
    }

    fn plan_add_into_slots(
        slots: &mut [Option<ItemStack>; MAX_SLOTS],
        def: ItemDef,
        qty: u16,
        forbidden_slot: Option<usize>,
    ) -> Result<(), InventoryError> {
        let mut remaining = qty;
        let mut i = 0;
        while i < MAX_SLOTS && remaining > 0 {
            if forbidden_slot != Some(i) {
                if let Some(mut stack) = slots[i] {
                    if stack.item_id == def.id && stack.qty < def.max_stack {
                        let space = def.max_stack - stack.qty;
                        let add = if remaining < space { remaining } else { space };
                        stack.qty = stack
                            .qty
                            .checked_add(add)
                            .ok_or(InventoryError::ArithmeticOverflow)?;
                        slots[i] = Some(stack);
                        remaining -= add;
                    }
                }
            }
            i += 1;
        }
        let mut j = 0;
        while j < MAX_SLOTS && remaining > 0 {
            if forbidden_slot != Some(j) && slots[j].is_none() {
                let add = if remaining < def.max_stack {
                    remaining
                } else {
                    def.max_stack
                };
                slots[j] = Some(ItemStack {
                    item_id: def.id,
                    qty: add,
                });
                remaining -= add;
            }
            j += 1;
        }
        if remaining > 0 {
            Err(InventoryError::InventoryFull)
        } else {
            Ok(())
        }
    }

    /// Atomically removes `qty` units of `item_id` from the bag.
    ///
    /// If total held quantity is less than `qty`, returns
    /// [`InventoryError::InsufficientItems`] without modifying the inventory.
    pub fn remove_item(&mut self, item_id: u16, qty: u16) -> Result<(), InventoryError> {
        validate_qty(u32::from(qty))?;
        let _def = self.item_def(item_id).ok_or(InventoryError::UnknownItem)?;

        let mut total: u32 = 0;
        let mut i = 0;
        while i < MAX_SLOTS {
            if let Some(stack) = self.slots[i] {
                if stack.item_id == item_id {
                    total = total
                        .checked_add(u32::from(stack.qty))
                        .ok_or(InventoryError::ArithmeticOverflow)?;
                }
            }
            i += 1;
        }
        if total < u32::from(qty) {
            return Err(InventoryError::InsufficientItems);
        }

        let mut remaining = qty;
        let mut j = 0;
        while j < MAX_SLOTS && remaining > 0 {
            if let Some(mut stack) = self.slots[j] {
                if stack.item_id == item_id {
                    if stack.qty <= remaining {
                        remaining -= stack.qty;
                        self.slots[j] = None;
                    } else {
                        stack.qty -= remaining;
                        remaining = 0;
                        self.slots[j] = Some(stack);
                    }
                }
            }
            j += 1;
        }
        Ok(())
    }

    /// Atomically splits or moves `qty` items from `src_slot` to `dst_slot`.
    ///
    /// - Moving into an empty slot places `qty` there.
    /// - Moving onto the same `item_id` merges up to `def.max_stack`.
    /// - Moving the full stack (`qty == src.qty`) onto a different `item_id` swaps the two slots.
    /// - Partial split onto a different `item_id` returns [`InventoryError::SlotOccupied`].
    pub fn split_or_move_slot(
        &mut self,
        src_slot: usize,
        dst_slot: usize,
        qty: u16,
    ) -> Result<(), InventoryError> {
        validate_slot_index(src_slot)?;
        validate_slot_index(dst_slot)?;
        validate_qty(u32::from(qty))?;

        let src = self.slots[src_slot].ok_or(InventoryError::EmptySlot)?;
        if qty > src.qty {
            return Err(InventoryError::InsufficientItems);
        }
        if src_slot == dst_slot {
            return Ok(());
        }

        let def = self
            .item_def(src.item_id)
            .ok_or(InventoryError::UnknownItem)?;

        match self.slots[dst_slot] {
            None => {
                if qty > def.max_stack {
                    return Err(InventoryError::StackLimitExceeded);
                }
                self.slots[dst_slot] = Some(ItemStack {
                    item_id: src.item_id,
                    qty,
                });
                if qty == src.qty {
                    self.slots[src_slot] = None;
                } else {
                    self.slots[src_slot] = Some(ItemStack {
                        item_id: src.item_id,
                        qty: src.qty - qty,
                    });
                }
                Ok(())
            }
            Some(dst) => {
                if dst.item_id == src.item_id {
                    let merged = dst
                        .qty
                        .checked_add(qty)
                        .ok_or(InventoryError::StackLimitExceeded)?;
                    if merged > def.max_stack {
                        return Err(InventoryError::StackLimitExceeded);
                    }
                    self.slots[dst_slot] = Some(ItemStack {
                        item_id: dst.item_id,
                        qty: merged,
                    });
                    if qty == src.qty {
                        self.slots[src_slot] = None;
                    } else {
                        self.slots[src_slot] = Some(ItemStack {
                            item_id: src.item_id,
                            qty: src.qty - qty,
                        });
                    }
                    Ok(())
                } else if qty == src.qty {
                    self.slots[dst_slot] = Some(src);
                    self.slots[src_slot] = Some(dst);
                    Ok(())
                } else {
                    Err(InventoryError::SlotOccupied)
                }
            }
        }
    }

    /// Atomically equips one item from `bag_slot` into its designated [`EquipSlot`].
    ///
    /// If the equipment slot is already occupied, the previously equipped item
    /// is returned to the bag (into `bag_slot` if `qty == 1`, or via `add_item`
    /// excluding `bag_slot` if `qty > 1`). Fails atomically with
    /// [`InventoryError::InventoryFull`] if there is no room.
    pub fn equip(&mut self, bag_slot: usize) -> Result<(), InventoryError> {
        validate_slot_index(bag_slot)?;
        let src = self.slots[bag_slot].ok_or(InventoryError::EmptySlot)?;
        let def = self
            .item_def(src.item_id)
            .ok_or(InventoryError::UnknownItem)?;
        let eq_slot = def.equip_slot.ok_or(InventoryError::NotEquippable)?;

        let prev_equipped = self.equip[eq_slot.index()];
        let mut next_slots = self.slots;

        if src.qty == 1 {
            next_slots[bag_slot] = None;
        } else {
            next_slots[bag_slot] = Some(ItemStack {
                item_id: src.item_id,
                qty: src.qty - 1,
            });
        }

        if let Some(prev_id) = prev_equipped {
            let prev_def = self.item_def(prev_id).ok_or(InventoryError::UnknownItem)?;
            if src.qty == 1 {
                next_slots[bag_slot] = Some(ItemStack {
                    item_id: prev_id,
                    qty: 1,
                });
            } else {
                Self::plan_add_into_slots(&mut next_slots, prev_def, 1, Some(bag_slot))?;
            }
        }

        self.slots = next_slots;
        self.equip[eq_slot.index()] = Some(src.item_id);
        Ok(())
    }

    /// Atomically unequips the item in `equip_slot` back into the bag.
    ///
    /// Fails atomically with [`InventoryError::EmptySlot`] if nothing is
    /// equipped there, or [`InventoryError::InventoryFull`] if the bag has no room.
    pub fn unequip(&mut self, equip_slot: EquipSlot) -> Result<(), InventoryError> {
        let item_id = self.equip[equip_slot.index()].ok_or(InventoryError::EmptySlot)?;
        self.add_item(item_id, 1)?;
        self.equip[equip_slot.index()] = None;
        Ok(())
    }

    /// Aggregates [`StatBonuses`] across all currently equipped items using
    /// overflow-safe `checked_add` arithmetic (`CWE-190`).
    pub fn total_stat_bonuses(&self) -> Result<StatBonuses, InventoryError> {
        let mut total = StatBonuses::default();
        let mut i = 0;
        while i < MAX_EQUIP_SLOTS {
            if let Some(item_id) = self.equip[i] {
                let def = self.item_def(item_id).ok_or(InventoryError::UnknownItem)?;
                total.atk = total
                    .atk
                    .checked_add(i32::from(def.atk_bonus))
                    .ok_or(InventoryError::ArithmeticOverflow)?;
                total.def = total
                    .def
                    .checked_add(i32::from(def.def_bonus))
                    .ok_or(InventoryError::ArithmeticOverflow)?;
                total.spd = total
                    .spd
                    .checked_add(i32::from(def.spd_bonus))
                    .ok_or(InventoryError::ArithmeticOverflow)?;
            }
            i += 1;
        }
        Ok(total)
    }

    /// Computes the canonical 32-byte SHA-256 digest of the inventory state.
    ///
    /// Uses a stack-allocated buffer of [`MAX_SNAPSHOT_BYTES`] (`0 B` heap
    /// allocation).
    pub fn inventory_digest(&self) -> [u8; 32] {
        let mut buf = [0_u8; MAX_SNAPSHOT_BYTES];
        match encode_inventory(self, &mut buf) {
            Ok(len) if len >= SNAPSHOT_TRAILER_BYTES => {
                let mut digest = [0_u8; 32];
                let start = len - SNAPSHOT_TRAILER_BYTES;
                digest.copy_from_slice(&buf[start..len]);
                digest
            }
            _ => [0_u8; 32],
        }
    }
}

/// Fixed-capacity deterministic weighted loot table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LootTable {
    entries: [Option<LootEntry>; MAX_LOOT_ENTRIES],
    len: usize,
    total_weight: u64,
}

impl Default for LootTable {
    fn default() -> Self {
        Self::new()
    }
}

impl LootTable {
    /// Creates an empty [`LootTable`].
    pub const fn new() -> Self {
        Self {
            entries: [None; MAX_LOOT_ENTRIES],
            len: 0,
            total_weight: 0,
        }
    }

    /// Constructs a [`LootTable`] from a slice of [`LootEntry`] values.
    pub fn from_entries(entries: &[LootEntry]) -> Result<Self, InventoryError> {
        let mut table = Self::new();
        let mut i = 0;
        while i < entries.len() {
            table.add_entry(entries[i])?;
            i += 1;
        }
        Ok(table)
    }

    /// Returns the number of entries in the loot table.
    pub const fn entry_count(&self) -> usize {
        self.len
    }

    /// Returns the sum of all entry weights.
    pub const fn total_weight(&self) -> u64 {
        self.total_weight
    }

    /// Adds a weighted [`LootEntry`] to the table.
    ///
    /// Rejects zero weights (`CWE-369`), invalid `[min_qty, max_qty]` ranges,
    /// full tables (`MAX_LOOT_ENTRIES`), or weight sum overflow (`CWE-190`).
    pub fn add_entry(&mut self, entry: LootEntry) -> Result<(), InventoryError> {
        validate_loot_weight(u64::from(entry.weight))?;
        validate_qty_range(u32::from(entry.min_qty), u32::from(entry.max_qty))?;
        if self.len >= MAX_LOOT_ENTRIES {
            return Err(InventoryError::LootTableFull);
        }
        let new_total = self
            .total_weight
            .checked_add(u64::from(entry.weight))
            .ok_or(InventoryError::ArithmeticOverflow)?;
        self.entries[self.len] = Some(entry);
        self.len += 1;
        self.total_weight = new_total;
        Ok(())
    }

    /// Deterministically rolls a single [`ItemStack`] using SplitMix64 mixing
    /// of `(seed, roll_index)`.
    ///
    /// Rejects empty or zero-weight tables with [`InventoryError::EmptyLootTable`]
    /// (`CWE-369`).
    pub fn roll_loot(&self, seed: u64, roll_index: u64) -> Result<ItemStack, InventoryError> {
        if self.len == 0 || self.total_weight == 0 {
            return Err(InventoryError::EmptyLootTable);
        }

        let r1 = splitmix64(seed ^ roll_index.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let r2 = splitmix64(r1 ^ 0xBF58_476D_1CE4_E5B9);

        let target = r1 % self.total_weight;
        let mut acc: u64 = 0;
        let mut selected = None;
        let mut i = 0;
        while i < self.len {
            if let Some(entry) = self.entries[i] {
                acc = acc
                    .checked_add(u64::from(entry.weight))
                    .ok_or(InventoryError::ArithmeticOverflow)?;
                if target < acc {
                    selected = Some(entry);
                    break;
                }
            }
            i += 1;
        }

        let entry = selected.ok_or(InventoryError::EmptyLootTable)?;
        let span = u64::from(entry.max_qty - entry.min_qty) + 1;
        let qty = entry.min_qty + (r2 % span) as u16;
        Ok(ItemStack {
            item_id: entry.item_id,
            qty,
        })
    }
}

const fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Encodes `inv` into `out` using the canonical little-endian `GIL1` format
/// with a trailing 32-byte SHA-256 checksum.
///
/// Returns the number of bytes written on success, or
/// [`InventoryError::BufferTooSmall`] if `out` is too small.
pub fn encode_inventory(inv: &Inventory, out: &mut [u8]) -> Result<usize, InventoryError> {
    let mut sorted_defs = [ItemDef {
        id: 0,
        max_stack: 1,
        equip_slot: None,
        atk_bonus: 0,
        def_bonus: 0,
        spd_bonus: 0,
    }; MAX_ITEM_DEFS];
    let mut def_len = 0;
    let mut d = 0;
    while d < inv.def_count {
        if let Some(def) = inv.defs[d] {
            sorted_defs[def_len] = def;
            def_len += 1;
        }
        d += 1;
    }

    // Insertion sort by ItemDef::id ascending for canonical snapshot ordering.
    let mut i = 1;
    while i < def_len {
        let key = sorted_defs[i];
        let mut j = i;
        while j > 0 && sorted_defs[j - 1].id > key.id {
            sorted_defs[j] = sorted_defs[j - 1];
            j -= 1;
        }
        sorted_defs[j] = key;
        i += 1;
    }

    let bag_len = inv.live_slot_count();
    let equip_len = inv.equip_count();

    let payload_len = SNAPSHOT_HEADER_BYTES
        + (def_len * SNAPSHOT_DEF_BYTES)
        + (bag_len * SNAPSHOT_BAG_BYTES)
        + (equip_len * SNAPSHOT_EQUIP_BYTES);
    let total_len = payload_len + SNAPSHOT_TRAILER_BYTES;

    if out.len() < total_len {
        return Err(InventoryError::BufferTooSmall);
    }

    out[0..4].copy_from_slice(&SNAPSHOT_MAGIC);
    out[4..6].copy_from_slice(&SNAPSHOT_VERSION.to_le_bytes());
    out[6] = def_len as u8;
    out[7] = bag_len as u8;
    out[8] = equip_len as u8;
    out[9] = 0;

    let mut pos = SNAPSHOT_HEADER_BYTES;

    let mut di = 0;
    while di < def_len {
        let def = sorted_defs[di];
        out[pos..pos + 2].copy_from_slice(&def.id.to_le_bytes());
        out[pos + 2..pos + 4].copy_from_slice(&def.max_stack.to_le_bytes());
        out[pos + 4] = match def.equip_slot {
            Some(s) => s.as_u8(),
            None => 0xFF,
        };
        out[pos + 5..pos + 7].copy_from_slice(&def.atk_bonus.to_le_bytes());
        out[pos + 7..pos + 9].copy_from_slice(&def.def_bonus.to_le_bytes());
        out[pos + 9..pos + 11].copy_from_slice(&def.spd_bonus.to_le_bytes());
        pos += SNAPSHOT_DEF_BYTES;
        di += 1;
    }

    let mut si = 0;
    while si < MAX_SLOTS {
        if let Some(stack) = inv.slots[si] {
            out[pos] = si as u8;
            out[pos + 1..pos + 3].copy_from_slice(&stack.item_id.to_le_bytes());
            out[pos + 3..pos + 5].copy_from_slice(&stack.qty.to_le_bytes());
            pos += SNAPSHOT_BAG_BYTES;
        }
        si += 1;
    }

    let mut ei = 0;
    while ei < MAX_EQUIP_SLOTS {
        if let Some(item_id) = inv.equip[ei] {
            out[pos] = ei as u8;
            out[pos + 1..pos + 3].copy_from_slice(&item_id.to_le_bytes());
            pos += SNAPSHOT_EQUIP_BYTES;
        }
        ei += 1;
    }

    let checksum = sha256(&out[..payload_len]);
    out[payload_len..total_len].copy_from_slice(&checksum);
    Ok(total_len)
}

/// Decodes a canonical `GIL1` snapshot into `dst`.
///
/// On any validation or checksum error, `dst` is preserved untouched (atomic).
pub fn decode_inventory(bytes: &[u8], dst: &mut Inventory) -> Result<(), InventoryError> {
    if bytes.len() < MIN_SNAPSHOT_BYTES || bytes.len() > MAX_SNAPSHOT_BYTES {
        return Err(InventoryError::InvalidSnapshot);
    }
    if bytes[0..4] != SNAPSHOT_MAGIC {
        return Err(InventoryError::InvalidSnapshot);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != SNAPSHOT_VERSION || bytes[9] != 0 {
        return Err(InventoryError::InvalidSnapshot);
    }

    let def_count = usize::from(bytes[6]);
    let bag_count = usize::from(bytes[7]);
    let equip_count = usize::from(bytes[8]);

    if def_count > MAX_ITEM_DEFS || bag_count > MAX_SLOTS || equip_count > MAX_EQUIP_SLOTS {
        return Err(InventoryError::InvalidSnapshot);
    }

    let payload_len = SNAPSHOT_HEADER_BYTES
        + (def_count * SNAPSHOT_DEF_BYTES)
        + (bag_count * SNAPSHOT_BAG_BYTES)
        + (equip_count * SNAPSHOT_EQUIP_BYTES);
    let expected_len = payload_len + SNAPSHOT_TRAILER_BYTES;

    if bytes.len() != expected_len {
        return Err(InventoryError::InvalidSnapshot);
    }

    let expected_hash = sha256(&bytes[..payload_len]);
    if bytes[payload_len..expected_len] != expected_hash {
        return Err(InventoryError::InvalidSnapshot);
    }

    let mut parsed = Inventory::new();
    let mut pos = SNAPSHOT_HEADER_BYTES;

    let mut prev_def_id: Option<u16> = None;
    let mut di = 0;
    while di < def_count {
        let id = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
        if let Some(prev) = prev_def_id {
            if id <= prev {
                return Err(InventoryError::InvalidSnapshot);
            }
        }
        prev_def_id = Some(id);

        let max_stack = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]);
        if max_stack == 0 {
            return Err(InventoryError::InvalidSnapshot);
        }

        let equip_slot = match bytes[pos + 4] {
            0xFF => None,
            raw => match EquipSlot::from_u8(raw) {
                Some(slot) => Some(slot),
                None => return Err(InventoryError::InvalidSnapshot),
            },
        };

        let atk_bonus = i16::from_le_bytes([bytes[pos + 5], bytes[pos + 6]]);
        let def_bonus = i16::from_le_bytes([bytes[pos + 7], bytes[pos + 8]]);
        let spd_bonus = i16::from_le_bytes([bytes[pos + 9], bytes[pos + 10]]);

        parsed.register_item(ItemDef {
            id,
            max_stack,
            equip_slot,
            atk_bonus,
            def_bonus,
            spd_bonus,
        })?;
        pos += SNAPSHOT_DEF_BYTES;
        di += 1;
    }

    let mut prev_slot: Option<usize> = None;
    let mut si = 0;
    while si < bag_count {
        let slot_idx = usize::from(bytes[pos]);
        if slot_idx >= MAX_SLOTS {
            return Err(InventoryError::InvalidSnapshot);
        }
        if let Some(prev) = prev_slot {
            if slot_idx <= prev {
                return Err(InventoryError::InvalidSnapshot);
            }
        }
        prev_slot = Some(slot_idx);

        let item_id = u16::from_le_bytes([bytes[pos + 1], bytes[pos + 2]]);
        let qty = u16::from_le_bytes([bytes[pos + 3], bytes[pos + 4]]);
        let def = parsed
            .item_def(item_id)
            .ok_or(InventoryError::InvalidSnapshot)?;
        if qty == 0 || qty > def.max_stack {
            return Err(InventoryError::InvalidSnapshot);
        }

        parsed.slots[slot_idx] = Some(ItemStack { item_id, qty });
        pos += SNAPSHOT_BAG_BYTES;
        si += 1;
    }

    let mut prev_equip: Option<usize> = None;
    let mut ei = 0;
    while ei < equip_count {
        let eq_idx = usize::from(bytes[pos]);
        if eq_idx >= MAX_EQUIP_SLOTS {
            return Err(InventoryError::InvalidSnapshot);
        }
        if let Some(prev) = prev_equip {
            if eq_idx <= prev {
                return Err(InventoryError::InvalidSnapshot);
            }
        }
        prev_equip = Some(eq_idx);

        let item_id = u16::from_le_bytes([bytes[pos + 1], bytes[pos + 2]]);
        let def = parsed
            .item_def(item_id)
            .ok_or(InventoryError::InvalidSnapshot)?;
        match def.equip_slot {
            Some(slot) if slot.index() == eq_idx => {}
            _ => return Err(InventoryError::InvalidSnapshot),
        }

        parsed.equip[eq_idx] = Some(item_id);
        pos += SNAPSHOT_EQUIP_BYTES;
        ei += 1;
    }

    *dst = parsed;
    Ok(())
}

/// Decodes a canonical `GIL1` snapshot into a fresh [`Inventory`].
pub fn from_snapshot(bytes: &[u8]) -> Result<Inventory, InventoryError> {
    let mut inv = Inventory::new();
    decode_inventory(bytes, &mut inv)?;
    Ok(inv)
}

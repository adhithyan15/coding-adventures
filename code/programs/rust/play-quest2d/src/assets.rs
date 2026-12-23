//! # Content-Addressed `GAP1` Asset Pack, `GDQ1` Quest Pack & 8x8 Bitmap Font (`play-quest2d`)
//!
//! Packs every built-in asset—3 handcrafted quest regions (`Whispering Village`,
//! `Ember Ruins`, `Sunlit Shrine`), 4bpp tileset, 4bpp entity sprite sheet,
//! 95-glyph 8x8 4bpp bitmap font (`0x20..=0x7E`), region/sprite palettes, and
//! the `GDQ1` branching dialogue & quest graph—into a canonical `GAP1`
//! [`AssetPack`], encodes it to wire bytes, decodes it through
//! `game_asset_pack::decode`, and decodes the quest graph through
//! `dialogue_quest_vm::decode`.

use core::fmt;
use dialogue_quest_vm::{
    decode as decode_gdq1, encode as encode_gdq1, wire_len as gdq1_wire_len, Choice, Condition,
    DialogueError, DialogueGraph, DialogueNode, Effect, FixedText as DlgText, QuestState,
};
use game_asset_pack::{
    decode as decode_gap1, encode as encode_gap1, validate_asset_path, AssetError, AssetKind,
    AssetPack, DIGEST_BYTES,
};
use palette_indexed::{pack_row_into, BitDepth, Palette, PaletteError, Rgba8};
use physics2d_kinematic::{TileColliderGrid, TileSolidity, SUBPX_PER_PX};

/// Number of playable quest regions (`1..=3`).
pub const REGION_COUNT: u8 = 3;

/// Region width in 16x16 tiles (`24 * 16 = 384 px`).
pub const REGION_COLS: u16 = 24;

/// Region height in 16x16 tiles (`15 * 16 = 240 px`).
pub const REGION_ROWS: u16 = 15;

/// Total cells per region (`360`).
pub const REGION_CELLS: usize = (REGION_COLS as usize) * (REGION_ROWS as usize);

/// Logical tile edge length in pixels (`16`).
pub const TILE_PX: u32 = 16;

/// Logical tile edge length in `Q24.8` subpixels (`4096`).
pub const TILE_SUBPX: i32 = (TILE_PX as i32) * SUBPX_PER_PX;

/// Packed byte length of one 16x16 4bpp tile or sprite (`128` bytes).
pub const TILE_BYTES: usize = 8 * (TILE_PX as usize);

/// Number of background/world tiles in `tilesets/quest.4bpp`.
pub const BG_TILE_COUNT: usize = 8;

/// Number of 16x16 entity/FX sprites in `sprites/entities.4bpp`.
pub const SPRITE_COUNT: usize = 16;

/// Number of 8x8 ASCII glyphs in `sprites/font8x8.4bpp` (`0x20..=0x7E`).
pub const FONT_GLYPH_COUNT: usize = 95;

/// Packed byte length of one 8x8 4bpp font glyph (`32` bytes).
pub const FONT_GLYPH_BYTES: usize = 4 * 8;

/// Font sprite sheet ID used by `ui2d-hud-layout`.
pub const FONT_SHEET_ID: u16 = 1;

/// Entity sprite sheet ID used by `game-render-list`.
pub const ENTITY_SHEET_ID: u16 = 0;

/// Maximum asset entries allocated in the `play-quest2d` `AssetPack`.
pub const PACK_MAX_ASSETS: usize = 16;

/// Maximum payload bytes allocated in the `play-quest2d` `AssetPack`.
pub const PACK_MAX_PAYLOAD_BYTES: usize = 32_768;

/// Number of region palettes (`3`).
pub const REGION_PALETTE_COUNT: usize = 3;

/// Number of sprite palettes (`4`).
pub const SPRITE_PALETTE_COUNT: usize = 4;

/// Quest flag IDs stored in `dialogue_quest_vm::QuestState`.
pub mod quest_flags {
    /// Player spoke with the Village Elder and accepted the quest.
    pub const FLAG_ELDER_SPOKEN: u16 = 0;
    /// Village east gate to Ember Ruins is unlocked.
    pub const FLAG_VILLAGE_GATE_OPEN: u16 = 1;
    /// Blacksmith forged the Sun Blade after 2 Relic Shards were collected.
    pub const FLAG_BLADE_FORGED: u16 = 2;
    /// Ruin Guardian in Ember Ruins has been defeated.
    pub const FLAG_GUARDIAN_DEFEATED: u16 = 3;
    /// Shrine Spirit granted the Sunlit Blessing.
    pub const FLAG_SHRINE_BLESSED: u16 = 4;
    /// Entire 3-region adventure quest completed (`status=victory`).
    pub const FLAG_QUEST_COMPLETE: u16 = 5;
}

/// Quest counter IDs stored in `dialogue_quest_vm::QuestState`.
pub mod quest_counters {
    /// Relic Shards collected (`0..=2`).
    pub const COUNTER_SHARDS: u8 = 0;
    /// Ruin Guardians defeated (`0..=1`).
    pub const COUNTER_GUARDIAN_KILLS: u8 = 1;
    /// Helpful NPCs assisted (`0..=3`).
    pub const COUNTER_NPCS_HELPED: u8 = 2;
}

/// Dialogue entry node IDs in the `GDQ1` `DialogueGraph`.
pub mod dialogue_nodes {
    /// Elder greeting node (`0`).
    pub const ELDER_ENTRY: u16 = 0;
    /// Blacksmith greeting node (`3`).
    pub const BLACKSMITH_ENTRY: u16 = 3;
    /// Gatekeeper greeting node (`6`).
    pub const GATEKEEPER_ENTRY: u16 = 6;
    /// Shrine Spirit greeting node (`8`).
    pub const SHRINE_SPIRIT_ENTRY: u16 = 8;
}

/// Tile IDs stored inside region layouts and emitted in `DrawCommand::TileSpan`.
pub mod tile_id {
    /// Walkable grass/meadow floor (`0`).
    pub const GRASS: u16 = 0;
    /// Solid stone wall / tree boundary (`1`).
    pub const WALL: u16 = 1;
    /// Shallow water / lava hazard (`2`, slows or damages if stepped in).
    pub const HAZARD: u16 = 2;
    /// Locked/unlockable village gate (`3`, solid until `FLAG_VILLAGE_GATE_OPEN`).
    pub const GATE: u16 = 3;
    /// Region transition portal (`4`).
    pub const PORTAL: u16 = 4;
    /// Walkable stone ruin/shrine floor (`5`).
    pub const STONE_FLOOR: u16 = 5;
    /// Sunlit Shrine sacred altar (`6`).
    pub const ALTAR: u16 = 6;
    /// Solid outer border wall (`7`).
    pub const BORDER: u16 = 7;
}

/// Sprite frame indices inside `sprites/entities.4bpp` (`ENTITY_SHEET_ID = 0`).
pub mod sprite_id {
    /// Hero idle frame 0.
    pub const HERO_IDLE0: u16 = 0;
    /// Hero idle frame 1.
    pub const HERO_IDLE1: u16 = 1;
    /// Hero walk frame 0.
    pub const HERO_WALK0: u16 = 2;
    /// Hero walk frame 1.
    pub const HERO_WALK1: u16 = 3;
    /// Hero sword slash pose.
    pub const HERO_SLASH: u16 = 4;
    /// Village Elder NPC.
    pub const NPC_ELDER: u16 = 5;
    /// Village Blacksmith NPC.
    pub const NPC_BLACKSMITH: u16 = 6;
    /// Village Gatekeeper NPC.
    pub const NPC_GATEKEEPER: u16 = 7;
    /// Sunlit Shrine Spirit NPC.
    pub const NPC_SHRINE_SPIRIT: u16 = 8;
    /// Ember Ruins Wisp enemy.
    pub const ENEMY_WISP: u16 = 9;
    /// Ember Ruins Guardian boss.
    pub const ENEMY_GUARDIAN: u16 = 10;
    /// Collectible Relic Shard.
    pub const RELIC_SHARD: u16 = 11;
    /// Torch frame 0.
    pub const TORCH0: u16 = 12;
    /// Torch frame 1.
    pub const TORCH1: u16 = 13;
    /// Sword slash arc FX.
    pub const SLASH_ARC: u16 = 14;
    /// Victory / quest marker crown.
    pub const QUEST_STAR: u16 = 15;
}

/// Canonical relative asset paths inside the `GAP1` pack.
pub fn asset_paths() -> [&'static str; 9] {
    [
        "maps/region_1.map",
        "maps/region_2.map",
        "maps/region_3.map",
        "tilesets/quest.4bpp",
        "sprites/entities.4bpp",
        "sprites/font8x8.4bpp",
        "palettes/regions.pal",
        "palettes/sprites.pal",
        "quests/quest_pack.gdq1",
    ]
}

/// Typed asset pack and quest pack errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestAssetError {
    /// `game-asset-pack` error.
    Asset(AssetError),
    /// `dialogue-quest-vm` error.
    Dialogue(DialogueError),
    /// `palette-indexed` error.
    Palette(PaletteError),
    /// Missing or malformed asset payload.
    MalformedAsset(&'static str),
}

impl fmt::Display for QuestAssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(e) => write!(f, "asset pack error: {e}"),
            Self::Dialogue(e) => write!(f, "dialogue/quest pack error: {e}"),
            Self::Palette(e) => write!(f, "palette error: {e}"),
            Self::MalformedAsset(msg) => write!(f, "malformed asset: {msg}"),
        }
    }
}

impl std::error::Error for QuestAssetError {}

impl From<AssetError> for QuestAssetError {
    fn from(v: AssetError) -> Self {
        Self::Asset(v)
    }
}

impl From<DialogueError> for QuestAssetError {
    fn from(v: DialogueError) -> Self {
        Self::Dialogue(v)
    }
}

impl From<PaletteError> for QuestAssetError {
    fn from(v: PaletteError) -> Self {
        Self::Palette(v)
    }
}

/// Decoded layout and spawn coordinates for one quest region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionLayout {
    /// Region number (`1..=3`).
    pub region_id: u8,
    /// Human-readable region title.
    pub name: &'static str,
    /// `24x15` tile IDs in row-major order.
    pub tiles: [u16; REGION_CELLS],
    /// Hero spawn tile `(col, row)`.
    pub spawn_tile: (u16, u16),
    /// Portal destination tile `(col, row)` if present.
    pub portal_tile: Option<(u16, u16)>,
    /// Torch tile coordinates `(col, row)`.
    pub torches: [(u16, u16); 4],
    /// Active torch count (`<= 4`).
    pub torch_count: usize,
}

impl RegionLayout {
    /// Builds a [`TileColliderGrid`] from the region's tilemap and gate state.
    pub fn build_collider(&self, gate_open: bool) -> Result<TileColliderGrid, QuestAssetError> {
        let mut grid = TileColliderGrid::new(REGION_COLS, REGION_ROWS, TILE_SUBPX)
            .map_err(|_| QuestAssetError::MalformedAsset("invalid collider dimensions"))?;
        for row in 0..REGION_ROWS {
            for col in 0..REGION_COLS {
                let tid = self.tiles[(row as usize) * (REGION_COLS as usize) + (col as usize)];
                let sol = match tid {
                    tile_id::WALL | tile_id::BORDER | tile_id::ALTAR => TileSolidity::Solid,
                    tile_id::GATE if !gate_open => TileSolidity::Solid,
                    tile_id::HAZARD => TileSolidity::Hazard,
                    _ => TileSolidity::Empty,
                };
                grid.set_tile(col, row, sol)
                    .map_err(|_| QuestAssetError::MalformedAsset("invalid collider tile"))?;
            }
        }
        Ok(grid)
    }
}

/// All verified runtime assets decoded from `GAP1` and `GDQ1`.
#[derive(Clone, Debug)]
pub struct VerifiedAssets {
    /// 3 handcrafted quest regions.
    pub regions: [RegionLayout; 3],
    /// Packed 4bpp 16x16 world tiles (`BG_TILE_COUNT * TILE_BYTES`).
    pub world_tiles_4bpp: Vec<u8>,
    /// Packed 4bpp 16x16 entity sprites (`SPRITE_COUNT * TILE_BYTES`).
    pub entity_sprites_4bpp: Vec<u8>,
    /// Packed 4bpp 8x8 ASCII bitmap font (`FONT_GLYPH_COUNT * FONT_GLYPH_BYTES`).
    pub font_8x8_4bpp: Vec<u8>,
    /// 3 region palettes.
    pub region_palettes: [Palette; REGION_PALETTE_COUNT],
    /// 4 sprite/font palettes.
    pub sprite_palettes: [Palette; SPRITE_PALETTE_COUNT],
    /// Decoded `GDQ1` dialogue graph.
    pub dialogue_graph: DialogueGraph,
    /// Decoded `GDQ1` initial quest state.
    pub initial_quest: QuestState,
    /// SHA-256 digest of the canonical `GAP1` wire image.
    pub gap1_digest: [u8; DIGEST_BYTES],
    /// Total byte length of the `GAP1` wire image.
    pub gap1_wire_bytes: usize,
    /// SHA-256 digest of the canonical `GDQ1` wire image.
    pub gdq1_digest: [u8; DIGEST_BYTES],
    /// Total byte length of the `GDQ1` wire image.
    pub gdq1_wire_bytes: usize,
}

impl VerifiedAssets {
    /// Builds, encodes, decodes, and verifies the full `GAP1` + `GDQ1` asset bundle.
    pub fn load_verified() -> Result<Self, QuestAssetError> {
        let mut pack = AssetPack::new(PACK_MAX_ASSETS, PACK_MAX_PAYLOAD_BYTES)?;

        for region_id in 1..=REGION_COUNT {
            let layout = build_region_layout(region_id)?;
            let map_bytes = encode_region_map(&layout);
            let path = match region_id {
                1 => "maps/region_1.map",
                2 => "maps/region_2.map",
                _ => "maps/region_3.map",
            };
            let _ = pack.insert(AssetKind::LevelData, path, &map_bytes)?;
        }

        let tileset = build_world_tileset_4bpp()?;
        let _ = pack.insert(AssetKind::Tilemap, "tilesets/quest.4bpp", &tileset)?;

        let entities = build_entity_sprites_4bpp()?;
        let _ = pack.insert(AssetKind::SpriteSheet, "sprites/entities.4bpp", &entities)?;

        let font = build_font_8x8_4bpp()?;
        let _ = pack.insert(AssetKind::SpriteSheet, "sprites/font8x8.4bpp", &font)?;

        let reg_pals = build_region_palettes()?;
        let reg_pal_bytes = encode_palettes(&reg_pals);
        let _ = pack.insert(AssetKind::Palette, "palettes/regions.pal", &reg_pal_bytes)?;

        let spr_pals = build_sprite_palettes()?;
        let spr_pal_bytes = encode_palettes(&spr_pals);
        let _ = pack.insert(AssetKind::Palette, "palettes/sprites.pal", &spr_pal_bytes)?;

        let (graph, quest) = build_quest_dialogue_pack()?;
        let gdq_len = gdq1_wire_len(&graph);
        let mut gdq_buf = vec![0u8; gdq_len];
        let written = encode_gdq1(&graph, &quest, &mut gdq_buf)?;
        gdq_buf.truncate(written);
        let _ = pack.insert(
            AssetKind::ShaderOrScript,
            "quests/quest_pack.gdq1",
            &gdq_buf,
        )?;

        let gap_len = pack.encoded_size()?;
        let mut gap_wire = vec![0u8; gap_len];
        let gap_written = encode_gap1(&pack, &mut gap_wire)?;
        gap_wire.truncate(gap_written);

        let gap1_digest = coding_adventures_sha256::sha256(&gap_wire);
        let mut decoded_pack = AssetPack::new(PACK_MAX_ASSETS, PACK_MAX_PAYLOAD_BYTES)?;
        decode_gap1(&gap_wire, &mut decoded_pack)?;

        let r1 = decode_region_map(
            1,
            decoded_pack.payload_of(
                decoded_pack
                    .get_by_path("maps/region_1.map")
                    .ok_or(QuestAssetError::MalformedAsset("missing region_1.map"))?,
            ),
        )?;
        let r2 = decode_region_map(
            2,
            decoded_pack.payload_of(
                decoded_pack
                    .get_by_path("maps/region_2.map")
                    .ok_or(QuestAssetError::MalformedAsset("missing region_2.map"))?,
            ),
        )?;
        let r3 = decode_region_map(
            3,
            decoded_pack.payload_of(
                decoded_pack
                    .get_by_path("maps/region_3.map")
                    .ok_or(QuestAssetError::MalformedAsset("missing region_3.map"))?,
            ),
        )?;

        let world_tiles_4bpp = decoded_pack
            .payload_of(
                decoded_pack
                    .get_by_path("tilesets/quest.4bpp")
                    .ok_or(QuestAssetError::MalformedAsset("missing quest.4bpp"))?,
            )
            .to_vec();
        let entity_sprites_4bpp = decoded_pack
            .payload_of(
                decoded_pack
                    .get_by_path("sprites/entities.4bpp")
                    .ok_or(QuestAssetError::MalformedAsset("missing entities.4bpp"))?,
            )
            .to_vec();
        let font_8x8_4bpp = decoded_pack
            .payload_of(
                decoded_pack
                    .get_by_path("sprites/font8x8.4bpp")
                    .ok_or(QuestAssetError::MalformedAsset("missing font8x8.4bpp"))?,
            )
            .to_vec();

        if world_tiles_4bpp.len() != BG_TILE_COUNT * TILE_BYTES
            || entity_sprites_4bpp.len() != SPRITE_COUNT * TILE_BYTES
            || font_8x8_4bpp.len() != FONT_GLYPH_COUNT * FONT_GLYPH_BYTES
        {
            return Err(QuestAssetError::MalformedAsset(
                "unexpected 4bpp payload size",
            ));
        }

        let reg_pal_payload = decoded_pack.payload_of(
            decoded_pack
                .get_by_path("palettes/regions.pal")
                .ok_or(QuestAssetError::MalformedAsset("missing regions.pal"))?,
        );
        let spr_pal_payload = decoded_pack.payload_of(
            decoded_pack
                .get_by_path("palettes/sprites.pal")
                .ok_or(QuestAssetError::MalformedAsset("missing sprites.pal"))?,
        );
        let region_palettes = decode_palettes_3(reg_pal_payload)?;
        let sprite_palettes = decode_palettes_4(spr_pal_payload)?;

        let gdq_payload = decoded_pack.payload_of(
            decoded_pack
                .get_by_path("quests/quest_pack.gdq1")
                .ok_or(QuestAssetError::MalformedAsset("missing quest_pack.gdq1"))?,
        );
        let gdq1_digest = coding_adventures_sha256::sha256(gdq_payload);
        let gdq1_wire_bytes = gdq_payload.len();

        let mut dialogue_graph = DialogueGraph::new();
        let mut initial_quest = QuestState::new();
        decode_gdq1(gdq_payload, &mut dialogue_graph, &mut initial_quest)?;

        Ok(Self {
            regions: [r1, r2, r3],
            world_tiles_4bpp,
            entity_sprites_4bpp,
            font_8x8_4bpp,
            region_palettes,
            sprite_palettes,
            dialogue_graph,
            initial_quest,
            gap1_digest,
            gap1_wire_bytes: gap_wire.len(),
            gdq1_digest,
            gdq1_wire_bytes,
        })
    }

    /// Returns a reference to region `1..=3`.
    pub fn region(&self, region_id: u8) -> Result<&RegionLayout, QuestAssetError> {
        let idx = region_id
            .checked_sub(1)
            .ok_or(QuestAssetError::MalformedAsset("region_id must be 1..=3"))?;
        self.regions
            .get(idx as usize)
            .ok_or(QuestAssetError::MalformedAsset("region_id out of range"))
    }
}

/// Verifies `GAP1` path-traversal (`CWE-22`) hardening and `GDQ1` integrity.
pub fn verify_asset_pack_security() -> Result<VerifiedAssets, QuestAssetError> {
    let assets = VerifiedAssets::load_verified()?;
    for path in asset_paths() {
        validate_asset_path(path)?;
    }
    if validate_asset_path("../etc/passwd").is_ok()
        || validate_asset_path("/abs/path.bin").is_ok()
        || validate_asset_path("a\\b.bin").is_ok()
    {
        return Err(QuestAssetError::MalformedAsset(
            "CWE-22 path traversal check failed",
        ));
    }
    Ok(assets)
}

/// Verifies the `GDQ1` dialogue & quest pack roundtrip and flag/counter contracts.
pub fn verify_quest_pack_security() -> Result<VerifiedAssets, QuestAssetError> {
    let assets = verify_asset_pack_security()?;
    assets.dialogue_graph.validate()?;
    if assets.dialogue_graph.node_count() < 10 {
        return Err(QuestAssetError::MalformedAsset(
            "unexpectedly small dialogue graph",
        ));
    }
    Ok(assets)
}

// ---------------------------------------------------------------------------
// GDQ1 Dialogue & Quest Graph Builder
// ---------------------------------------------------------------------------

fn dtext(s: &str) -> Result<DlgText, QuestAssetError> {
    DlgText::from_str(s).map_err(QuestAssetError::Dialogue)
}

/// Builds the 12-node branching `DialogueGraph` for Elder, Blacksmith, Gatekeeper,
/// and Shrine Spirit.
pub fn build_quest_dialogue_pack() -> Result<(DialogueGraph, QuestState), QuestAssetError> {
    use quest_counters::*;
    use quest_flags::*;

    let mut g = DialogueGraph::new();

    // Node 0: Elder entry
    let n0 = DialogueNode::new(
        dtext("Elder")?,
        dtext("Ember Ruins stir. Gather 2 Relic Shards and bless the Shrine!")?,
    )
    .with_choice(
        Choice::new(dtext("Accept Quest (Open East Gate)")?, Some(1))
            .with_condition(Condition::FlagClear(FLAG_ELDER_SPOKEN))
            .with_effect(Effect::SetFlag(FLAG_ELDER_SPOKEN))?
            .with_effect(Effect::SetFlag(FLAG_VILLAGE_GATE_OPEN))?
            .with_effect(Effect::AddCounter(COUNTER_NPCS_HELPED, 1))?,
    )?
    .with_choice(Choice::new(dtext("Ask about the Ruins")?, Some(2)))?
    .with_choice(Choice::new(dtext("Farewell")?, None))?;
    g.add_node(n0)?;

    // Node 1: Elder after accepting
    let n1 = DialogueNode::new(
        dtext("Elder")?,
        dtext("The East Gate is open. Return to the Blacksmith with 2 Shards.")?,
    )
    .with_choice(Choice::new(dtext("Onward!")?, None))?;
    g.add_node(n1)?;

    // Node 2: Elder lore
    let n2 = DialogueNode::new(
        dtext("Elder")?,
        dtext("A Ruin Guardian seals the portal to the Sunlit Shrine.")?,
    )
    .with_choice(Choice::new(dtext("Back")?, Some(0)))?;
    g.add_node(n2)?;

    // Node 3: Blacksmith entry
    let n3 = DialogueNode::new(
        dtext("Blacksmith")?,
        dtext("Bring me 2 Relic Shards to temper your Sun Blade.")?,
    )
    .with_choice(
        Choice::new(dtext("Forge Sun Blade (2 Shards)")?, Some(4))
            .with_condition(Condition::CounterGe(COUNTER_SHARDS, 2))
            .with_effect(Effect::SetFlag(FLAG_BLADE_FORGED))?
            .with_effect(Effect::AddCounter(COUNTER_NPCS_HELPED, 1))?,
    )?
    .with_choice(Choice::new(dtext("Keep searching")?, Some(5)))?
    .with_choice(Choice::new(dtext("Leave")?, None))?;
    g.add_node(n3)?;

    // Node 4: Blacksmith forged
    let n4 = DialogueNode::new(
        dtext("Blacksmith")?,
        dtext("Your Sun Blade burns bright! Strike down the Ruin Guardian.")?,
    )
    .with_choice(Choice::new(dtext("Thank you")?, None))?;
    g.add_node(n4)?;

    // Node 5: Blacksmith hint
    let n5 = DialogueNode::new(
        dtext("Blacksmith")?,
        dtext("Search the north and south alcoves of Ember Ruins.")?,
    )
    .with_choice(Choice::new(dtext("Got it")?, None))?;
    g.add_node(n5)?;

    // Node 6: Gatekeeper entry
    let n6 = DialogueNode::new(
        dtext("Gatekeeper")?,
        dtext("Only those with the Elder's seal may pass into Ember Ruins.")?,
    )
    .with_choice(
        Choice::new(dtext("Show Elder's Seal")?, Some(7))
            .with_condition(Condition::FlagSet(FLAG_VILLAGE_GATE_OPEN)),
    )?
    .with_choice(Choice::new(dtext("Step back")?, None))?;
    g.add_node(n6)?;

    // Node 7: Gatekeeper open
    let n7 = DialogueNode::new(
        dtext("Gatekeeper")?,
        dtext("Safe travels, hero. The eastern bridge leads to Ember Ruins.")?,
    )
    .with_choice(Choice::new(dtext("Enter Ruins")?, None))?;
    g.add_node(n7)?;

    // Node 8: Shrine Spirit entry
    let n8 = DialogueNode::new(
        dtext("Shrine Spirit")?,
        dtext("Peace returns when the Guardian falls and 2 Shards shine.")?,
    )
    .with_choice(
        Choice::new(dtext("Claim Sunlit Blessing")?, Some(9))
            .with_condition(Condition::FlagSet(FLAG_GUARDIAN_DEFEATED))
            .with_effect(Effect::SetFlag(FLAG_SHRINE_BLESSED))?
            .with_effect(Effect::SetFlag(FLAG_QUEST_COMPLETE))?
            .with_effect(Effect::AddCounter(COUNTER_NPCS_HELPED, 1))?,
    )?
    .with_choice(Choice::new(dtext("Meditate")?, Some(10)))?
    .with_choice(Choice::new(dtext("Leave")?, None))?;
    g.add_node(n8)?;

    // Node 9: Victory
    let n9 = DialogueNode::new(
        dtext("Shrine Spirit")?,
        dtext("The Sunlit Shrine is restored! Victory is yours, hero.")?,
    )
    .with_choice(Choice::new(dtext("Celebrate")?, None))?;
    g.add_node(n9)?;

    // Node 10: Meditate
    let n10 = DialogueNode::new(
        dtext("Shrine Spirit")?,
        dtext("Light reveals what shadow hides. Seek the Guardian first.")?,
    )
    .with_choice(Choice::new(dtext("Back")?, Some(8)))?;
    g.add_node(n10)?;

    g.validate()?;
    Ok((g, QuestState::new()))
}

// ---------------------------------------------------------------------------
// 3 Handcrafted Quest Regions (24x15 tiles)
// ---------------------------------------------------------------------------

fn build_region_layout(region_id: u8) -> Result<RegionLayout, QuestAssetError> {
    let mut tiles = [tile_id::GRASS; REGION_CELLS];

    // Outer border
    for row in 0..REGION_ROWS {
        for col in 0..REGION_COLS {
            if row == 0 || row + 1 == REGION_ROWS || col == 0 || col + 1 == REGION_COLS {
                tiles[(row as usize) * (REGION_COLS as usize) + (col as usize)] = tile_id::BORDER;
            }
        }
    }

    match region_id {
        1 => {
            // Whispering Village
            for row in 2..=12 {
                tiles[(row * REGION_COLS + 18) as usize] = tile_id::WALL;
            }
            // Opening at row 7 for gatekeeper & gate
            tiles[(7 * REGION_COLS + 18) as usize] = tile_id::GRASS;
            tiles[(7 * REGION_COLS + 21) as usize] = tile_id::GATE;
            tiles[(7 * REGION_COLS + 22) as usize] = tile_id::PORTAL;

            // Decorative stone path in village center
            for col in 3..=20 {
                tiles[(7 * REGION_COLS + col) as usize] = tile_id::STONE_FLOOR;
            }
            for row in 4..=7 {
                tiles[(row * REGION_COLS + 6) as usize] = tile_id::STONE_FLOOR;
                tiles[(row * REGION_COLS + 12) as usize] = tile_id::STONE_FLOOR;
            }

            Ok(RegionLayout {
                region_id: 1,
                name: "Whispering Village",
                tiles,
                spawn_tile: (3, 7),
                portal_tile: Some((22, 7)),
                torches: [(5, 4), (13, 3), (20, 6), (0, 0)],
                torch_count: 3,
            })
        }
        2 => {
            // Ember Ruins
            for tile in tiles.iter_mut() {
                if *tile != tile_id::BORDER {
                    *tile = tile_id::STONE_FLOOR;
                }
            }
            // Ruin pillars
            for col in [6u16, 15] {
                for row in [5u16, 9] {
                    tiles[(row * REGION_COLS + col) as usize] = tile_id::WALL;
                }
            }
            // Lava hazard alcoves (avoiding main path row 7)
            tiles[(2 * REGION_COLS + 10) as usize] = tile_id::HAZARD;
            tiles[(12 * REGION_COLS + 10) as usize] = tile_id::HAZARD;
            // East portal to Sunlit Shrine
            tiles[(7 * REGION_COLS + 22) as usize] = tile_id::PORTAL;

            Ok(RegionLayout {
                region_id: 2,
                name: "Ember Ruins",
                tiles,
                spawn_tile: (2, 7),
                portal_tile: Some((22, 7)),
                torches: [(4, 5), (12, 6), (19, 5), (0, 0)],
                torch_count: 3,
            })
        }
        3 => {
            // Sunlit Shrine
            for row in 4..=10 {
                for col in 8..=18 {
                    tiles[(row * REGION_COLS + col) as usize] = tile_id::STONE_FLOOR;
                }
            }
            for col in 3..=8 {
                tiles[(7 * REGION_COLS + col) as usize] = tile_id::STONE_FLOOR;
            }
            tiles[(7 * REGION_COLS + 13) as usize] = tile_id::ALTAR;

            Ok(RegionLayout {
                region_id: 3,
                name: "Sunlit Shrine",
                tiles,
                spawn_tile: (3, 7),
                portal_tile: None,
                torches: [(9, 5), (9, 9), (15, 5), (15, 9)],
                torch_count: 4,
            })
        }
        _ => Err(QuestAssetError::MalformedAsset("invalid region_id")),
    }
}

fn encode_region_map(layout: &RegionLayout) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + REGION_CELLS * 2 + layout.torches.len() * 4);
    out.push(layout.region_id);
    out.push(layout.spawn_tile.0 as u8);
    out.push(layout.spawn_tile.1 as u8);
    match layout.portal_tile {
        Some((px, py)) => {
            out.push(1);
            out.push(px as u8);
            out.push(py as u8);
        }
        None => {
            out.push(0);
            out.push(0);
            out.push(0);
        }
    }
    out.push(layout.torch_count as u8);
    for &(tx, ty) in &layout.torches {
        out.push(tx as u8);
        out.push(ty as u8);
    }
    for &tid in &layout.tiles {
        out.extend_from_slice(&tid.to_le_bytes());
    }
    out
}

fn decode_region_map(region_id: u8, bytes: &[u8]) -> Result<RegionLayout, QuestAssetError> {
    let expected = 15 + REGION_CELLS * 2;
    if bytes.len() != expected || bytes[0] != region_id {
        return Err(QuestAssetError::MalformedAsset("corrupt region map"));
    }
    let spawn_tile = (bytes[1] as u16, bytes[2] as u16);
    let portal_tile = if bytes[3] == 1 {
        Some((bytes[4] as u16, bytes[5] as u16))
    } else {
        None
    };
    let torch_count = (bytes[6] as usize).min(4);
    let mut torches = [(0u16, 0u16); 4];
    for (i, slot) in torches.iter_mut().enumerate() {
        *slot = (bytes[7 + i * 2] as u16, bytes[8 + i * 2] as u16);
    }
    let mut tiles = [tile_id::GRASS; REGION_CELLS];
    let tile_data = &bytes[15..];
    for (i, tile) in tiles.iter_mut().enumerate() {
        *tile = u16::from_le_bytes([tile_data[i * 2], tile_data[i * 2 + 1]]);
    }
    let name = match region_id {
        1 => "Whispering Village",
        2 => "Ember Ruins",
        3 => "Sunlit Shrine",
        _ => return Err(QuestAssetError::MalformedAsset("invalid region_id")),
    };
    Ok(RegionLayout {
        region_id,
        name,
        tiles,
        spawn_tile,
        portal_tile,
        torches,
        torch_count,
    })
}

// ---------------------------------------------------------------------------
// 4bpp Tileset, Entity Sprites, 8x8 Bitmap Font & Palettes
// ---------------------------------------------------------------------------

fn pack_16x16_tile(rows: &[[u8; 16]; 16]) -> Result<[u8; TILE_BYTES], QuestAssetError> {
    let mut out = [0u8; TILE_BYTES];
    for (y, row) in rows.iter().enumerate() {
        pack_row_into(BitDepth::Bpp4, row, &mut out[y * 8..(y + 1) * 8])?;
    }
    Ok(out)
}

fn build_world_tileset_4bpp() -> Result<Vec<u8>, QuestAssetError> {
    let mut out = Vec::with_capacity(BG_TILE_COUNT * TILE_BYTES);
    for tid in 0..BG_TILE_COUNT {
        let mut grid = [[0u8; 16]; 16];
        for (y, row) in grid.iter_mut().enumerate() {
            for (x, px) in row.iter_mut().enumerate() {
                *px = match tid as u16 {
                    tile_id::GRASS => {
                        if (x + y * 3) % 11 == 0 {
                            2
                        } else {
                            1
                        }
                    }
                    tile_id::WALL | tile_id::BORDER => {
                        if x == 0 || y == 0 || x == 15 || y == 15 {
                            4
                        } else if (x + y) % 4 == 0 {
                            3
                        } else {
                            5
                        }
                    }
                    tile_id::HAZARD => {
                        if (x + y) % 3 == 0 {
                            7
                        } else {
                            6
                        }
                    }
                    tile_id::GATE => {
                        if x % 4 == 0 || y == 4 || y == 11 {
                            8
                        } else {
                            3
                        }
                    }
                    tile_id::PORTAL => {
                        let dx = (x as i32) - 8;
                        let dy = (y as i32) - 8;
                        let d2 = dx * dx + dy * dy;
                        if d2 <= 16 {
                            11
                        } else if d2 <= 36 {
                            10
                        } else {
                            9
                        }
                    }
                    tile_id::STONE_FLOOR => {
                        if x == 0 || y == 0 {
                            12
                        } else {
                            13
                        }
                    }
                    tile_id::ALTAR => {
                        if (4..=11).contains(&x) && (4..=11).contains(&y) {
                            14
                        } else {
                            12
                        }
                    }
                    _ => 1,
                };
            }
        }
        out.extend_from_slice(&pack_16x16_tile(&grid)?);
    }
    Ok(out)
}

fn build_entity_sprites_4bpp() -> Result<Vec<u8>, QuestAssetError> {
    let mut out = Vec::with_capacity(SPRITE_COUNT * TILE_BYTES);
    for sid in 0..SPRITE_COUNT {
        let mut grid = [[0u8; 16]; 16];
        for (y, row) in grid.iter_mut().enumerate() {
            for (x, px) in row.iter_mut().enumerate() {
                let in_body = (4..=11).contains(&x) && (3..=13).contains(&y);
                let in_head = (5..=10).contains(&x) && (2..=6).contains(&y);
                *px = match sid as u16 {
                    sprite_id::HERO_IDLE0
                    | sprite_id::HERO_IDLE1
                    | sprite_id::HERO_WALK0
                    | sprite_id::HERO_WALK1 => {
                        if in_head {
                            2
                        } else if in_body {
                            if sid as u16 == sprite_id::HERO_WALK1 && y > 10 && x % 2 == 0 {
                                4
                            } else {
                                3
                            }
                        } else {
                            0
                        }
                    }
                    sprite_id::HERO_SLASH | sprite_id::SLASH_ARC => {
                        if (x >= 10 && (4..=11).contains(&y)) || in_body {
                            5
                        } else {
                            0
                        }
                    }
                    sprite_id::NPC_ELDER
                    | sprite_id::NPC_BLACKSMITH
                    | sprite_id::NPC_GATEKEEPER
                    | sprite_id::NPC_SHRINE_SPIRIT => {
                        if in_head {
                            2
                        } else if in_body {
                            6 + ((sid as u8) % 4)
                        } else {
                            0
                        }
                    }
                    sprite_id::ENEMY_WISP | sprite_id::ENEMY_GUARDIAN => {
                        let pad = if sid as u16 == sprite_id::ENEMY_GUARDIAN {
                            2
                        } else {
                            4
                        };
                        if x >= pad && x <= 15 - pad && y >= pad && y <= 15 - pad {
                            if (x + y) % 5 == 0 {
                                11
                            } else {
                                10
                            }
                        } else {
                            0
                        }
                    }
                    sprite_id::RELIC_SHARD => {
                        let dx = (x as i32 - 8).abs();
                        let dy = (y as i32 - 8).abs();
                        if dx + dy <= 5 {
                            12
                        } else {
                            0
                        }
                    }
                    sprite_id::TORCH0 | sprite_id::TORCH1 => {
                        if (6..=9).contains(&x) && (7..=13).contains(&y) {
                            8
                        } else if (5..=10).contains(&x) && (2..=6).contains(&y) {
                            if (sid as u16 == sprite_id::TORCH1 && x == 5) || y < 4 {
                                13
                            } else {
                                12
                            }
                        } else {
                            0
                        }
                    }
                    _ => {
                        if (5..=10).contains(&x) && (5..=10).contains(&y) {
                            14
                        } else {
                            0
                        }
                    }
                };
            }
        }
        out.extend_from_slice(&pack_16x16_tile(&grid)?);
    }
    Ok(out)
}

/// Crisp 8x8 4bpp bitmap font covering printable ASCII `0x20..=0x7E` (`95` glyphs).
fn build_font_8x8_4bpp() -> Result<Vec<u8>, QuestAssetError> {
    let mut out = Vec::with_capacity(FONT_GLYPH_COUNT * FONT_GLYPH_BYTES);
    for code in 0x20u8..=0x7Eu8 {
        let rows = glyph_bitmap_8x8(code);
        for &bits in &rows {
            let mut row = [0u8; 8];
            for (col, px) in row.iter_mut().enumerate() {
                if ((bits >> (7 - col)) & 1) != 0 {
                    *px = 15;
                }
            }
            let mut packed = [0u8; 4];
            pack_row_into(BitDepth::Bpp4, &row, &mut packed)?;
            out.extend_from_slice(&packed);
        }
    }
    Ok(out)
}

/// Minimal crisp 8x8 1bpp-per-row font table for HUD & dialogue ASCII text.
const fn glyph_bitmap_8x8(ch: u8) -> [u8; 8] {
    match ch {
        b' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        b'!' => [0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x18, 0x00],
        b':' => [0x00, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00],
        b'/' => [0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x00, 0x00],
        b'-' => [0x00, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x00, 0x00],
        b'.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00],
        b',' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x30],
        b'(' => [0x0C, 0x18, 0x30, 0x30, 0x30, 0x18, 0x0C, 0x00],
        b')' => [0x30, 0x18, 0x0C, 0x0C, 0x0C, 0x18, 0x30, 0x00],
        b'>' => [0x60, 0x30, 0x18, 0x0C, 0x18, 0x30, 0x60, 0x00],
        b'0' => [0x3C, 0x66, 0x6E, 0x76, 0x66, 0x66, 0x3C, 0x00],
        b'1' => [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00],
        b'2' => [0x3C, 0x66, 0x06, 0x1C, 0x30, 0x60, 0x7E, 0x00],
        b'3' => [0x3C, 0x66, 0x06, 0x1C, 0x06, 0x66, 0x3C, 0x00],
        b'4' => [0x0C, 0x1C, 0x3C, 0x6C, 0x7E, 0x0C, 0x0C, 0x00],
        b'5' => [0x7E, 0x60, 0x7C, 0x06, 0x06, 0x66, 0x3C, 0x00],
        b'6' => [0x3C, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x3C, 0x00],
        b'7' => [0x7E, 0x06, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x00],
        b'8' => [0x3C, 0x66, 0x66, 0x3C, 0x66, 0x66, 0x3C, 0x00],
        b'9' => [0x3C, 0x66, 0x66, 0x3E, 0x06, 0x0C, 0x38, 0x00],
        b'A' | b'a' => [0x18, 0x3C, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x00],
        b'B' | b'b' => [0x7C, 0x66, 0x66, 0x7C, 0x66, 0x66, 0x7C, 0x00],
        b'C' | b'c' => [0x3C, 0x66, 0x60, 0x60, 0x60, 0x66, 0x3C, 0x00],
        b'D' | b'd' => [0x78, 0x6C, 0x66, 0x66, 0x66, 0x6C, 0x78, 0x00],
        b'E' | b'e' => [0x7E, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x7E, 0x00],
        b'F' | b'f' => [0x7E, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x60, 0x00],
        b'G' | b'g' => [0x3C, 0x66, 0x60, 0x6E, 0x66, 0x66, 0x3E, 0x00],
        b'H' | b'h' => [0x66, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0x00],
        b'I' | b'i' => [0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00],
        b'J' | b'j' => [0x1E, 0x0C, 0x0C, 0x0C, 0x6C, 0x6C, 0x38, 0x00],
        b'K' | b'k' => [0x66, 0x6C, 0x78, 0x70, 0x78, 0x6C, 0x66, 0x00],
        b'L' | b'l' => [0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x7E, 0x00],
        b'M' | b'm' => [0x63, 0x77, 0x7F, 0x6B, 0x63, 0x63, 0x63, 0x00],
        b'N' | b'n' => [0x66, 0x76, 0x7E, 0x7E, 0x6E, 0x66, 0x66, 0x00],
        b'O' | b'o' => [0x3C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00],
        b'P' | b'p' => [0x7C, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0x00],
        b'Q' | b'q' => [0x3C, 0x66, 0x66, 0x66, 0x6A, 0x6C, 0x36, 0x00],
        b'R' | b'r' => [0x7C, 0x66, 0x66, 0x7C, 0x6C, 0x66, 0x66, 0x00],
        b'S' | b's' => [0x3C, 0x66, 0x60, 0x3C, 0x06, 0x66, 0x3C, 0x00],
        b'T' | b't' => [0x7E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00],
        b'U' | b'u' => [0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00],
        b'V' | b'v' => [0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x00],
        b'W' | b'w' => [0x63, 0x63, 0x63, 0x6B, 0x7F, 0x77, 0x63, 0x00],
        b'X' | b'x' => [0x66, 0x66, 0x3C, 0x18, 0x3C, 0x66, 0x66, 0x00],
        b'Y' | b'y' => [0x66, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x18, 0x00],
        b'Z' | b'z' => [0x7E, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x7E, 0x00],
        _ => [0x3C, 0x66, 0x06, 0x1C, 0x18, 0x00, 0x18, 0x00],
    }
}

fn build_region_palettes() -> Result<[Palette; REGION_PALETTE_COUNT], QuestAssetError> {
    let base: [Rgba8; 16] = [
        [14, 18, 24, 255],
        [42, 118, 62, 255],   // 1: grass
        [56, 144, 78, 255],   // 2: grass highlight
        [84, 78, 72, 255],    // 3: wall stone
        [48, 44, 42, 255],    // 4: border dark
        [110, 102, 92, 255],  // 5: wall highlight
        [196, 68, 32, 255],   // 6: hazard
        [244, 140, 48, 255],  // 7: hazard bright
        [152, 108, 60, 255],  // 8: gate wood
        [60, 120, 210, 255],  // 9: portal outer
        [110, 190, 250, 255], // 10: portal mid
        [220, 248, 255, 255], // 11: portal core
        [96, 92, 104, 255],   // 12: stone edge
        [124, 120, 134, 255], // 13: stone floor
        [242, 210, 88, 255],  // 14: altar gold
        [255, 255, 255, 255], // 15: white
    ];
    let mut ruins = base;
    ruins[1] = [58, 42, 46, 255];
    ruins[2] = [78, 56, 60, 255];
    let mut shrine = base;
    shrine[1] = [58, 148, 98, 255];
    shrine[13] = [210, 216, 224, 255];
    Ok([
        Palette::from_colors(BitDepth::Bpp4, &base)?,
        Palette::from_colors(BitDepth::Bpp4, &ruins)?,
        Palette::from_colors(BitDepth::Bpp4, &shrine)?,
    ])
}

fn build_sprite_palettes() -> Result<[Palette; SPRITE_PALETTE_COUNT], QuestAssetError> {
    let main_pal: [Rgba8; 16] = [
        [0, 0, 0, 0],         // 0: transparent
        [20, 24, 34, 255],    // 1: outline
        [246, 206, 168, 255], // 2: skin
        [52, 136, 232, 255],  // 3: hero tunic
        [36, 88, 172, 255],   // 4: hero shadow
        [240, 246, 255, 255], // 5: steel slash
        [160, 118, 212, 255], // 6: elder robe
        [212, 116, 68, 255],  // 7: blacksmith apron
        [124, 88, 56, 255],   // 8: wood/gatekeeper
        [120, 236, 248, 255], // 9: spirit aura
        [208, 48, 64, 255],   // 10: guardian/wisp
        [252, 138, 72, 255],  // 11: guardian core
        [250, 214, 72, 255],  // 12: relic gold / flame
        [255, 116, 42, 255],  // 13: torch flame
        [255, 244, 140, 255], // 14: quest star
        [255, 255, 255, 255], // 15: font white
    ];
    let p = Palette::from_colors(BitDepth::Bpp4, &main_pal)?;
    Ok([p, p, p, p])
}

fn encode_palettes(pals: &[Palette]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pals.len() * 16 * 4);
    for pal in pals {
        for c in pal.active_entries() {
            out.extend_from_slice(c);
        }
    }
    out
}

fn decode_palettes_3(bytes: &[u8]) -> Result<[Palette; 3], QuestAssetError> {
    if bytes.len() != 3 * 16 * 4 {
        return Err(QuestAssetError::MalformedAsset("bad region palette len"));
    }
    Ok([
        decode_one_palette(&bytes[0..64])?,
        decode_one_palette(&bytes[64..128])?,
        decode_one_palette(&bytes[128..192])?,
    ])
}

fn decode_palettes_4(bytes: &[u8]) -> Result<[Palette; 4], QuestAssetError> {
    if bytes.len() != 4 * 16 * 4 {
        return Err(QuestAssetError::MalformedAsset("bad sprite palette len"));
    }
    Ok([
        decode_one_palette(&bytes[0..64])?,
        decode_one_palette(&bytes[64..128])?,
        decode_one_palette(&bytes[128..192])?,
        decode_one_palette(&bytes[192..256])?,
    ])
}

fn decode_one_palette(bytes: &[u8]) -> Result<Palette, QuestAssetError> {
    let mut colors: [Rgba8; 16] = [[0, 0, 0, 255]; 16];
    for (i, c) in colors.iter_mut().enumerate() {
        let base = i * 4;
        *c = [
            bytes[base],
            bytes[base + 1],
            bytes[base + 2],
            bytes[base + 3],
        ];
    }
    Ok(Palette::from_colors(BitDepth::Bpp4, &colors)?)
}

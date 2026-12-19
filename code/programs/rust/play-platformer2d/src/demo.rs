//! # Attract-Mode Autopilot (`--demo`)
//!
//! A tiny deterministic "input script generator": each frame it inspects the
//! integer game state and emits the controller buttons a cautious speed-runner
//! would hold. Because it reads only fixed-point state, the same stage and
//! seed always produce the same button stream — the demo is a replayable
//! script, just one that is computed instead of stored.
//!
//! ```text
//!   always hold RIGHT
//!   if grounded and (wall | pit | spikes | beetle) ahead  -> press JUMP
//!   if airborne and still rising                          -> keep JUMP held (full height)
//!   otherwise                                             -> release JUMP (re-arms the edge)
//! ```
//!
//! It is tuned to clear stage 1 deterministically; later stages make good
//! attract-mode footage even when the autopilot occasionally stumbles.

use crate::game::{EntityKind, Game, PlayerState, TILE_SUBPX};
use crate::script::{BUTTON_JUMP, BUTTON_RIGHT};
use physics2d_kinematic::{TileSolidity, SUBPX_PER_PX};

/// Look-ahead distance for walls, in pixels.
const WALL_PROBE_PX: i32 = 6;
/// Look-ahead distance for gaps, in pixels.
const GAP_PROBE_PX: i32 = 10;
/// Look-ahead distance for spikes, in pixels.
const HAZARD_PROBE_PX: i32 = 20;
/// Look-ahead distance for patrolling beetles, in pixels.
const ENEMY_PROBE_PX: i32 = 40;
/// Drops at most this many tiles deep are walked off instead of jumped.
const GAP_DEPTH_TILES: i32 = 5;

/// Buttons the autopilot holds this frame (`BUTTON_*` mask).
pub fn autopilot_buttons(game: &Game) -> u8 {
    if game.player_state() != PlayerState::Playing {
        return 0;
    }
    let stage = game.stage();
    let b = game.body();
    let px = SUBPX_PER_PX;
    let front = i64::from(b.x) + i64::from(b.w);
    let tile = i64::from(TILE_SUBPX);
    let to_tile = |sub: i64| -> i32 {
        // Stage coordinates are bounded by 256 tiles * 4096 subpx; fits i32.
        sub.div_euclid(tile) as i32
    };
    let head_ty = to_tile(i64::from(b.y));
    let feet_ty = to_tile(i64::from(b.y) + i64::from(b.h) - 1);

    let wall_tx = to_tile(front + i64::from(WALL_PROBE_PX * px));
    let wall = (head_ty..=feet_ty).any(|ty| stage.solidity(wall_tx, ty) == TileSolidity::Solid);

    // A "gap" is a pit: no floor within GAP_DEPTH_TILES below the probe. A
    // shallow ledge drop is simply walked off (jumping it overshoots).
    let gap_tx = to_tile(front + i64::from(GAP_PROBE_PX * px));
    let gap = !(1..=GAP_DEPTH_TILES).any(|d| {
        matches!(
            stage.solidity(gap_tx, feet_ty + d),
            TileSolidity::Solid | TileSolidity::OneWayPlatform
        )
    });

    let hazard = (0..=HAZARD_PROBE_PX / 4).any(|k| {
        let tx = to_tile(front + i64::from(k * 4 * px));
        stage.solidity(tx, feet_ty) == TileSolidity::Hazard
            || stage.solidity(tx, feet_ty + 1) == TileSolidity::Hazard
    });

    let enemy = game.entities().iter().any(|(_, e)| {
        if e.kind != EntityKind::Patrol {
            return false;
        }
        let dx = i64::from(e.x) - front;
        let vertical = i64::from(e.y) < i64::from(b.y) + i64::from(b.h)
            && i64::from(b.y) < i64::from(e.y) + i64::from(e.h);
        vertical && (0..=i64::from(ENEMY_PROBE_PX * px)).contains(&dx)
    });

    let mut buttons = BUTTON_RIGHT;
    if b.grounded {
        if wall || gap || hazard || enemy {
            buttons |= BUTTON_JUMP;
        }
    } else if b.vy < 0 {
        buttons |= BUTTON_JUMP;
    }
    buttons
}

//! # Deterministic `--demo` Quest Autopilot & Input Script Parser (`play-quest2d`)
//!
//! Drives the built-in 3-region quest showcase using `game-grid-nav` A*
//! pathfinding, `dialogue-quest-vm` + `ui2d-hud-layout` `MenuList` selection,
//! Relic Shard collection, Ruin Guardian combat, and Sunlit Shrine blessing.

use crate::assets::{quest_flags, REGION_CELLS};
use crate::sim::{
    ActorKind, QuestWorld, BTN_DOWN, BTN_INTERACT, BTN_LEFT, BTN_RIGHT, BTN_SLASH, BTN_UP,
};
use core::fmt;
use game_grid_nav::{NavCoord, NavOutcome};
use physics2d_kinematic::SUBPX_PER_PX;

/// Maximum byte length of `--script` input (`CWE-400`).
pub const MAX_SCRIPT_BYTES: usize = 4_096;

/// Maximum number of steps in an [`InputScript`] (`CWE-400`).
pub const MAX_SCRIPT_STEPS: usize = 512;

/// Maximum frames per script step (`CWE-400`).
pub const MAX_STEP_FRAMES: u32 = 3_600;

/// A single validated script step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptStep {
    /// Button bitmask for this step.
    pub buttons: u16,
    /// Number of frames to hold `buttons`.
    pub frames: u32,
}

/// Bounded deterministic input script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputScript {
    /// Ordered script steps.
    pub steps: Vec<ScriptStep>,
}

impl InputScript {
    /// Returns the button mask for `frame_index` (0-based).
    pub fn buttons_at(&self, frame_index: u32) -> u16 {
        let mut elapsed = 0u32;
        for step in &self.steps {
            let next = elapsed.saturating_add(step.frames);
            if frame_index < next {
                return step.buttons;
            }
            elapsed = next;
        }
        0
    }
}

/// Script parsing errors (`CWE-20` / `CWE-400`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptError {
    /// Script exceeded [`MAX_SCRIPT_BYTES`].
    TooLong,
    /// Script was empty.
    Empty,
    /// Step count exceeded [`MAX_SCRIPT_STEPS`].
    TooManySteps,
    /// Invalid token syntax.
    InvalidToken(String),
    /// Frame count was `0` or exceeded [`MAX_STEP_FRAMES`].
    InvalidFrameCount,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "script exceeds {MAX_SCRIPT_BYTES} bytes"),
            Self::Empty => write!(f, "script cannot be empty"),
            Self::TooManySteps => write!(f, "script exceeds {MAX_SCRIPT_STEPS} steps"),
            Self::InvalidToken(tok) => write!(f, "invalid script token '{tok}'"),
            Self::InvalidFrameCount => {
                write!(f, "script step frames must be 1..={MAX_STEP_FRAMES}")
            }
        }
    }
}

impl std::error::Error for ScriptError {}

/// Parses a bounded script string such as `"R:12 I:1 U:4 S:2"`.
pub fn parse_script(raw: &str) -> Result<InputScript, ScriptError> {
    if raw.len() > MAX_SCRIPT_BYTES {
        return Err(ScriptError::TooLong);
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ScriptError::Empty);
    }

    let mut steps = Vec::new();
    for tok in trimmed.split_whitespace() {
        if steps.len() >= MAX_SCRIPT_STEPS {
            return Err(ScriptError::TooManySteps);
        }
        let (keys_str, frames_str) = match tok.split_once(':') {
            Some(pair) => pair,
            None => (tok, "1"),
        };
        if keys_str.is_empty() {
            return Err(ScriptError::InvalidToken(tok.to_string()));
        }
        let frames: u32 = frames_str
            .parse()
            .map_err(|_| ScriptError::InvalidFrameCount)?;
        if frames == 0 || frames > MAX_STEP_FRAMES {
            return Err(ScriptError::InvalidFrameCount);
        }
        let mut buttons = 0u16;
        for ch in keys_str.chars() {
            match ch {
                'L' | 'l' => buttons |= BTN_LEFT,
                'R' | 'r' => buttons |= BTN_RIGHT,
                'U' | 'u' => buttons |= BTN_UP,
                'D' | 'd' => buttons |= BTN_DOWN,
                'S' | 's' | 'A' | 'a' => buttons |= BTN_SLASH,
                'I' | 'i' | 'E' | 'e' => buttons |= BTN_INTERACT,
                'W' | 'w' | '.' => {}
                _ => return Err(ScriptError::InvalidToken(tok.to_string())),
            }
        }
        steps.push(ScriptStep { buttons, frames });
    }

    if steps.is_empty() {
        return Err(ScriptError::Empty);
    }
    Ok(InputScript { steps })
}

/// Computes the next deterministic `--demo` autopilot input mask for `world`.
pub fn decide_demo_input(world: &mut QuestWorld) -> u16 {
    if world.is_victory() {
        return 0;
    }

    // If a dialogue is active, confirm choice 0 (edge-triggered).
    if world.dialogue.active_node().is_some() {
        return if (world.prev_buttons & BTN_INTERACT) == 0 {
            BTN_INTERACT
        } else {
            0
        };
    }

    let (hx, hy) = world.hero_tile();

    match world.region_id {
        1 => {
            if !world
                .quest
                .flag(quest_flags::FLAG_ELDER_SPOKEN)
                .unwrap_or(false)
            {
                let target = (6, 6);
                if hx.abs_diff(target.0) <= 1 && hy.abs_diff(target.1) <= 1 {
                    return if (world.prev_buttons & BTN_INTERACT) == 0 {
                        BTN_INTERACT
                    } else {
                        0
                    };
                }
                return steer_toward(world, target);
            }
            steer_toward(world, (22, 7))
        }
        2 => {
            // Collect any remaining Relic Shard first
            if let Some(shard_tile) = find_nearest_alive(world, ActorKind::RelicShard) {
                return steer_toward(world, shard_tile);
            }
            // Defeat Ruin Guardian
            if !world
                .quest
                .flag(quest_flags::FLAG_GUARDIAN_DEFEATED)
                .unwrap_or(false)
            {
                if let Some(guard_tile) = find_nearest_alive(world, ActorKind::RuinGuardian) {
                    if let (Some(hb), Some(gb)) = (
                        world.bodies.get(world.hero_id),
                        find_actor_body(world, ActorKind::RuinGuardian),
                    ) {
                        let dx = (hb.x - gb.x).abs();
                        let dy = (hb.y - gb.y).abs();
                        if dx <= 22 * SUBPX_PER_PX && dy <= 22 * SUBPX_PER_PX {
                            return if (world.prev_buttons & BTN_SLASH) == 0 {
                                BTN_SLASH
                            } else {
                                0
                            };
                        }
                    }
                    return steer_toward(world, guard_tile);
                }
            }
            steer_toward(world, (22, 7))
        }
        3 => {
            let target = (10, 7);
            if hx == target.0 && hy == target.1 {
                return if (world.prev_buttons & BTN_INTERACT) == 0 {
                    BTN_INTERACT
                } else {
                    0
                };
            }
            steer_toward(world, target)
        }
        _ => 0,
    }
}

fn find_nearest_alive(world: &QuestWorld, kind: ActorKind) -> Option<(u16, u16)> {
    for (_id, actor) in world.actors.iter() {
        if actor.alive && actor.kind == kind {
            return Some(actor.home_tile);
        }
    }
    None
}

fn find_actor_body(
    world: &QuestWorld,
    kind: ActorKind,
) -> Option<&physics2d_kinematic::KinematicBody2D> {
    for (id, actor) in world.actors.iter() {
        if actor.alive && actor.kind == kind {
            return world.bodies.get(*id);
        }
    }
    None
}

fn steer_toward(world: &mut QuestWorld, goal: (u16, u16)) -> u16 {
    let start = world.hero_tile();
    if start == goal {
        return 0;
    }
    let mut path = [NavCoord::new(0, 0); REGION_CELLS];
    let next_tile = match world.find_tile_path(start, goal, &mut path) {
        Ok(NavOutcome::Found { path_len, .. }) if path_len >= 2 => (path[1].x, path[1].y),
        _ => goal,
    };

    let target_x = (next_tile.0 as i32) * 16 * SUBPX_PER_PX + 8 * SUBPX_PER_PX;
    let target_y = (next_tile.1 as i32) * 16 * SUBPX_PER_PX + 8 * SUBPX_PER_PX;

    let Some(body) = world.bodies.get(world.hero_id) else {
        return 0;
    };
    let cx = body.x + body.w / 2;
    let cy = body.y + body.h / 2;

    let mut buttons = 0u16;
    if target_x - cx > 2 * SUBPX_PER_PX {
        buttons |= BTN_RIGHT;
    } else if cx - target_x > 2 * SUBPX_PER_PX {
        buttons |= BTN_LEFT;
    }
    if target_y - cy > 2 * SUBPX_PER_PX {
        buttons |= BTN_DOWN;
    } else if cy - target_y > 2 * SUBPX_PER_PX {
        buttons |= BTN_UP;
    }
    buttons
}

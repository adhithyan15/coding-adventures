//! # Deterministic AI Autopilot & Bounded Input Script Codec (`play-duel2d`)
//!
//! 100% pure-integer fighting AI (`decide_ai_input`) and bounded token script
//! parser (`parse_script`) for `--demo`, `--script`, and interactive `--mode ascii`.

use crate::assets::{STAGE_COLS, TILE_SUBPX};
use crate::sim::{
    DuelWorld, EntityKind, BTN_BOLT, BTN_DOWN, BTN_JUMP, BTN_LEFT, BTN_MELEE, BTN_PARRY, BTN_RIGHT,
};
use core::fmt;
use game_rollback_net::{InputFrame, AXIS_COUNT};
use physics2d_kinematic::SUBPX_PER_PX;

/// Maximum bytes accepted in a `--script` string (`CWE-400`).
pub const MAX_SCRIPT_BYTES: usize = 4_096;

/// Maximum number of action tokens in one script (`CWE-400`).
pub const MAX_SCRIPT_STEPS: usize = 512;

/// Maximum frame duration of a single script token (`CWE-190`).
pub const MAX_STEP_FRAMES: u32 = 3_600;

/// Validated script parsing errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptError {
    /// Script is empty.
    Empty,
    /// Script exceeds [`MAX_SCRIPT_BYTES`].
    TooLong(usize),
    /// Script exceeds [`MAX_SCRIPT_STEPS`].
    TooManySteps,
    /// Unrecognized button character in a token.
    UnknownButton(char),
    /// Frame repeat count is zero, non-numeric, or exceeds [`MAX_STEP_FRAMES`].
    InvalidCount(String),
    /// Total frame count would overflow `u64`.
    TotalOverflow,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "input script must not be empty"),
            Self::TooLong(n) => write!(f, "input script too long ({n} > {MAX_SCRIPT_BYTES} bytes)"),
            Self::TooManySteps => write!(f, "too many script steps (max {MAX_SCRIPT_STEPS})"),
            Self::UnknownButton(c) => {
                let safe = if c.is_control() { '?' } else { *c };
                write!(f, "unknown script button '{safe}' (use L R J D M B P N)")
            }
            Self::InvalidCount(s) => write!(
                f,
                "invalid step count '{s}' (expected 1..={MAX_STEP_FRAMES})"
            ),
            Self::TotalOverflow => write!(f, "script total frames overflowed"),
        }
    }
}

impl std::error::Error for ScriptError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScriptStep {
    buttons: u64,
    frames: u32,
}

/// Bounded sequence of held button masks across simulation frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputScript {
    steps: Vec<ScriptStep>,
    total_frames: u64,
}

impl InputScript {
    /// Total frames covered by this script.
    pub const fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Look up the held button mask at `frame` (returns `0` past the end).
    pub fn buttons_at(&self, frame: u64) -> u64 {
        let mut cursor = 0_u64;
        for step in &self.steps {
            let end = cursor.saturating_add(u64::from(step.frames));
            if frame < end {
                return step.buttons;
            }
            cursor = end;
        }
        0
    }
}

/// Parse a bounded token script such as `"R:12 RJ:8 M:4 B:4 N:2"`.
///
/// Supported button characters:
/// - `L` = left, `R` = right, `J` / `U` = jump, `D` = drop/down
/// - `M` / `A` = melee dash-strike, `B` / `F` = energy bolt, `P` / `S` = parry/shield
/// - `N` = neutral (no buttons)
pub fn parse_script(raw: &str) -> Result<InputScript, ScriptError> {
    if raw.len() > MAX_SCRIPT_BYTES {
        return Err(ScriptError::TooLong(raw.len()));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ScriptError::Empty);
    }

    let mut steps = Vec::new();
    let mut total_frames = 0_u64;
    for token in trimmed.split_whitespace() {
        if steps.len() >= MAX_SCRIPT_STEPS {
            return Err(ScriptError::TooManySteps);
        }
        let (btns_str, count_str) = match token.split_once(':') {
            Some((b, c)) => (b, Some(c)),
            None => (token, None),
        };
        if btns_str.is_empty() {
            return Err(ScriptError::UnknownButton(' '));
        }
        let mut mask = 0_u64;
        let mut saw_neutral = false;
        for ch in btns_str.chars() {
            match ch {
                'L' | 'l' => mask |= 1 << BTN_LEFT,
                'R' | 'r' => mask |= 1 << BTN_RIGHT,
                'J' | 'j' | 'U' | 'u' => mask |= 1 << BTN_JUMP,
                'D' | 'd' => mask |= 1 << BTN_DOWN,
                'M' | 'm' | 'A' | 'a' => mask |= 1 << BTN_MELEE,
                'B' | 'b' | 'F' | 'f' => mask |= 1 << BTN_BOLT,
                'P' | 'p' | 'S' | 's' => mask |= 1 << BTN_PARRY,
                'N' | 'n' => saw_neutral = true,
                other => return Err(ScriptError::UnknownButton(other)),
            }
        }
        if saw_neutral && mask != 0 {
            return Err(ScriptError::UnknownButton('N'));
        }
        let frames = match count_str {
            None => 1_u32,
            Some(s) => {
                if s.is_empty() || s.len() > 6 || !s.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(ScriptError::InvalidCount(sanitize_token(s)));
                }
                let n: u32 = s
                    .parse()
                    .map_err(|_| ScriptError::InvalidCount(sanitize_token(s)))?;
                if n == 0 || n > MAX_STEP_FRAMES {
                    return Err(ScriptError::InvalidCount(sanitize_token(s)));
                }
                n
            }
        };
        total_frames = total_frames
            .checked_add(u64::from(frames))
            .ok_or(ScriptError::TotalOverflow)?;
        steps.push(ScriptStep {
            buttons: mask,
            frames,
        });
    }

    if steps.is_empty() {
        return Err(ScriptError::Empty);
    }

    Ok(InputScript {
        steps,
        total_frames,
    })
}

fn sanitize_token(s: &str) -> String {
    s.chars()
        .take(24)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// Deterministic pure-integer AI controller for `player_idx` (`0` or `1`).
///
/// Combines arena hazard avoidance, platform pursuit, dash-strike melee lunges,
/// energy bolt zoning, and incoming projectile/melee parry timing so AI-vs-AI
/// `--demo` duels fight briskly and complete Best-of-3 matches cleanly.
pub fn decide_ai_input(world: &DuelWorld, player_idx: usize) -> InputFrame {
    let fighters = world.fighters();
    let Some(me) = fighters.get(player_idx) else {
        return InputFrame::neutral();
    };
    let opp = &fighters[if player_idx == 0 { 1 } else { 0 }];

    if world.match_over() || me.hp <= 0 {
        return InputFrame::neutral();
    }

    let t = world.tick();
    let mut buttons = 0_u64;

    let world_w = i32::from(STAGE_COLS) * TILE_SUBPX;
    let hazard_margin = 3 * TILE_SUBPX + 8 * SUBPX_PER_PX;
    let dx = opp.body.x - me.body.x;
    let dy = opp.body.y - me.body.y;
    let abs_dx = dx.abs();

    // 1. Stay away from outer hazard pits.
    if me.body.x < hazard_margin {
        buttons |= 1 << BTN_RIGHT;
    } else if me.body.x > world_w - hazard_margin {
        buttons |= 1 << BTN_LEFT;
    } else {
        // Move toward opponent, with slight spacing oscillation for P2.
        let desired_gap = if player_idx == 0 {
            16 * SUBPX_PER_PX
        } else {
            24 * SUBPX_PER_PX
        };
        if abs_dx > desired_gap {
            if dx > 0 {
                buttons |= 1 << BTN_RIGHT;
            } else {
                buttons |= 1 << BTN_LEFT;
            }
        } else if player_idx == 1 && (t / 15).is_multiple_of(3) && abs_dx < 14 * SUBPX_PER_PX {
            // Brief tactical backstep or cross-up.
            if dx > 0 {
                buttons |= 1 << BTN_LEFT;
            } else {
                buttons |= 1 << BTN_RIGHT;
            }
        } else if dx > 0 {
            buttons |= 1 << BTN_RIGHT;
        } else if dx < 0 {
            buttons |= 1 << BTN_LEFT;
        }
    }

    // 2. Vertical platforming: jump to chase higher opponent or cross stage hazards.
    let near_center_hazard =
        world.stage_index() == 2 && (me.body.x - world_w / 2).abs() < 3 * TILE_SUBPX;
    let want_jump = (dy < -12 * SUBPX_PER_PX && t.is_multiple_of(6))
        || near_center_hazard
        || (me.body.x < hazard_margin + TILE_SUBPX && me.body.vx <= 0)
        || (me.body.x > world_w - hazard_margin - TILE_SUBPX && me.body.vx >= 0)
        || (player_idx == 0 && (t + 7).is_multiple_of(29))
        || (player_idx == 1 && (t + 19).is_multiple_of(37));

    if want_jump {
        buttons |= 1 << BTN_JUMP;
    } else if dy > 24 * SUBPX_PER_PX && me.body.grounded && t.is_multiple_of(11) {
        buttons |= 1 << BTN_DOWN;
    }

    // 3. Threat detection: parry incoming enemy bolt or close-range melee dash.
    let mut incoming_threat =
        opp.attack_ticks > 0 && abs_dx < 36 * SUBPX_PER_PX && dy.abs() < 20 * SUBPX_PER_PX;
    if !incoming_threat {
        for ent in world.sorted_entities() {
            if ent.kind == EntityKind::Bolt && usize::from(ent.owner) != player_idx {
                let bdx = (ent.x - me.body.x).abs();
                let bdy = (ent.y - me.body.y).abs();
                let approaching =
                    (ent.vx > 0 && ent.x < me.body.x) || (ent.vx < 0 && ent.x > me.body.x);
                if approaching && bdx < 26 * SUBPX_PER_PX && bdy < 16 * SUBPX_PER_PX {
                    incoming_threat = true;
                    break;
                }
            }
        }
    }

    let pulse_gate = if player_idx == 0 {
        t.is_multiple_of(2)
    } else {
        !t.is_multiple_of(2)
    };

    if incoming_threat && me.parry_cooldown == 0 && pulse_gate && (t / 6).is_multiple_of(3) {
        buttons |= 1 << BTN_PARRY;
    } else if abs_dx < 60 * SUBPX_PER_PX
        && dy.abs() < 22 * SUBPX_PER_PX
        && me.attack_cooldown == 0
        && pulse_gate
        && ((dx > 0 && me.facing > 0) || (dx < 0 && me.facing < 0))
    {
        // Dash-strike melee!
        buttons |= 1 << BTN_MELEE;
    } else if abs_dx >= 32 * SUBPX_PER_PX
        && dy.abs() < 24 * SUBPX_PER_PX
        && me.bolt_cooldown == 0
        && pulse_gate
        && ((dx > 0 && me.facing > 0) || (dx < 0 && me.facing < 0))
    {
        // Energy bolt!
        buttons |= 1 << BTN_BOLT;
    }

    InputFrame {
        buttons_mask: buttons,
        axes: [0; AXIS_COUNT],
    }
}

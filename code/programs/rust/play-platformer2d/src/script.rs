//! # Bounded Input Scripts (`--script`, interactive ASCII lines)
//!
//! A tiny, hostile-input-hardened language for replayable controller input.
//! A script is a whitespace/comma separated list of steps; each step names the
//! buttons held and for how many frames:
//!
//! ```text
//!   R:30 RJ:12 R:20 N:10 DJ L:5
//!   │    │     │    │    │  └── hold Left for 5 frames
//!   │    │     │    │    └───── Down+Jump for 1 frame (drop through a plank)
//!   │    │     │    └────────── Neutral (nothing held) for 10 frames
//!   │    └──── Right+Jump held 12 frames (rising edge on the first => jump)
//!   └───────── Right for 30 frames
//! ```
//!
//! | key | button | key | button  |
//! |-----|--------|-----|---------|
//! | `L` | left   | `D` | down    |
//! | `R` | right  | `J` | jump    |
//! | `U` | up     | `N` | neutral |
//!
//! ## Hardening (`CWE-20`, `CWE-190`, `CWE-400`, `CWE-835`)
//!
//! * Total script bytes `<= MAX_SCRIPT_BYTES`, steps `<= MAX_SCRIPT_STEPS`.
//! * Each count is `1..=MAX_STEP_FRAMES`; the total uses saturating `u64` math.
//! * `L` with `R`, duplicated keys, and `N` combined with any key are rejected.
//! * Lookup is a bounded linear scan over at most `MAX_SCRIPT_STEPS` steps.

/// Maximum script length in bytes.
pub const MAX_SCRIPT_BYTES: usize = 4_096;
/// Maximum number of steps in one script.
pub const MAX_SCRIPT_STEPS: usize = 512;
/// Maximum frame count of a single step.
pub const MAX_STEP_FRAMES: u32 = 216_000;

/// Button bit: move left.
pub const BUTTON_LEFT: u8 = 1 << 0;
/// Button bit: move right.
pub const BUTTON_RIGHT: u8 = 1 << 1;
/// Button bit: up (reserved, no gameplay effect).
pub const BUTTON_UP: u8 = 1 << 2;
/// Button bit: down (drop through one-way planks).
pub const BUTTON_DOWN: u8 = 1 << 3;
/// Button bit: jump.
pub const BUTTON_JUMP: u8 = 1 << 4;
/// Mask of every valid button bit.
pub const BUTTON_MASK: u8 = BUTTON_LEFT | BUTTON_RIGHT | BUTTON_UP | BUTTON_DOWN | BUTTON_JUMP;

/// One script step: `buttons` held for `frames` frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptStep {
    /// Held button mask (`BUTTON_*`).
    pub buttons: u8,
    /// Duration in frames (`1..=MAX_STEP_FRAMES`).
    pub frames: u32,
}

/// Script validation errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptError {
    /// Script contained no steps.
    Empty,
    /// Script exceeded [`MAX_SCRIPT_BYTES`].
    TooLong(usize),
    /// Script exceeded [`MAX_SCRIPT_STEPS`].
    TooManySteps,
    /// Unknown key character in step `step`.
    InvalidKey {
        /// Zero-based step index.
        step: usize,
        /// Offending character (sanitized to printable ASCII or `?`).
        ch: char,
    },
    /// Malformed or out-of-range frame count in step `step`.
    InvalidCount {
        /// Zero-based step index.
        step: usize,
    },
    /// Conflicting or duplicated keys in step `step`.
    ConflictingKeys {
        /// Zero-based step index.
        step: usize,
    },
}

impl core::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Empty => write!(f, "input script is empty"),
            Self::TooLong(n) => write!(f, "input script is {n} bytes (max {MAX_SCRIPT_BYTES})"),
            Self::TooManySteps => write!(f, "input script exceeds {MAX_SCRIPT_STEPS} steps"),
            Self::InvalidKey { step, ch } => {
                write!(f, "input script step {step}: invalid key '{ch}'")
            }
            Self::InvalidCount { step } => write!(
                f,
                "input script step {step}: frame count must be 1..={MAX_STEP_FRAMES}"
            ),
            Self::ConflictingKeys { step } => {
                write!(f, "input script step {step}: conflicting or duplicate keys")
            }
        }
    }
}

impl std::error::Error for ScriptError {}

/// A validated, immutable input script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputScript {
    steps: Vec<ScriptStep>,
    total_frames: u64,
}

impl InputScript {
    /// Validated steps.
    pub fn steps(&self) -> &[ScriptStep] {
        &self.steps
    }

    /// Total frames covered by the script (saturating).
    pub const fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Held buttons at zero-based `frame`; neutral (`0`) once the script ends.
    pub fn buttons_at(&self, frame: u64) -> u8 {
        let mut start = 0u64;
        for step in &self.steps {
            let end = start.saturating_add(u64::from(step.frames));
            if frame < end {
                return step.buttons;
            }
            start = end;
        }
        0
    }
}

fn sanitize_char(ch: char) -> char {
    if ch.is_ascii_graphic() {
        ch
    } else {
        '?'
    }
}

fn parse_keys(keys: &str, step: usize) -> Result<u8, ScriptError> {
    if keys.is_empty() {
        return Err(ScriptError::InvalidKey { step, ch: '?' });
    }
    let mut mask = 0u8;
    let mut neutral = false;
    for ch in keys.chars() {
        let bit = match ch.to_ascii_uppercase() {
            'L' => BUTTON_LEFT,
            'R' => BUTTON_RIGHT,
            'U' => BUTTON_UP,
            'D' => BUTTON_DOWN,
            'J' => BUTTON_JUMP,
            'N' => {
                if neutral {
                    return Err(ScriptError::ConflictingKeys { step });
                }
                neutral = true;
                continue;
            }
            other => {
                return Err(ScriptError::InvalidKey {
                    step,
                    ch: sanitize_char(other),
                })
            }
        };
        if mask & bit != 0 {
            return Err(ScriptError::ConflictingKeys { step });
        }
        mask |= bit;
    }
    let lr = BUTTON_LEFT | BUTTON_RIGHT;
    if (neutral && mask != 0) || mask & lr == lr {
        return Err(ScriptError::ConflictingKeys { step });
    }
    Ok(mask)
}

fn parse_count(text: &str, step: usize) -> Result<u32, ScriptError> {
    // Reject signs, whitespace, and absurd lengths before numeric parsing.
    if text.is_empty() || text.len() > 7 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ScriptError::InvalidCount { step });
    }
    let value: u32 = text
        .parse()
        .map_err(|_| ScriptError::InvalidCount { step })?;
    if value == 0 || value > MAX_STEP_FRAMES {
        return Err(ScriptError::InvalidCount { step });
    }
    Ok(value)
}

/// Parse and validate an input script.
pub fn parse_script(text: &str) -> Result<InputScript, ScriptError> {
    if text.len() > MAX_SCRIPT_BYTES {
        return Err(ScriptError::TooLong(text.len()));
    }
    let mut steps = Vec::new();
    let mut total = 0u64;
    for (step, token) in text
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .enumerate()
    {
        if step >= MAX_SCRIPT_STEPS {
            return Err(ScriptError::TooManySteps);
        }
        let (keys, frames) = match token.split_once(':') {
            Some((k, n)) => (parse_keys(k, step)?, parse_count(n, step)?),
            None => (parse_keys(token, step)?, 1),
        };
        total = total.saturating_add(u64::from(frames));
        steps.push(ScriptStep {
            buttons: keys,
            frames,
        });
    }
    if steps.is_empty() {
        return Err(ScriptError::Empty);
    }
    Ok(InputScript {
        steps,
        total_frames: total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steps_and_looks_up_frames() {
        let s = parse_script("R:3, RJ:2 n:1 dj").expect("script");
        assert_eq!(s.steps().len(), 4);
        assert_eq!(s.total_frames(), 7);
        assert_eq!(s.buttons_at(0), BUTTON_RIGHT);
        assert_eq!(s.buttons_at(3), BUTTON_RIGHT | BUTTON_JUMP);
        assert_eq!(s.buttons_at(5), 0);
        assert_eq!(s.buttons_at(6), BUTTON_DOWN | BUTTON_JUMP);
        assert_eq!(s.buttons_at(7), 0);
        assert_eq!(s.buttons_at(u64::MAX), 0);
    }

    #[test]
    fn rejects_hostile_scripts() {
        assert_eq!(parse_script("   ,, ").err(), Some(ScriptError::Empty));
        assert!(matches!(
            parse_script("X:1"),
            Err(ScriptError::InvalidKey { ch: 'X', .. })
        ));
        assert!(matches!(
            parse_script("R:0"),
            Err(ScriptError::InvalidCount { .. })
        ));
        assert!(matches!(
            parse_script("R:-1"),
            Err(ScriptError::InvalidCount { .. })
        ));
        assert!(matches!(
            parse_script("R:99999999999999999999"),
            Err(ScriptError::InvalidCount { .. })
        ));
        assert!(matches!(
            parse_script("R:216001"),
            Err(ScriptError::InvalidCount { .. })
        ));
        assert!(matches!(
            parse_script("LR:2"),
            Err(ScriptError::ConflictingKeys { .. })
        ));
        assert!(matches!(
            parse_script("RR"),
            Err(ScriptError::ConflictingKeys { .. })
        ));
        assert!(matches!(
            parse_script("NJ"),
            Err(ScriptError::ConflictingKeys { .. })
        ));
        assert!(matches!(
            parse_script(":5"),
            Err(ScriptError::InvalidKey { .. })
        ));
        assert!(matches!(
            parse_script("R\u{7}"),
            Err(ScriptError::InvalidKey { ch: '?', .. })
        ));
        let long = "R ".repeat(MAX_SCRIPT_BYTES);
        assert!(matches!(parse_script(&long), Err(ScriptError::TooLong(_))));
        let many = "R ".repeat(MAX_SCRIPT_STEPS + 1);
        assert_eq!(parse_script(&many).err(), Some(ScriptError::TooManySteps));
    }

    #[test]
    fn total_frames_saturates_without_overflow() {
        let max_steps = format!("R:{MAX_STEP_FRAMES} ").repeat(MAX_SCRIPT_STEPS);
        assert!(max_steps.len() > MAX_SCRIPT_BYTES);
        let s = parse_script(&format!("R:{MAX_STEP_FRAMES} ").repeat(300)).expect("fits");
        assert_eq!(s.total_frames(), u64::from(MAX_STEP_FRAMES) * 300);
    }
}

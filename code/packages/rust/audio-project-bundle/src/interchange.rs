//! Zero-regex linear-time CMX 3600 EDL and Audacity Label Track (`.txt`)
//! interchange parsers and formatters (`AUD10`).
//!
//! - **CMX 3600 EDL**: validates SMPTE `HH:MM:SS:FF` (or `;FF` for 29.97 drop-frame)
//!   timecodes at `24 / 25 / 29.97 / 30 / 48 / 50 / 60` fps, monotonic event
//!   numbers, edit types (`C`, `D`, `Wnnn`, `K`), `src_out >= src_in`,
//!   `rec_out >= rec_in`, and bounded line/event/byte counts (`CWE-400`, `CWE-1333`).
//! - **Audacity Label Track (`.txt`)**: parses strict `start_sec\tend_sec\tlabel`
//!   lines with finite non-negative non-decreasing timestamps, `end_sec >= start_sec`,
//!   control-char-free label text, and bounded entry/byte counts.

use crate::budget::WorkBudget;
use crate::error::{
    is_forbidden_control_or_bidi, BundleError, MAX_EDL_BYTES, MAX_EDL_EVENTS, MAX_EDL_LINE_BYTES,
    MAX_LABELS, MAX_LABEL_BYTES, MAX_LABEL_TEXT_BYTES, MAX_LABEL_TIME_SEC, SUBNORMAL_THRESHOLD,
};

/// Validated CMX 3600 EDL frame rates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EdlFrameRate {
    /// 24.000 fps (cinema).
    Fps24,
    /// 25.000 fps (PAL / EBU).
    Fps25,
    /// 29.970 fps (NTSC 30000/1001, supports drop-frame or non-drop-frame).
    Fps29_97,
    /// 30.000 fps.
    Fps30,
    /// 48.000 fps.
    Fps48,
    /// 50.000 fps.
    Fps50,
    /// 60.000 fps.
    Fps60,
}

impl EdlFrameRate {
    /// Parse canonical frame rate identifier (`"24"`, `"25"`, `"29.97"`, `"30"`, `"48"`, `"50"`, `"60"`).
    pub fn parse_label(s: &str) -> Result<Self, BundleError> {
        match s {
            "24" => Ok(Self::Fps24),
            "25" => Ok(Self::Fps25),
            "29.97" => Ok(Self::Fps29_97),
            "30" => Ok(Self::Fps30),
            "48" => Ok(Self::Fps48),
            "50" => Ok(Self::Fps50),
            "60" => Ok(Self::Fps60),
            _ => Err(BundleError::InvalidInput {
                field: "frame_rate",
                reason: format!("unsupported frame rate '{s}'"),
            }),
        }
    }

    /// Canonical string label for JSON and diagnostic serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fps24 => "24",
            Self::Fps25 => "25",
            Self::Fps29_97 => "29.97",
            Self::Fps30 => "30",
            Self::Fps48 => "48",
            Self::Fps50 => "50",
            Self::Fps60 => "60",
        }
    }

    /// Nominal integer frames per second (`29.97` -> `30`).
    #[must_use]
    pub const fn nominal_fps(self) -> u8 {
        match self {
            Self::Fps24 => 24,
            Self::Fps25 => 25,
            Self::Fps29_97 | Self::Fps30 => 30,
            Self::Fps48 => 48,
            Self::Fps50 => 50,
            Self::Fps60 => 60,
        }
    }

    /// Whether SMPTE drop-frame timecode is valid for this frame rate.
    #[must_use]
    pub const fn supports_drop_frame(self) -> bool {
        matches!(self, Self::Fps29_97)
    }
}

/// Validated SMPTE timecode `HH:MM:SS:FF` (or `HH:MM:SS;FF` for 29.97 DF).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timecode {
    /// Hours (`0..=23`).
    pub hours: u8,
    /// Minutes (`0..=59`).
    pub minutes: u8,
    /// Seconds (`0..=59`).
    pub seconds: u8,
    /// Frames (`0..nominal_fps`).
    pub frames: u8,
}

impl Timecode {
    /// Construct and validate a [`Timecode`] at `fps` / `drop_frame`.
    pub fn new(
        hours: u8,
        minutes: u8,
        seconds: u8,
        frames: u8,
        fps: EdlFrameRate,
        drop_frame: bool,
    ) -> Result<Self, BundleError> {
        if drop_frame && !fps.supports_drop_frame() {
            return Err(BundleError::InvalidInput {
                field: "drop_frame",
                reason: "drop-frame timecode is only valid at 29.97 fps".to_string(),
            });
        }
        if hours > 23 || minutes > 59 || seconds > 59 || frames >= fps.nominal_fps() {
            return Err(BundleError::InvalidInput {
                field: "timecode",
                reason: format!(
                    "{hours:02}:{minutes:02}:{seconds:02}:{frames:02} out of bounds for {} fps",
                    fps.as_str()
                ),
            });
        }
        if drop_frame && seconds == 0 && !minutes.is_multiple_of(10) && frames < 2 {
            return Err(BundleError::InvalidInput {
                field: "timecode",
                reason: "invalid dropped frame 00/01 at non-tenth minute in 29.97 DF".to_string(),
            });
        }
        Ok(Self {
            hours,
            minutes,
            seconds,
            frames,
        })
    }

    /// Parse `HH:MM:SS:FF` (or `HH:MM:SS;FF` when `drop_frame` is true) without regex.
    pub fn parse(
        s: &str,
        fps: EdlFrameRate,
        drop_frame: bool,
        line: usize,
    ) -> Result<Self, BundleError> {
        let b = s.as_bytes();
        if b.len() != 11 {
            return Err(BundleError::MalformedExchange {
                line,
                reason: "timecode must be exactly 11 chars (HH:MM:SS:FF)",
            });
        }
        let sep_ff = if drop_frame { b';' } else { b':' };
        if b[2] != b':' || b[5] != b':' || (b[8] != b':' && b[8] != sep_ff) {
            return Err(BundleError::MalformedExchange {
                line,
                reason: "invalid timecode separator",
            });
        }
        if !drop_frame && b[8] == b';' {
            return Err(BundleError::MalformedExchange {
                line,
                reason: "semicolon drop-frame timecode used in non-drop EDL",
            });
        }
        let hh = parse_two_digits(b[0], b[1], line)?;
        let mm = parse_two_digits(b[3], b[4], line)?;
        let ss = parse_two_digits(b[6], b[7], line)?;
        let ff = parse_two_digits(b[9], b[10], line)?;
        Self::new(hh, mm, ss, ff, fps, drop_frame).map_err(|_| BundleError::MalformedExchange {
            line,
            reason: "timecode field out of valid SMPTE bounds",
        })
    }

    /// Convert to exact monotonic frame index from `00:00:00:00`.
    #[must_use]
    pub fn to_frame_count(self, fps: EdlFrameRate, drop_frame: bool) -> u64 {
        let nominal = u64::from(fps.nominal_fps());
        let total_minutes = u64::from(self.hours) * 60 + u64::from(self.minutes);
        let raw = (total_minutes * 60 + u64::from(self.seconds)) * nominal + u64::from(self.frames);
        if drop_frame && fps.supports_drop_frame() {
            let dropped = 2 * (total_minutes - (total_minutes / 10));
            raw.saturating_sub(dropped)
        } else {
            raw
        }
    }

    /// Format as canonical `HH:MM:SS:FF` (or `HH:MM:SS;FF` for drop-frame).
    #[must_use]
    pub fn format_canonical(self, drop_frame: bool) -> String {
        let sep = if drop_frame { ';' } else { ':' };
        format!(
            "{:02}:{:02}:{:02}{}{:02}",
            self.hours, self.minutes, self.seconds, sep, self.frames
        )
    }
}

#[inline]
fn parse_two_digits(hi: u8, lo: u8, line: usize) -> Result<u8, BundleError> {
    if !hi.is_ascii_digit() || !lo.is_ascii_digit() {
        return Err(BundleError::MalformedExchange {
            line,
            reason: "non-digit character in timecode",
        });
    }
    Ok((hi - b'0') * 10 + (lo - b'0'))
}

/// Supported CMX 3600 edit transition types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdlEditType {
    /// Cut (`C`).
    Cut,
    /// Dissolve (`D` + frame duration).
    Dissolve,
    /// SMPTE wipe code (`W001`..`W999` + frame duration).
    Wipe(u16),
    /// Key edit (`K` + optional frame duration).
    Key,
}

/// One validated CMX 3600 edit decision event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdlEvent {
    /// Monotonic edit event number (`1..=999_999`).
    pub event_num: u32,
    /// Reel / tape / source identifier (`1..=32` printable non-whitespace ASCII).
    pub reel: String,
    /// Track channel specification (`V`, `A`, `A1`, `A2`, `AA`, `AA/V`, etc.).
    pub track: String,
    /// Edit transition type.
    pub edit_type: EdlEditType,
    /// Transition duration in frames (`0` for `Cut`, `>= 1` for `Dissolve`/`Wipe`).
    pub transition_frames: u32,
    /// Source media in-point.
    pub src_in: Timecode,
    /// Source media out-point (`>= src_in`).
    pub src_out: Timecode,
    /// Record timeline in-point.
    pub rec_in: Timecode,
    /// Record timeline out-point (`>= rec_in`).
    pub rec_out: Timecode,
    /// Optional `* FROM CLIP NAME: ...` comment.
    pub clip_name: Option<String>,
    /// Optional `* COMMENT: ...` comment.
    pub comment: Option<String>,
}

/// Validated CMX 3600 EDL document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdlDocument {
    /// Optional EDL title (`TITLE:` header).
    pub title: String,
    /// Validated frame rate (`24/25/29.97/30/48/50/60`).
    pub frame_rate: EdlFrameRate,
    /// Whether `FCM: DROP FRAME` applies (valid only at `29.97` fps).
    pub drop_frame: bool,
    /// Ordered edit events (`<= MAX_EDL_EVENTS`).
    pub events: Vec<EdlEvent>,
}

fn validate_edl_text_field(
    s: &str,
    max_len: usize,
    line: usize,
    reason: &'static str,
) -> Result<(), BundleError> {
    if s.is_empty() || s.len() > max_len || s.chars().any(is_forbidden_control_or_bidi) {
        return Err(BundleError::MalformedExchange { line, reason });
    }
    Ok(())
}

/// Parse a CMX 3600 EDL text payload in `O(N)` linear time without regex,
/// charging `budget` directly.
pub fn parse_cmx3600_edl(
    text: &str,
    frame_rate: EdlFrameRate,
    budget: &mut WorkBudget,
) -> Result<EdlDocument, BundleError> {
    budget.charge(1)?;
    if text.len() > MAX_EDL_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_EDL_BYTES",
            actual: text.len() as u64,
            max: MAX_EDL_BYTES as u64,
        });
    }
    let scan_work = (text.len() as u64).div_ceil(16).max(1);
    budget.charge(scan_work)?;

    let mut title = String::from("UNTITLED");
    let mut drop_frame = false;
    let mut saw_event = false;
    let mut prev_event_num = 0u32;
    let mut events: Vec<EdlEvent> = Vec::new();

    for (idx, raw_line) in text.split('\n').enumerate() {
        let line_no = idx + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.len() > MAX_EDL_LINE_BYTES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_EDL_LINE_BYTES",
                actual: line.len() as u64,
                max: MAX_EDL_LINE_BYTES as u64,
            });
        }
        if line.chars().any(|c| c.is_control() && c != '\t') {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "control character in EDL line",
            });
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("TITLE:") {
            let t = rest.trim();
            validate_edl_text_field(t, 256, line_no, "invalid TITLE header")?;
            title = t.to_string();
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("FCM:") {
            if saw_event {
                return Err(BundleError::MalformedExchange {
                    line: line_no,
                    reason: "FCM header must precede EDL events",
                });
            }
            match rest.trim() {
                "DROP FRAME" => {
                    if !frame_rate.supports_drop_frame() {
                        return Err(BundleError::MalformedExchange {
                            line: line_no,
                            reason: "DROP FRAME requires 29.97 fps",
                        });
                    }
                    drop_frame = true;
                }
                "NON-DROP FRAME" => {
                    drop_frame = false;
                }
                _ => {
                    return Err(BundleError::MalformedExchange {
                        line: line_no,
                        reason: "invalid FCM value",
                    });
                }
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('*') {
            let comment_body = rest.trim();
            let Some(last) = events.last_mut() else {
                return Err(BundleError::MalformedExchange {
                    line: line_no,
                    reason: "comment line precedes first EDL event",
                });
            };
            if let Some(clip) = comment_body.strip_prefix("FROM CLIP NAME:") {
                let c = clip.trim();
                validate_edl_text_field(c, 256, line_no, "invalid FROM CLIP NAME")?;
                last.clip_name = Some(c.to_string());
            } else if let Some(cmt) = comment_body.strip_prefix("COMMENT:") {
                let c = cmt.trim();
                validate_edl_text_field(c, 256, line_no, "invalid COMMENT")?;
                last.comment = Some(c.to_string());
            }
            continue;
        }

        // Event line.
        if events.len() >= MAX_EDL_EVENTS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_EDL_EVENTS",
                actual: (events.len() + 1) as u64,
                max: MAX_EDL_EVENTS as u64,
            });
        }
        let mut tokens = [""; 10];
        let mut tok_count = 0usize;
        for tok in trimmed.split_ascii_whitespace() {
            if tok_count >= 10 {
                return Err(BundleError::MalformedExchange {
                    line: line_no,
                    reason: "expected 8 or 9 tokens in EDL event line",
                });
            }
            tokens[tok_count] = tok;
            tok_count += 1;
        }
        if !(8..=9).contains(&tok_count) {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "expected 8 or 9 tokens in EDL event line",
            });
        }
        let tokens = &tokens[..tok_count];

        let event_str = tokens[0];
        if event_str.is_empty()
            || event_str.len() > 6
            || !event_str.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "invalid EDL event number",
            });
        }
        let event_num = event_str
            .parse::<u32>()
            .map_err(|_| BundleError::MalformedExchange {
                line: line_no,
                reason: "EDL event number overflow",
            })?;
        if event_num == 0 || event_num <= prev_event_num {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "EDL event numbers must be positive and strictly increasing",
            });
        }
        prev_event_num = event_num;

        let reel = tokens[1];
        if reel.is_empty()
            || reel.len() > 32
            || !reel
                .bytes()
                .all(|b| b.is_ascii_graphic())
        {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "invalid EDL reel identifier",
            });
        }

        let track = tokens[2];
        if track.is_empty()
            || track.len() > 8
            || !track
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'/' || b == b'_')
        {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "invalid EDL track code",
            });
        }

        let (edit_type, transition_frames, tc_start_idx) = match tokens[3] {
            "C" => {
                if tokens.len() != 8 {
                    return Err(BundleError::MalformedExchange {
                        line: line_no,
                        reason: "cut event must have exactly 8 tokens",
                    });
                }
                (EdlEditType::Cut, 0u32, 4usize)
            }
            "D" => {
                if tokens.len() != 9 {
                    return Err(BundleError::MalformedExchange {
                        line: line_no,
                        reason: "dissolve event requires transition frame count",
                    });
                }
                let dur = parse_transition_dur(tokens[4], line_no)?;
                (EdlEditType::Dissolve, dur, 5usize)
            }
            "K" => {
                if tokens.len() == 9 {
                    let dur = parse_transition_dur(tokens[4], line_no)?;
                    (EdlEditType::Key, dur, 5usize)
                } else {
                    (EdlEditType::Key, 0u32, 4usize)
                }
            }
            w if w.starts_with('W') && w.len() == 4 && w[1..].bytes().all(|b| b.is_ascii_digit()) => {
                if tokens.len() != 9 {
                    return Err(BundleError::MalformedExchange {
                        line: line_no,
                        reason: "wipe event requires transition frame count",
                    });
                }
                let code = w[1..].parse::<u16>().map_err(|_| BundleError::MalformedExchange {
                    line: line_no,
                    reason: "invalid wipe code",
                })?;
                let dur = parse_transition_dur(tokens[4], line_no)?;
                (EdlEditType::Wipe(code), dur, 5usize)
            }
            _ => {
                return Err(BundleError::MalformedExchange {
                    line: line_no,
                    reason: "unsupported CMX 3600 edit type",
                });
            }
        };

        let src_in = Timecode::parse(tokens[tc_start_idx], frame_rate, drop_frame, line_no)?;
        let src_out = Timecode::parse(tokens[tc_start_idx + 1], frame_rate, drop_frame, line_no)?;
        let rec_in = Timecode::parse(tokens[tc_start_idx + 2], frame_rate, drop_frame, line_no)?;
        let rec_out = Timecode::parse(tokens[tc_start_idx + 3], frame_rate, drop_frame, line_no)?;

        if src_out.to_frame_count(frame_rate, drop_frame)
            < src_in.to_frame_count(frame_rate, drop_frame)
            || rec_out.to_frame_count(frame_rate, drop_frame)
                < rec_in.to_frame_count(frame_rate, drop_frame)
        {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "out-point timecode precedes in-point timecode",
            });
        }

        budget.charge_alloc(128)?;
        saw_event = true;
        events.push(EdlEvent {
            event_num,
            reel: reel.to_string(),
            track: track.to_string(),
            edit_type,
            transition_frames,
            src_in,
            src_out,
            rec_in,
            rec_out,
            clip_name: None,
            comment: None,
        });
    }

    Ok(EdlDocument {
        title,
        frame_rate,
        drop_frame,
        events,
    })
}

fn parse_transition_dur(tok: &str, line: usize) -> Result<u32, BundleError> {
    if tok.is_empty() || tok.len() > 4 || !tok.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BundleError::MalformedExchange {
            line,
            reason: "invalid transition frame duration",
        });
    }
    let dur = tok.parse::<u32>().map_err(|_| BundleError::MalformedExchange {
        line,
        reason: "transition duration overflow",
    })?;
    if dur == 0 {
        return Err(BundleError::MalformedExchange {
            line,
            reason: "transition duration must be >= 1",
        });
    }
    Ok(dur)
}

fn append_checked_line(
    out: &mut String,
    line: &str,
    max_bytes: usize,
    limit_name: &'static str,
    budget: &mut WorkBudget,
) -> Result<(), BundleError> {
    let next_len = out.len().checked_add(line.len()).ok_or(BundleError::ArithmeticOverflow {
        context: "interchange output size",
    })?;
    if next_len > max_bytes {
        return Err(BundleError::LimitExceeded {
            limit: limit_name,
            actual: next_len as u64,
            max: max_bytes as u64,
        });
    }
    budget.charge_alloc(line.len() as u64)?;
    out.push_str(line);
    Ok(())
}

fn validate_edl_event_for_format(
    ev: &EdlEvent,
    prev_num: u32,
    fps: EdlFrameRate,
    drop_frame: bool,
    line_no: usize,
) -> Result<(), BundleError> {
    if ev.event_num == 0 || ev.event_num > 999_999 || ev.event_num <= prev_num {
        return Err(BundleError::MalformedExchange {
            line: line_no,
            reason: "EDL event numbers must be in 1..=999999 and strictly increasing",
        });
    }
    if ev.reel.is_empty() || ev.reel.len() > 32 || !ev.reel.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(BundleError::MalformedExchange {
            line: line_no,
            reason: "invalid EDL reel identifier",
        });
    }
    if ev.track.is_empty()
        || ev.track.len() > 8
        || !ev
            .track
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'/' || b == b'_')
    {
        return Err(BundleError::MalformedExchange {
            line: line_no,
            reason: "invalid EDL track code",
        });
    }
    match ev.edit_type {
        EdlEditType::Cut => {
            if ev.transition_frames != 0 {
                return Err(BundleError::MalformedExchange {
                    line: line_no,
                    reason: "cut event must have 0 transition frames",
                });
            }
        }
        EdlEditType::Dissolve => {
            if !(1..=9999).contains(&ev.transition_frames) {
                return Err(BundleError::MalformedExchange {
                    line: line_no,
                    reason: "dissolve transition frames must be in 1..=9999",
                });
            }
        }
        EdlEditType::Wipe(code) => {
            if code > 999 || !(1..=9999).contains(&ev.transition_frames) {
                return Err(BundleError::MalformedExchange {
                    line: line_no,
                    reason: "wipe code must be <= 999 and transition frames in 1..=9999",
                });
            }
        }
        EdlEditType::Key => {
            if ev.transition_frames > 9999 {
                return Err(BundleError::MalformedExchange {
                    line: line_no,
                    reason: "key transition frames must be <= 9999",
                });
            }
        }
    }
    for tc in [ev.src_in, ev.src_out, ev.rec_in, ev.rec_out] {
        Timecode::new(tc.hours, tc.minutes, tc.seconds, tc.frames, fps, drop_frame).map_err(
            |_| BundleError::MalformedExchange {
                line: line_no,
                reason: "timecode field out of valid SMPTE bounds",
            },
        )?;
    }
    if ev.src_out.to_frame_count(fps, drop_frame) < ev.src_in.to_frame_count(fps, drop_frame)
        || ev.rec_out.to_frame_count(fps, drop_frame) < ev.rec_in.to_frame_count(fps, drop_frame)
    {
        return Err(BundleError::MalformedExchange {
            line: line_no,
            reason: "out-point timecode precedes in-point timecode",
        });
    }
    Ok(())
}

/// Format a validated [`EdlDocument`] into canonical CMX 3600 EDL text under `budget`.
pub fn format_cmx3600_edl(
    doc: &EdlDocument,
    budget: &mut WorkBudget,
) -> Result<String, BundleError> {
    budget.charge(1)?;
    if doc.drop_frame && !doc.frame_rate.supports_drop_frame() {
        return Err(BundleError::InvalidInput {
            field: "drop_frame",
            reason: "drop-frame EDL requires 29.97 fps".to_string(),
        });
    }
    if doc.events.len() > MAX_EDL_EVENTS {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_EDL_EVENTS",
            actual: doc.events.len() as u64,
            max: MAX_EDL_EVENTS as u64,
        });
    }
    validate_edl_text_field(&doc.title, 256, 1, "invalid EDL title")?;

    let mut out = String::new();
    let mut line_buf = String::with_capacity(128);
    use std::fmt::Write as _;

    line_buf.clear();
    let _ = writeln!(line_buf, "TITLE: {}", doc.title);
    append_checked_line(&mut out, &line_buf, MAX_EDL_BYTES, "MAX_EDL_BYTES", budget)?;

    line_buf.clear();
    let _ = writeln!(
        line_buf,
        "FCM: {}",
        if doc.drop_frame {
            "DROP FRAME"
        } else {
            "NON-DROP FRAME"
        }
    );
    append_checked_line(&mut out, &line_buf, MAX_EDL_BYTES, "MAX_EDL_BYTES", budget)?;

    let mut prev_num = 0u32;
    for (idx, ev) in doc.events.iter().enumerate() {
        budget.charge(1)?;
        let line_no = idx + 1;
        validate_edl_event_for_format(ev, prev_num, doc.frame_rate, doc.drop_frame, line_no)?;
        prev_num = ev.event_num;

        let edit_str = match ev.edit_type {
            EdlEditType::Cut => "C        ".to_string(),
            EdlEditType::Dissolve => format!("D    {:03} ", ev.transition_frames),
            EdlEditType::Wipe(code) => format!("W{:03} {:03} ", code, ev.transition_frames),
            EdlEditType::Key => {
                if ev.transition_frames > 0 {
                    format!("K    {:03} ", ev.transition_frames)
                } else {
                    "K        ".to_string()
                }
            }
        };
        line_buf.clear();
        let _ = writeln!(
            line_buf,
            "{:03}  {:<8} {:<4} {} {} {} {} {}",
            ev.event_num,
            ev.reel,
            ev.track,
            edit_str.trim_end(),
            ev.src_in.format_canonical(doc.drop_frame),
            ev.src_out.format_canonical(doc.drop_frame),
            ev.rec_in.format_canonical(doc.drop_frame),
            ev.rec_out.format_canonical(doc.drop_frame),
        );
        if line_buf.len() - 1 > MAX_EDL_LINE_BYTES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_EDL_LINE_BYTES",
                actual: (line_buf.len() - 1) as u64,
                max: MAX_EDL_LINE_BYTES as u64,
            });
        }
        append_checked_line(&mut out, &line_buf, MAX_EDL_BYTES, "MAX_EDL_BYTES", budget)?;

        if let Some(clip) = &ev.clip_name {
            validate_edl_text_field(clip, 256, line_no, "invalid clip_name")?;
            line_buf.clear();
            let _ = writeln!(line_buf, "* FROM CLIP NAME: {clip}");
            append_checked_line(&mut out, &line_buf, MAX_EDL_BYTES, "MAX_EDL_BYTES", budget)?;
        }
        if let Some(cmt) = &ev.comment {
            validate_edl_text_field(cmt, 256, line_no, "invalid comment")?;
            line_buf.clear();
            let _ = writeln!(line_buf, "* COMMENT: {cmt}");
            append_checked_line(&mut out, &line_buf, MAX_EDL_BYTES, "MAX_EDL_BYTES", budget)?;
        }
    }

    Ok(out)
}

#[inline]
fn ftz_non_neg_sec(val: f64) -> f64 {
    if val == 0.0 || val.abs() < SUBNORMAL_THRESHOLD {
        0.0
    } else {
        val
    }
}

/// One validated Audacity Label Track entry (`start_sec\tend_sec\tlabel`).
#[derive(Debug, Clone, PartialEq)]
pub struct AudacityLabel {
    /// Start timestamp in seconds (finite, `0.0 <= start_sec <= MAX_LABEL_TIME_SEC`).
    pub start_sec: f64,
    /// End timestamp in seconds (finite, `start_sec <= end_sec <= MAX_LABEL_TIME_SEC`).
    pub end_sec: f64,
    /// Label text (`<= MAX_LABEL_TEXT_BYTES`, no tabs or control/BIDI chars).
    pub text: String,
}

impl AudacityLabel {
    /// Validate and construct an [`AudacityLabel`], flushing sub-threshold
    /// values (`< SUBNORMAL_THRESHOLD`) to `0.0`.
    pub fn new(start_sec: f64, end_sec: f64, text: impl Into<String>) -> Result<Self, BundleError> {
        let text = text.into();
        validate_label_fields(start_sec, end_sec, &text, 1)?;
        let start_clean = ftz_non_neg_sec(start_sec);
        let end_clean = ftz_non_neg_sec(end_sec);
        Ok(Self {
            start_sec: start_clean,
            end_sec: end_clean,
            text,
        })
    }
}

fn validate_label_fields(
    start_sec: f64,
    end_sec: f64,
    text: &str,
    line: usize,
) -> Result<(), BundleError> {
    if !start_sec.is_finite()
        || !end_sec.is_finite()
        || start_sec < 0.0
        || end_sec < start_sec
        || end_sec > MAX_LABEL_TIME_SEC
    {
        return Err(BundleError::MalformedExchange {
            line,
            reason: "label timestamps must be finite, non-negative, <= MAX_LABEL_TIME_SEC, and end >= start",
        });
    }
    if text.len() > MAX_LABEL_TEXT_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_LABEL_TEXT_BYTES",
            actual: text.len() as u64,
            max: MAX_LABEL_TEXT_BYTES as u64,
        });
    }
    if text
        .chars()
        .any(|c| c == '\t' || is_forbidden_control_or_bidi(c))
    {
        return Err(BundleError::MalformedExchange {
            line,
            reason: "label text must not contain tabs, control, or Unicode BIDI/format characters",
        });
    }
    Ok(())
}

fn parse_label_time(s: &str, line: usize) -> Result<f64, BundleError> {
    if s.is_empty() || s.starts_with('-') || s.starts_with('+') || s.len() > 340 {
        return Err(BundleError::MalformedExchange {
            line,
            reason: "invalid label timestamp token",
        });
    }
    let val = s.parse::<f64>().map_err(|_| BundleError::MalformedExchange {
        line,
        reason: "failed to parse label timestamp",
    })?;
    if !val.is_finite() || !(0.0..=MAX_LABEL_TIME_SEC).contains(&val) {
        return Err(BundleError::MalformedExchange {
            line,
            reason: "label timestamp non-finite or out of range",
        });
    }
    Ok(ftz_non_neg_sec(val))
}

/// Parse an Audacity Label Track (`.txt`) in `O(N)` linear time without regex.
pub fn parse_audacity_labels(
    text: &str,
    budget: &mut WorkBudget,
) -> Result<Vec<AudacityLabel>, BundleError> {
    budget.charge(1)?;
    if text.len() > MAX_LABEL_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_LABEL_BYTES",
            actual: text.len() as u64,
            max: MAX_LABEL_BYTES as u64,
        });
    }
    let scan_work = (text.len() as u64).div_ceil(16).max(1);
    budget.charge(scan_work)?;

    let mut labels: Vec<AudacityLabel> = Vec::new();
    let mut prev_start = 0.0_f64;

    let mut iter = text.split('\n').peekable();
    let mut idx = 0usize;
    while let Some(raw_line) = iter.next() {
        if raw_line.is_empty() && iter.peek().is_none() {
            break;
        }
        let line_no = idx + 1;
        idx += 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "blank line in Audacity label track",
            });
        }
        if labels.len() >= MAX_LABELS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_LABELS",
                actual: (labels.len() + 1) as u64,
                max: MAX_LABELS as u64,
            });
        }
        let mut fields = line.split('\t');
        let start_s = fields.next().ok_or(BundleError::MalformedExchange {
            line: line_no,
            reason: "missing start timestamp",
        })?;
        let end_s = fields.next().ok_or(BundleError::MalformedExchange {
            line: line_no,
            reason: "missing end timestamp",
        })?;
        let label_s = fields.next().ok_or(BundleError::MalformedExchange {
            line: line_no,
            reason: "missing label text",
        })?;
        if fields.next().is_some() {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "unexpected extra tab-separated field in label line",
            });
        }

        let start_sec = parse_label_time(start_s, line_no)?;
        let end_sec = parse_label_time(end_s, line_no)?;
        validate_label_fields(start_sec, end_sec, label_s, line_no)?;
        if start_sec < prev_start {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "label start_sec must be non-decreasing",
            });
        }
        prev_start = start_sec;

        budget.charge_alloc((32 + label_s.len()) as u64)?;
        labels.push(AudacityLabel {
            start_sec,
            end_sec,
            text: label_s.to_string(),
        });
    }

    Ok(labels)
}

/// Format Audacity labels into canonical `start_sec\tend_sec\tlabel\n` text under `budget`.
pub fn format_audacity_labels(
    labels: &[AudacityLabel],
    budget: &mut WorkBudget,
) -> Result<String, BundleError> {
    budget.charge(1)?;
    if labels.len() > MAX_LABELS {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_LABELS",
            actual: labels.len() as u64,
            max: MAX_LABELS as u64,
        });
    }
    let mut out = String::new();
    let mut line_buf = String::with_capacity(64);
    let mut prev_start = 0.0_f64;
    for (idx, lbl) in labels.iter().enumerate() {
        budget.charge(1)?;
        let line_no = idx + 1;
        validate_label_fields(lbl.start_sec, lbl.end_sec, &lbl.text, line_no)?;
        let start_clean = ftz_non_neg_sec(lbl.start_sec);
        let end_clean = ftz_non_neg_sec(lbl.end_sec);
        if start_clean < prev_start {
            return Err(BundleError::MalformedExchange {
                line: line_no,
                reason: "label start_sec must be non-decreasing",
            });
        }
        prev_start = start_clean;
        use std::fmt::Write as _;
        line_buf.clear();
        let _ = writeln!(line_buf, "{start_clean}\t{end_clean}\t{}", lbl.text);
        append_checked_line(
            &mut out,
            &line_buf,
            MAX_LABEL_BYTES,
            "MAX_LABEL_BYTES",
            budget,
        )?;
    }
    Ok(out)
}

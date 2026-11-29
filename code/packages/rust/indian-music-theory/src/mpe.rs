//! # Self-Contained MIDI 1.0 / MPE Event Exporter (`IND01`)
//!
//! Exports microtonal Indian classical performances and ornament trajectories
//! as standard **MIDI Polyphonic Expression (MPE)** byte streams:
//!
//! - Master Channel (`0` / MIDI Ch 1) MPE Configuration Message (`MCM`, RPN `00 06`)
//!   and Pitch Bend Sensitivity (`RPN 00 00`, default `±48` semitones).
//! - Member Channels (`1..=15` / MIDI Ch 2..16) with per-note Note-On, 14-bit
//!   Pitch Bend (`0xE0..0xEF`), `CC74` Slide/Timbre (`0xB0..0xBF`), Channel
//!   Pressure (`0xD0..0xDF`), and Note-Off (`0x80..0x8F`).
//! - Strict output bounds (`MAX_MPE_EVENTS`, `MAX_MPE_BYTES`) preventing `CWE-400`.

use crate::error::MusicTheoryError;
use crate::ornament::CurvePoint;

/// Default MPE Pitch Bend range in semitones (`±48` semitones = `±4800` cents).
pub const DEFAULT_MPE_BEND_RANGE_SEMITONES: u8 = 48;

/// Maximum supported MPE Pitch Bend range in semitones (`±96` semitones).
pub const MAX_MPE_BEND_RANGE_SEMITONES: u8 = 96;

/// Neutral 14-bit MIDI Pitch Bend center value (`0x2000` = `8192`).
pub const MIDI_PITCH_BEND_CENTER: u16 = 8192;

/// Maximum 14-bit MIDI Pitch Bend value (`0x3FFF` = `16383`).
pub const MIDI_PITCH_BEND_MAX: u16 = 16383;

/// Maximum MPE events exported in a single stream (`CWE-400`).
pub const MAX_MPE_EVENTS: usize = 65_536;

/// Maximum serialized MIDI 1.0 byte length emitted by [`encode_midi_messages`] (`CWE-400`).
pub const MAX_MPE_BYTES: usize = 1_048_576;

/// Validated 14-bit MIDI Pitch Bend value in `[0, 16383]` (Warrant-bound composite).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PitchBend14 {
    pub value: u16,
}

/// Convert a signed integer cent offset to a [`PitchBend14`] record (Warrant-bound).
pub fn mpe_pitch_bend_14bit_record(
    cents: i64,
    bend_range_semitones: u8,
) -> Result<PitchBend14, MusicTheoryError> {
    let value = mpe_pitch_bend_14bit(cents, bend_range_semitones)?;
    Ok(PitchBend14 { value })
}

/// Convert a signed integer cent offset to a 14-bit MIDI Pitch Bend value `[0, 16383]`.
///
/// Rejects `bend_range_semitones == 0` or `> 96`, and rejects `|cents| > bend_range_semitones * 100`.
///
/// # Examples
///
/// ```
/// use indian_music_theory::mpe_pitch_bend_14bit;
/// assert_eq!(mpe_pitch_bend_14bit(0, 48).unwrap(), 8192);
/// assert_eq!(mpe_pitch_bend_14bit(4800, 48).unwrap(), 16383);
/// assert_eq!(mpe_pitch_bend_14bit(-4800, 48).unwrap(), 0);
/// assert!(mpe_pitch_bend_14bit(4801, 48).is_err());
/// ```
pub fn mpe_pitch_bend_14bit(
    cents: i64,
    bend_range_semitones: u8,
) -> Result<u16, MusicTheoryError> {
    if bend_range_semitones == 0 || bend_range_semitones > MAX_MPE_BEND_RANGE_SEMITONES {
        return Err(MusicTheoryError::invalid_input(format!(
            "bend_range_semitones must be in 1..={MAX_MPE_BEND_RANGE_SEMITONES}, got {bend_range_semitones}"
        )));
    }
    let max_cents = (bend_range_semitones as i64) * 100;
    if cents < -max_cents || cents > max_cents {
        return Err(MusicTheoryError::invalid_input(format!(
            "cents {cents} out of range [-{max_cents}, {max_cents}]"
        )));
    }
    let delta = (cents * 8192) / max_cents;
    let raw = 8192 + delta;
    Ok(raw.clamp(0, MIDI_PITCH_BEND_MAX as i64) as u16)
}

/// Convert a finite floating-point cent offset to a 14-bit MIDI Pitch Bend value `[0, 16383]`.
pub fn mpe_pitch_bend_14bit_f64(
    cents: f64,
    bend_range_semitones: u8,
) -> Result<u16, MusicTheoryError> {
    if !cents.is_finite() {
        return Err(MusicTheoryError::invalid_input("cents must be finite"));
    }
    if bend_range_semitones == 0 || bend_range_semitones > MAX_MPE_BEND_RANGE_SEMITONES {
        return Err(MusicTheoryError::invalid_input(format!(
            "bend_range_semitones must be in 1..={MAX_MPE_BEND_RANGE_SEMITONES}, got {bend_range_semitones}"
        )));
    }
    let max_cents = (bend_range_semitones as f64) * 100.0;
    if cents.abs() > max_cents {
        return Err(MusicTheoryError::invalid_input(format!(
            "cents {cents} exceeds ±{max_cents}"
        )));
    }
    let scaled = 8192.0 + (cents / max_cents) * 8192.0;
    Ok(scaled.round().clamp(0.0, MIDI_PITCH_BEND_MAX as f64) as u16)
}

/// Standard MIDI 1.0 / MPE channel event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MpeEvent {
    /// MPE Configuration Message (RPN `00 06`) on `master_channel` (`0` or `15`).
    MpeConfiguration {
        master_channel: u8,
        member_channels: u8,
    },
    /// RPN `00 00` Pitch Bend Sensitivity on `channel`.
    RpnPitchBendRange {
        channel: u8,
        semitones: u8,
        cents: u8,
    },
    /// Note On (`0x90 | channel`).
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    /// Note Off (`0x80 | channel`).
    NoteOff {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    /// 14-bit Pitch Bend (`0xE0 | channel`, value in `0..=16383`).
    PitchBend {
        channel: u8,
        value_14bit: u16,
    },
    /// MPE Slide / Timbre (`CC74`).
    SlideCc74 {
        channel: u8,
        value: u8,
    },
    /// Channel Pressure / Aftertouch (`0xD0 | channel`).
    ChannelPressure {
        channel: u8,
        value: u8,
    },
}

fn validate_channel(ch: u8) -> Result<u8, MusicTheoryError> {
    if ch > 15 {
        return Err(MusicTheoryError::invalid_input(format!(
            "MIDI channel must be in 0..=15, got {ch}"
        )));
    }
    Ok(ch)
}

fn validate_data7(name: &str, val: u8) -> Result<u8, MusicTheoryError> {
    if val > 127 {
        return Err(MusicTheoryError::invalid_input(format!(
            "{name} must be in 0..=127, got {val}"
        )));
    }
    Ok(val)
}

/// Emit Lower-Zone MPE configuration and `±bend_range_semitones` sensitivity setup events.
pub fn configure_lower_zone(
    member_channels: u8,
    bend_range_semitones: u8,
) -> Result<Vec<MpeEvent>, MusicTheoryError> {
    if member_channels == 0 || member_channels > 15 {
        return Err(MusicTheoryError::invalid_input(format!(
            "MPE lower-zone member_channels must be in 1..=15, got {member_channels}"
        )));
    }
    if bend_range_semitones == 0 || bend_range_semitones > MAX_MPE_BEND_RANGE_SEMITONES {
        return Err(MusicTheoryError::invalid_input(format!(
            "bend_range_semitones must be in 1..={MAX_MPE_BEND_RANGE_SEMITONES}, got {bend_range_semitones}"
        )));
    }
    let mut events = Vec::with_capacity(2 + (member_channels as usize));
    events.push(MpeEvent::MpeConfiguration {
        master_channel: 0,
        member_channels,
    });
    events.push(MpeEvent::RpnPitchBendRange {
        channel: 0,
        semitones: 2,
        cents: 0,
    });
    for ch in 1..=member_channels {
        events.push(MpeEvent::RpnPitchBendRange {
            channel: ch,
            semitones: bend_range_semitones,
            cents: 0,
        });
    }
    Ok(events)
}

/// Convert an ornament [`CurvePoint`] slice into a bounded sequence of MPE channel events.
pub fn export_ornament_note(
    member_channel: u8,
    base_midi_note: u8,
    velocity: u8,
    curve: &[CurvePoint],
    bend_range_semitones: u8,
) -> Result<Vec<MpeEvent>, MusicTheoryError> {
    if member_channel == 0 || member_channel > 15 {
        return Err(MusicTheoryError::invalid_input(format!(
            "MPE member_channel must be in 1..=15, got {member_channel}"
        )));
    }
    validate_data7("base_midi_note", base_midi_note)?;
    validate_data7("velocity", velocity)?;
    if curve.is_empty() {
        return Err(MusicTheoryError::invalid_input("ornament curve cannot be empty"));
    }
    // 2 initial/final events (NoteOn + NoteOff) + 3 events per curve point.
    let estimated_events = curve
        .len()
        .checked_mul(3)
        .and_then(|n| n.checked_add(2))
        .ok_or_else(|| MusicTheoryError::capacity_exceeded("MPE event count overflow"))?;
    if estimated_events > MAX_MPE_EVENTS {
        return Err(MusicTheoryError::capacity_exceeded(format!(
            "exported event count {estimated_events} exceeds MAX_MPE_EVENTS ({MAX_MPE_EVENTS})"
        )));
    }

    let first_bend = mpe_pitch_bend_14bit_f64(curve[0].pitch_cents, bend_range_semitones)?;
    let mut events = Vec::with_capacity(estimated_events);
    events.push(MpeEvent::PitchBend {
        channel: member_channel,
        value_14bit: first_bend,
    });
    events.push(MpeEvent::NoteOn {
        channel: member_channel,
        note: base_midi_note,
        velocity,
    });

    for pt in curve {
        let bend = mpe_pitch_bend_14bit_f64(pt.pitch_cents, bend_range_semitones)?;
        let cc74 = validate_data7("timbre_cc74", pt.timbre_cc74)?;
        let press = validate_data7("pressure", pt.pressure)?;
        events.push(MpeEvent::PitchBend {
            channel: member_channel,
            value_14bit: bend,
        });
        events.push(MpeEvent::SlideCc74 {
            channel: member_channel,
            value: cc74,
        });
        events.push(MpeEvent::ChannelPressure {
            channel: member_channel,
            value: press,
        });
    }

    events.push(MpeEvent::NoteOff {
        channel: member_channel,
        note: base_midi_note,
        velocity: 0,
    });
    Ok(events)
}

/// Encode a slice of [`MpeEvent`]s into standard MIDI 1.0 channel voice bytes (bounded).
pub fn encode_midi_messages(events: &[MpeEvent]) -> Result<Vec<u8>, MusicTheoryError> {
    if events.len() > MAX_MPE_EVENTS {
        return Err(MusicTheoryError::capacity_exceeded(format!(
            "event count {} exceeds MAX_MPE_EVENTS ({MAX_MPE_EVENTS})",
            events.len()
        )));
    }
    let mut bytes = Vec::with_capacity(events.len().saturating_mul(3).min(MAX_MPE_BYTES));

    for &ev in events {
        match ev {
            MpeEvent::MpeConfiguration {
                master_channel,
                member_channels,
            } => {
                if master_channel != 0 && master_channel != 15 {
                    return Err(MusicTheoryError::invalid_input(
                        "MPE master_channel must be 0 or 15",
                    ));
                }
                if member_channels > 15 {
                    return Err(MusicTheoryError::invalid_input(
                        "member_channels must be in 0..=15",
                    ));
                }
                push_checked(
                    &mut bytes,
                    &[
                        0xB0 | master_channel,
                        101,
                        0,
                        0xB0 | master_channel,
                        100,
                        6,
                        0xB0 | master_channel,
                        6,
                        member_channels,
                    ],
                )?;
            }
            MpeEvent::RpnPitchBendRange {
                channel,
                semitones,
                cents,
            } => {
                let ch = validate_channel(channel)?;
                let st = validate_data7("semitones", semitones)?;
                let ct = validate_data7("cents", cents)?;
                push_checked(
                    &mut bytes,
                    &[
                        0xB0 | ch,
                        101,
                        0,
                        0xB0 | ch,
                        100,
                        0,
                        0xB0 | ch,
                        6,
                        st,
                        0xB0 | ch,
                        38,
                        ct,
                    ],
                )?;
            }
            MpeEvent::NoteOn {
                channel,
                note,
                velocity,
            } => {
                let ch = validate_channel(channel)?;
                let n = validate_data7("note", note)?;
                let v = validate_data7("velocity", velocity)?;
                push_checked(&mut bytes, &[0x90 | ch, n, v])?;
            }
            MpeEvent::NoteOff {
                channel,
                note,
                velocity,
            } => {
                let ch = validate_channel(channel)?;
                let n = validate_data7("note", note)?;
                let v = validate_data7("velocity", velocity)?;
                push_checked(&mut bytes, &[0x80 | ch, n, v])?;
            }
            MpeEvent::PitchBend {
                channel,
                value_14bit,
            } => {
                let ch = validate_channel(channel)?;
                if value_14bit > MIDI_PITCH_BEND_MAX {
                    return Err(MusicTheoryError::invalid_input(format!(
                        "14-bit pitch bend {value_14bit} exceeds {MIDI_PITCH_BEND_MAX}"
                    )));
                }
                let lsb = (value_14bit & 0x7F) as u8;
                let msb = ((value_14bit >> 7) & 0x7F) as u8;
                push_checked(&mut bytes, &[0xE0 | ch, lsb, msb])?;
            }
            MpeEvent::SlideCc74 { channel, value } => {
                let ch = validate_channel(channel)?;
                let val = validate_data7("cc74", value)?;
                push_checked(&mut bytes, &[0xB0 | ch, 74, val])?;
            }
            MpeEvent::ChannelPressure { channel, value } => {
                let ch = validate_channel(channel)?;
                let val = validate_data7("pressure", value)?;
                push_checked(&mut bytes, &[0xD0 | ch, val])?;
            }
        }
    }

    Ok(bytes)
}

fn push_checked(buf: &mut Vec<u8>, slice: &[u8]) -> Result<(), MusicTheoryError> {
    if buf.len().saturating_add(slice.len()) > MAX_MPE_BYTES {
        return Err(MusicTheoryError::capacity_exceeded(format!(
            "MIDI byte stream exceeds MAX_MPE_BYTES ({MAX_MPE_BYTES})"
        )));
    }
    buf.extend_from_slice(slice);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ornament::{generate_meend_curve, MeendKind};

    #[test]
    fn encode_mpe_stream_round_trip() {
        let mut events = configure_lower_zone(4, DEFAULT_MPE_BEND_RANGE_SEMITONES).unwrap();
        let curve = generate_meend_curve(0.0, 203.91, 0.25, 8, MeendKind::SmoothCosine).unwrap();
        events.extend(export_ornament_note(1, 60, 100, &curve, DEFAULT_MPE_BEND_RANGE_SEMITONES).unwrap());
        let bytes = encode_midi_messages(&events).unwrap();
        assert!(!bytes.is_empty());
        assert!(bytes.len() <= MAX_MPE_BYTES);
        // First status byte is Master Ch 0 Control Change (0xB0)
        assert_eq!(bytes[0], 0xB0);
        // Ends with NoteOff on member channel 1 (0x81, 60, 0)
        assert_eq!(&bytes[bytes.len() - 3..], &[0x81, 60, 0]);
    }
}

//! MIDI 1.0 channel voice, SysEx, and Meta event types (DAW03).

use crate::error::{
    MidiError, MAX_META_BYTES, MAX_SYSEX_BYTES, MAX_TEMPO_US_PER_QUARTER, MAX_VLQ_VALUE,
    MIN_TEMPO_US_PER_QUARTER, PITCH_BEND_MAX,
};

/// Validate that a MIDI channel index is in `0..=15`.
pub fn validate_channel(channel: u8) -> Result<u8, MidiError> {
    if channel > 15 {
        return Err(MidiError::InvalidParameter {
            field: "channel",
            reason: format!("MIDI channel {channel} out of range 0..=15"),
        });
    }
    Ok(channel)
}

/// Validate that a 7-bit MIDI data value is in `0..=127`.
pub fn validate_data7(field: &'static str, value: u8) -> Result<u8, MidiError> {
    if value > 127 {
        return Err(MidiError::InvalidParameter {
            field,
            reason: format!("7-bit MIDI value {value} out of range 0..=127"),
        });
    }
    Ok(value)
}

/// Validate a 14-bit MIDI pitch-bend value (`0..=16383`).
pub fn validate_pitch_bend_14(value: u16) -> Result<u16, MidiError> {
    if value > PITCH_BEND_MAX {
        return Err(MidiError::InvalidParameter {
            field: "pitch_bend",
            reason: format!("14-bit pitch bend {value} out of range 0..={PITCH_BEND_MAX}"),
        });
    }
    Ok(value)
}

/// MIDI 1.0 Channel Voice messages (status `0x80..=0xEF`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelMessage {
    /// Note Off (`0x8n note velocity`).
    NoteOff {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    /// Note On (`0x9n note velocity`). Note: velocity `0` is preserved verbatim.
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    /// Polyphonic Key Pressure / Aftertouch (`0xAn note pressure`).
    PolyAftertouch {
        channel: u8,
        note: u8,
        pressure: u8,
    },
    /// Control Change (`0xBn controller value`).
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    /// Program Change (`0xCn program`).
    ProgramChange { channel: u8, program: u8 },
    /// Channel Pressure / Aftertouch (`0xDn pressure`).
    ChannelPressure { channel: u8, pressure: u8 },
    /// 14-bit Pitch Bend (`0xEn lsb msb`), centered at `8192`.
    PitchBend { channel: u8, value: u16 },
}

impl ChannelMessage {
    /// Validate all fields of a [`ChannelMessage`] (`channel <= 15`, 7-bit data `<= 127`, pitch bend `<= 16383`).
    pub fn validate(&self) -> Result<(), MidiError> {
        match *self {
            Self::NoteOff {
                channel,
                note,
                velocity,
            } => {
                validate_channel(channel)?;
                validate_data7("note", note)?;
                validate_data7("velocity", velocity)?;
            }
            Self::NoteOn {
                channel,
                note,
                velocity,
            } => {
                validate_channel(channel)?;
                validate_data7("note", note)?;
                validate_data7("velocity", velocity)?;
            }
            Self::PolyAftertouch {
                channel,
                note,
                pressure,
            } => {
                validate_channel(channel)?;
                validate_data7("note", note)?;
                validate_data7("pressure", pressure)?;
            }
            Self::ControlChange {
                channel,
                controller,
                value,
            } => {
                validate_channel(channel)?;
                validate_data7("controller", controller)?;
                validate_data7("value", value)?;
            }
            Self::ProgramChange { channel, program } => {
                validate_channel(channel)?;
                validate_data7("program", program)?;
            }
            Self::ChannelPressure { channel, pressure } => {
                validate_channel(channel)?;
                validate_data7("pressure", pressure)?;
            }
            Self::PitchBend { channel, value } => {
                validate_channel(channel)?;
                validate_pitch_bend_14(value)?;
            }
        }
        Ok(())
    }

    /// Return the MIDI status byte (`0x80..=0xEF`) for this message, after validation.
    pub fn status_byte(&self) -> Result<u8, MidiError> {
        self.validate()?;
        let status = match *self {
            Self::NoteOff { channel, .. } => 0x80 | channel,
            Self::NoteOn { channel, .. } => 0x90 | channel,
            Self::PolyAftertouch { channel, .. } => 0xA0 | channel,
            Self::ControlChange { channel, .. } => 0xB0 | channel,
            Self::ProgramChange { channel, .. } => 0xC0 | channel,
            Self::ChannelPressure { channel, .. } => 0xD0 | channel,
            Self::PitchBend { channel, .. } => 0xE0 | channel,
        };
        Ok(status)
    }

    /// Return the 0-based MIDI channel (`0..=15`).
    pub fn channel(&self) -> u8 {
        match *self {
            Self::NoteOff { channel, .. }
            | Self::NoteOn { channel, .. }
            | Self::PolyAftertouch { channel, .. }
            | Self::ControlChange { channel, .. }
            | Self::ProgramChange { channel, .. }
            | Self::ChannelPressure { channel, .. }
            | Self::PitchBend { channel, .. } => channel,
        }
    }

    /// Decode a channel voice message given a validated status byte (`0x80..=0xEF`) and remaining slice.
    pub(crate) fn decode_with_status(
        status: u8,
        data: &[u8],
        base_offset: usize,
    ) -> Result<(Self, usize), MidiError> {
        let kind = status & 0xF0;
        let channel = status & 0x0F;
        match kind {
            0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => {
                if data.len() < 2 {
                    return Err(MidiError::UnexpectedEof {
                        context: "2-byte MIDI channel message",
                    });
                }
                let d0 = data[0];
                let d1 = data[1];
                if d0 >= 0x80 {
                    return Err(MidiError::InvalidDataByte {
                        byte: d0,
                        offset: base_offset,
                    });
                }
                if d1 >= 0x80 {
                    return Err(MidiError::InvalidDataByte {
                        byte: d1,
                        offset: base_offset + 1,
                    });
                }
                let msg = match kind {
                    0x80 => Self::NoteOff {
                        channel,
                        note: d0,
                        velocity: d1,
                    },
                    0x90 => Self::NoteOn {
                        channel,
                        note: d0,
                        velocity: d1,
                    },
                    0xA0 => Self::PolyAftertouch {
                        channel,
                        note: d0,
                        pressure: d1,
                    },
                    0xB0 => Self::ControlChange {
                        channel,
                        controller: d0,
                        value: d1,
                    },
                    0xE0 => Self::PitchBend {
                        channel,
                        value: u16::from(d0) | (u16::from(d1) << 7),
                    },
                    _ => unreachable!(),
                };
                Ok((msg, 2))
            }
            0xC0 | 0xD0 => {
                if data.is_empty() {
                    return Err(MidiError::UnexpectedEof {
                        context: "1-byte MIDI channel message",
                    });
                }
                let d0 = data[0];
                if d0 >= 0x80 {
                    return Err(MidiError::InvalidDataByte {
                        byte: d0,
                        offset: base_offset,
                    });
                }
                let msg = if kind == 0xC0 {
                    Self::ProgramChange {
                        channel,
                        program: d0,
                    }
                } else {
                    Self::ChannelPressure {
                        channel,
                        pressure: d0,
                    }
                };
                Ok((msg, 1))
            }
            _ => Err(MidiError::InvalidStatusByte {
                status,
                offset: base_offset,
            }),
        }
    }

    /// Encode this channel message (with explicit status byte) into `out`.
    pub fn encode_into(&self, out: &mut Vec<u8>) -> Result<(), MidiError> {
        let status = self.status_byte()?;
        out.push(status);
        match *self {
            Self::NoteOff { note, velocity, .. }
            | Self::NoteOn { note, velocity, .. } => {
                out.push(note);
                out.push(velocity);
            }
            Self::PolyAftertouch { note, pressure, .. } => {
                out.push(note);
                out.push(pressure);
            }
            Self::ControlChange {
                controller, value, ..
            } => {
                out.push(controller);
                out.push(value);
            }
            Self::ProgramChange { program, .. } => {
                out.push(program);
            }
            Self::ChannelPressure { pressure, .. } => {
                out.push(pressure);
            }
            Self::PitchBend { value, .. } => {
                out.push((value & 0x7F) as u8);
                out.push(((value >> 7) & 0x7F) as u8);
            }
        }
        Ok(())
    }
}

/// SMF SysEx event framing prefix (`0xF0` normal SysEx or `0xF7` escaped/continuation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysExKind {
    /// Normal SMF SysEx (`0xF0 <len> <payload...>`).
    F0,
    /// Escaped/continuation SMF SysEx (`0xF7 <len> <payload...>`).
    F7,
}

/// Structured view of common SMF Meta events (`0xFF <type> <len> <data...>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaEvent {
    /// End of Track (`0x2F`, empty payload).
    EndOfTrack,
    /// Set Tempo (`0x51`, 3-byte big-endian microseconds per quarter note).
    SetTempo { microseconds_per_quarter: u32 },
    /// Time Signature (`0x58`, 4 bytes).
    TimeSignature {
        numerator: u8,
        denominator_pow2: u8,
        clocks_per_click: u8,
        thirty_seconds_per_quarter: u8,
    },
    /// Key Signature (`0x59`, 2 bytes).
    KeySignature { sharps_flats: i8, is_minor: bool },
    /// Track Name (`0x03`).
    TrackName(Vec<u8>),
    /// Any other Meta event (`meta_type`, raw payload).
    Other { meta_type: u8, data: Vec<u8> },
}

impl MetaEvent {
    /// Encode a structured [`MetaEvent`] into `(meta_type, payload)` after validation.
    pub fn to_raw(&self) -> Result<(u8, Vec<u8>), MidiError> {
        match self {
            Self::EndOfTrack => Ok((0x2F, Vec::new())),
            Self::SetTempo {
                microseconds_per_quarter,
            } => {
                let us = *microseconds_per_quarter;
                if !(MIN_TEMPO_US_PER_QUARTER..=MAX_TEMPO_US_PER_QUARTER).contains(&us) {
                    return Err(MidiError::InvalidParameter {
                        field: "microseconds_per_quarter",
                        reason: format!(
                            "tempo {us} out of 24-bit range {MIN_TEMPO_US_PER_QUARTER}..={MAX_TEMPO_US_PER_QUARTER}"
                        ),
                    });
                }
                Ok((0x51, vec![(us >> 16) as u8, (us >> 8) as u8, us as u8]))
            }
            Self::TimeSignature {
                numerator,
                denominator_pow2,
                clocks_per_click,
                thirty_seconds_per_quarter,
            } => Ok((
                0x58,
                vec![
                    *numerator,
                    *denominator_pow2,
                    *clocks_per_click,
                    *thirty_seconds_per_quarter,
                ],
            )),
            Self::KeySignature {
                sharps_flats,
                is_minor,
            } => {
                if !(-7..=7).contains(sharps_flats) {
                    return Err(MidiError::InvalidParameter {
                        field: "sharps_flats",
                        reason: format!("key signature sharps_flats {sharps_flats} out of -7..=7"),
                    });
                }
                Ok((
                    0x59,
                    vec![*sharps_flats as u8, if *is_minor { 1 } else { 0 }],
                ))
            }
            Self::TrackName(bytes) => {
                if bytes.len() > MAX_META_BYTES {
                    return Err(MidiError::LimitExceeded {
                        limit: "MAX_META_BYTES",
                        actual: bytes.len(),
                        max: MAX_META_BYTES,
                    });
                }
                Ok((0x03, bytes.clone()))
            }
            Self::Other { meta_type, data } => {
                if *meta_type >= 0x80 {
                    return Err(MidiError::InvalidParameter {
                        field: "meta_type",
                        reason: format!("SMF meta_type 0x{meta_type:02X} must be < 0x80"),
                    });
                }
                if data.len() > MAX_META_BYTES {
                    return Err(MidiError::LimitExceeded {
                        limit: "MAX_META_BYTES",
                        actual: data.len(),
                        max: MAX_META_BYTES,
                    });
                }
                Ok((*meta_type, data.clone()))
            }
        }
    }

    /// Decode a raw SMF Meta event `(meta_type, data)` into a structured [`MetaEvent`].
    pub fn from_raw(meta_type: u8, data: &[u8]) -> Result<Self, MidiError> {
        if meta_type >= 0x80 {
            return Err(MidiError::InvalidParameter {
                field: "meta_type",
                reason: format!("SMF meta_type 0x{meta_type:02X} must be < 0x80"),
            });
        }
        if data.len() > MAX_META_BYTES {
            return Err(MidiError::LimitExceeded {
                limit: "MAX_META_BYTES",
                actual: data.len(),
                max: MAX_META_BYTES,
            });
        }
        match meta_type {
            0x2F => {
                if !data.is_empty() {
                    return Err(MidiError::InvalidParameter {
                        field: "end_of_track",
                        reason: format!("EndOfTrack meta event must be empty, got {} bytes", data.len()),
                    });
                }
                Ok(Self::EndOfTrack)
            }
            0x51 => {
                if data.len() != 3 {
                    return Err(MidiError::InvalidParameter {
                        field: "set_tempo",
                        reason: format!("SetTempo meta event must be 3 bytes, got {}", data.len()),
                    });
                }
                let us = (u32::from(data[0]) << 16)
                    | (u32::from(data[1]) << 8)
                    | u32::from(data[2]);
                if us < MIN_TEMPO_US_PER_QUARTER {
                    return Err(MidiError::InvalidParameter {
                        field: "microseconds_per_quarter",
                        reason: "SetTempo value cannot be zero".to_string(),
                    });
                }
                Ok(Self::SetTempo {
                    microseconds_per_quarter: us,
                })
            }
            0x58 => {
                if data.len() != 4 {
                    return Err(MidiError::InvalidParameter {
                        field: "time_signature",
                        reason: format!("TimeSignature meta event must be 4 bytes, got {}", data.len()),
                    });
                }
                Ok(Self::TimeSignature {
                    numerator: data[0],
                    denominator_pow2: data[1],
                    clocks_per_click: data[2],
                    thirty_seconds_per_quarter: data[3],
                })
            }
            0x59 => {
                if data.len() != 2 {
                    return Err(MidiError::InvalidParameter {
                        field: "key_signature",
                        reason: format!("KeySignature meta event must be 2 bytes, got {}", data.len()),
                    });
                }
                let sharps_flats = data[0] as i8;
                if !(-7..=7).contains(&sharps_flats) {
                    return Err(MidiError::InvalidParameter {
                        field: "sharps_flats",
                        reason: format!("key signature sharps_flats {sharps_flats} out of -7..=7"),
                    });
                }
                if data[1] > 1 {
                    return Err(MidiError::InvalidParameter {
                        field: "is_minor",
                        reason: format!("key signature mode byte {} must be 0 or 1", data[1]),
                    });
                }
                Ok(Self::KeySignature {
                    sharps_flats,
                    is_minor: data[1] != 0,
                })
            }
            0x03 => Ok(Self::TrackName(data.to_vec())),
            _ => Ok(Self::Other {
                meta_type,
                data: data.to_vec(),
            }),
        }
    }
}

/// Payload of a timed SMF event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiEventKind {
    /// Channel Voice message (`0x80..=0xEF`).
    Channel(ChannelMessage),
    /// System Exclusive message (`0xF0` or `0xF7`), payload capped at [`MAX_SYSEX_BYTES`].
    SysEx { kind: SysExKind, data: Vec<u8> },
    /// SMF Meta event (`0xFF`), payload capped at [`MAX_META_BYTES`].
    Meta { meta_type: u8, data: Vec<u8> },
}

impl MidiEventKind {
    /// Validate invariants of this event payload.
    pub fn validate(&self) -> Result<(), MidiError> {
        match self {
            Self::Channel(msg) => msg.validate(),
            Self::SysEx { data, .. } => {
                if data.len() > MAX_SYSEX_BYTES {
                    return Err(MidiError::LimitExceeded {
                        limit: "MAX_SYSEX_BYTES",
                        actual: data.len(),
                        max: MAX_SYSEX_BYTES,
                    });
                }
                Ok(())
            }
            Self::Meta { meta_type, data } => {
                if *meta_type >= 0x80 {
                    return Err(MidiError::InvalidParameter {
                        field: "meta_type",
                        reason: format!("SMF meta_type 0x{meta_type:02X} must be < 0x80"),
                    });
                }
                if data.len() > MAX_META_BYTES {
                    return Err(MidiError::LimitExceeded {
                        limit: "MAX_META_BYTES",
                        actual: data.len(),
                        max: MAX_META_BYTES,
                    });
                }
                if *meta_type == 0x2F && !data.is_empty() {
                    return Err(MidiError::InvalidParameter {
                        field: "end_of_track",
                        reason: "EndOfTrack meta payload must have length 0".to_string(),
                    });
                }
                Ok(())
            }
        }
    }

    /// Interpret this event as a structured [`MetaEvent`] if it is [`MidiEventKind::Meta`].
    pub fn as_meta(&self) -> Result<Option<MetaEvent>, MidiError> {
        match self {
            Self::Meta { meta_type, data } => MetaEvent::from_raw(*meta_type, data).map(Some),
            _ => Ok(None),
        }
    }
}

/// A single SMF track event with its 28-bit delta-time in ticks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiEvent {
    /// Delta-time in ticks since the previous event on this track (`0..=0x0FFF_FFFF`).
    pub delta_ticks: u32,
    /// Event payload.
    pub kind: MidiEventKind,
}

impl MidiEvent {
    /// Construct and validate a [`MidiEvent`].
    pub fn new(delta_ticks: u32, kind: MidiEventKind) -> Result<Self, MidiError> {
        if delta_ticks > MAX_VLQ_VALUE {
            return Err(MidiError::VlqOverflow { value: delta_ticks });
        }
        kind.validate()?;
        Ok(Self { delta_ticks, kind })
    }
}

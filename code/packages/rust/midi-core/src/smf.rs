//! Standard MIDI File (SMF Type 0 / 1 / 2) parser and encoder (DAW03).
//!
//! # Security Guarantees
//! - **Iterative Only (CWE-674 / CWE-835)**: Zero recursion; every loop advances
//!   the byte cursor strictly monotonically and checks `MAX_TRACKS` and `MAX_EVENTS`.
//! - **Allocation Bomb Defense (CWE-400 / CWE-125)**: Every chunk header (`MThd` /
//!   `MTrk`) and variable-length event payload (`SysEx`, `Meta`) validates its
//!   declared byte length against remaining input bytes and package limits before
//!   any buffer allocation.
//! - **Strict Running Status (CWE-20)**: Running status is initialized to `None`
//!   at the start of each `MTrk`, cleared whenever SysEx (`0xF0`/`0xF7`) or Meta
//!   (`0xFF`) is encountered, and fails closed with [`MidiError::MissingStatusByte`]
//!   if a data byte arrives while running status is unset.

use crate::error::{
    MidiError, MAX_EVENTS, MAX_META_BYTES, MAX_MIDI_BYTES, MAX_PPQN, MAX_SYSEX_BYTES, MAX_TRACKS,
    MIN_PPQN,
};
use crate::midi::{ChannelMessage, MidiEvent, MidiEventKind, SysExKind};
use crate::vlq::{decode_vlq, encode_vlq_into};

const MTHD_MAGIC: &[u8; 4] = b"MThd";
const MTRK_MAGIC: &[u8; 4] = b"MTrk";
const MTHD_HEADER_LEN: u32 = 6;
const CHUNK_PREFIX_LEN: usize = 8;

/// Standard MIDI File format type (`0`, `1`, or `2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmfFormat {
    /// Format 0: single multi-channel track (`tracks.len() == 1`).
    SingleTrack = 0,
    /// Format 1: multiple synchronous tracks sharing a common tempo/time map.
    MultiTrackSync = 1,
    /// Format 2: multiple independent asynchronous tracks.
    MultiTrackAsync = 2,
}

impl SmfFormat {
    /// Parse an SMF header format `u16` (`0`, `1`, or `2`).
    pub fn from_u16(raw: u16) -> Result<Self, MidiError> {
        match raw {
            0 => Ok(Self::SingleTrack),
            1 => Ok(Self::MultiTrackSync),
            2 => Ok(Self::MultiTrackAsync),
            _ => Err(MidiError::InvalidHeader {
                reason: format!("unsupported SMF format {raw} (expected 0, 1, or 2)"),
            }),
        }
    }

    /// Encode this SMF format as its 16-bit header code (`0`, `1`, or `2`).
    pub const fn to_u16(self) -> u16 {
        self as u16
    }
}

/// Validated SMPTE timecode frame rates permitted in SMF division headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmpteFps {
    /// 24 frames per second (`-24` in SMF header).
    Fps24,
    /// 25 frames per second (`-25` in SMF header).
    Fps25,
    /// 29.97 drop-frame (`-29` in SMF header).
    Fps29Drop,
    /// 30 frames per second (`-30` in SMF header).
    Fps30,
}

impl SmpteFps {
    fn from_signed_byte(b: i8) -> Result<Self, MidiError> {
        match b {
            -24 => Ok(Self::Fps24),
            -25 => Ok(Self::Fps25),
            -29 => Ok(Self::Fps29Drop),
            -30 => Ok(Self::Fps30),
            _ => Err(MidiError::InvalidHeader {
                reason: format!("invalid SMPTE frame rate byte {b} (expected -24, -25, -29, -30)"),
            }),
        }
    }

    const fn to_signed_byte(self) -> i8 {
        match self {
            Self::Fps24 => -24,
            Self::Fps25 => -25,
            Self::Fps29Drop => -29,
            Self::Fps30 => -30,
        }
    }
}

/// SMF header timing division.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeDivision {
    /// Metrical ticks per quarter note (`1..=32_767`).
    TicksPerQuarter(u16),
    /// SMPTE timecode frames per second and ticks per frame (`1..=255`).
    Smpte {
        fps: SmpteFps,
        ticks_per_frame: u8,
    },
}

impl TimeDivision {
    /// Decode a 16-bit SMF header division word.
    pub fn from_u16(raw: u16) -> Result<Self, MidiError> {
        if (raw & 0x8000) == 0 {
            let ppqn = raw & 0x7FFF;
            if !(MIN_PPQN..=MAX_PPQN).contains(&ppqn) {
                return Err(MidiError::InvalidHeader {
                    reason: format!("SMF PPQN division must be in {MIN_PPQN}..={MAX_PPQN}, got {ppqn}"),
                });
            }
            Ok(Self::TicksPerQuarter(ppqn))
        } else {
            let fps_byte = ((raw >> 8) as u8) as i8;
            let ticks_per_frame = (raw & 0x00FF) as u8;
            let fps = SmpteFps::from_signed_byte(fps_byte)?;
            if ticks_per_frame == 0 {
                return Err(MidiError::InvalidHeader {
                    reason: "SMPTE ticks_per_frame must be non-zero".to_string(),
                });
            }
            Ok(Self::Smpte {
                fps,
                ticks_per_frame,
            })
        }
    }

    /// Encode this [`TimeDivision`] as a 16-bit SMF header division word.
    pub fn to_u16(self) -> Result<u16, MidiError> {
        match self {
            Self::TicksPerQuarter(ppqn) => {
                if !(MIN_PPQN..=MAX_PPQN).contains(&ppqn) {
                    return Err(MidiError::InvalidHeader {
                        reason: format!("SMF PPQN division {ppqn} out of {MIN_PPQN}..={MAX_PPQN}"),
                    });
                }
                Ok(ppqn)
            }
            Self::Smpte {
                fps,
                ticks_per_frame,
            } => {
                if ticks_per_frame == 0 {
                    return Err(MidiError::InvalidHeader {
                        reason: "SMPTE ticks_per_frame must be non-zero".to_string(),
                    });
                }
                let hi = (fps.to_signed_byte() as u8) as u16;
                Ok((hi << 8) | u16::from(ticks_per_frame))
            }
        }
    }
}

/// A single SMF `MTrk` track containing validated timed events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiTrack {
    /// Ordered sequence of events (normally ending with `Meta(0x2F, [])`).
    pub events: Vec<MidiEvent>,
}

/// Parsed or constructible Standard MIDI File (Type 0, 1, or 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiFile {
    /// SMF file format (`0`, `1`, or `2`).
    pub format: SmfFormat,
    /// Header timing division (PPQN or SMPTE).
    pub division: TimeDivision,
    /// Ordered `MTrk` tracks (`1..=MAX_TRACKS`).
    pub tracks: Vec<MidiTrack>,
}

impl MidiFile {
    /// Construct and validate a [`MidiFile`].
    pub fn new(
        format: SmfFormat,
        division: TimeDivision,
        tracks: Vec<MidiTrack>,
    ) -> Result<Self, MidiError> {
        let file = Self {
            format,
            division,
            tracks,
        };
        file.validate()?;
        Ok(file)
    }

    /// Validate SMF structural, security, and event invariants.
    pub fn validate(&self) -> Result<(), MidiError> {
        let _ = self.division.to_u16()?;
        if self.tracks.is_empty() {
            return Err(MidiError::InvalidHeader {
                reason: "SMF must contain at least 1 track".to_string(),
            });
        }
        if self.tracks.len() > MAX_TRACKS {
            return Err(MidiError::LimitExceeded {
                limit: "MAX_TRACKS",
                actual: self.tracks.len(),
                max: MAX_TRACKS,
            });
        }
        if self.format == SmfFormat::SingleTrack && self.tracks.len() != 1 {
            return Err(MidiError::InvalidHeader {
                reason: format!(
                    "SMF Format 0 requires exactly 1 track, got {}",
                    self.tracks.len()
                ),
            });
        }
        let mut total_events: usize = 0;
        for (track_idx, track) in self.tracks.iter().enumerate() {
            if track.events.is_empty() {
                return Err(MidiError::TrackLengthMismatch {
                    track_index: track_idx,
                    reason: "track has no events (missing EndOfTrack)".to_string(),
                });
            }
            for (ev_idx, ev) in track.events.iter().enumerate() {
                total_events = total_events
                    .checked_add(1)
                    .ok_or(MidiError::ArithmeticOverflow {
                        context: "event count",
                    })?;
                if total_events > MAX_EVENTS {
                    return Err(MidiError::LimitExceeded {
                        limit: "MAX_EVENTS",
                        actual: total_events,
                        max: MAX_EVENTS,
                    });
                }
                if ev.delta_ticks > crate::error::MAX_VLQ_VALUE {
                    return Err(MidiError::VlqOverflow {
                        value: ev.delta_ticks,
                    });
                }
                ev.kind.validate()?;
                let is_eot = matches!(
                    &ev.kind,
                    MidiEventKind::Meta {
                        meta_type: 0x2F,
                        data
                    } if data.is_empty()
                );
                let is_last = ev_idx + 1 == track.events.len();
                if is_eot && !is_last {
                    return Err(MidiError::TrackLengthMismatch {
                        track_index: track_idx,
                        reason: "EndOfTrack (FF 2F 00) appeared before end of track".to_string(),
                    });
                }
                if is_last && !is_eot {
                    return Err(MidiError::TrackLengthMismatch {
                        track_index: track_idx,
                        reason: "track missing terminating EndOfTrack (FF 2F 00)".to_string(),
                    });
                }
            }
        }
        Ok(())
    }
}

/// Parse a Standard MIDI File byte slice into a validated [`MidiFile`].
pub fn parse_smf(bytes: &[u8]) -> Result<MidiFile, MidiError> {
    if bytes.len() > MAX_MIDI_BYTES {
        return Err(MidiError::LimitExceeded {
            limit: "MAX_MIDI_BYTES",
            actual: bytes.len(),
            max: MAX_MIDI_BYTES,
        });
    }
    if bytes.len() < CHUNK_PREFIX_LEN + (MTHD_HEADER_LEN as usize) {
        return Err(MidiError::UnexpectedEof {
            context: "MThd header",
        });
    }
    if &bytes[0..4] != MTHD_MAGIC {
        return Err(MidiError::InvalidHeader {
            reason: "missing 'MThd' magic bytes".to_string(),
        });
    }
    let header_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if header_len != MTHD_HEADER_LEN {
        return Err(MidiError::InvalidHeader {
            reason: format!("MThd chunk length must be 6, got {header_len}"),
        });
    }
    let format = SmfFormat::from_u16(u16::from_be_bytes([bytes[8], bytes[9]]))?;
    let track_count = usize::from(u16::from_be_bytes([bytes[10], bytes[11]]));
    if track_count == 0 {
        return Err(MidiError::InvalidHeader {
            reason: "SMF header declares 0 tracks".to_string(),
        });
    }
    if track_count > MAX_TRACKS {
        return Err(MidiError::LimitExceeded {
            limit: "MAX_TRACKS",
            actual: track_count,
            max: MAX_TRACKS,
        });
    }
    if format == SmfFormat::SingleTrack && track_count != 1 {
        return Err(MidiError::InvalidHeader {
            reason: format!("SMF Format 0 must declare exactly 1 track, got {track_count}"),
        });
    }
    let division = TimeDivision::from_u16(u16::from_be_bytes([bytes[12], bytes[13]]))?;

    let mut pos: usize = 14;
    let mut total_events: usize = 0;
    let mut tracks = Vec::with_capacity(track_count);

    for track_idx in 0..track_count {
        let remaining = bytes.len() - pos;
        if remaining < CHUNK_PREFIX_LEN {
            return Err(MidiError::UnexpectedEof {
                context: "MTrk chunk header",
            });
        }
        if &bytes[pos..pos + 4] != MTRK_MAGIC {
            return Err(MidiError::InvalidTrackHeader {
                track_index: track_idx,
                reason: format!("expected 'MTrk' magic at offset {pos}"),
            });
        }
        let declared_len_u32 = u32::from_be_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]);
        pos += CHUNK_PREFIX_LEN;

        let declared_len = usize::try_from(declared_len_u32).map_err(|_| {
            MidiError::LimitExceeded {
                limit: "MAX_MIDI_BYTES",
                actual: usize::MAX,
                max: MAX_MIDI_BYTES,
            }
        })?;
        let avail = bytes.len() - pos;
        if declared_len > avail {
            return Err(MidiError::TrackLengthMismatch {
                track_index: track_idx,
                reason: format!(
                    "declared MTrk length {declared_len} exceeds remaining {avail} bytes"
                ),
            });
        }
        let track_slice = &bytes[pos..pos + declared_len];
        pos += declared_len;

        let track = parse_track(track_idx, track_slice, &mut total_events)?;
        tracks.push(track);
    }

    if pos != bytes.len() {
        return Err(MidiError::InvalidTrackHeader {
            track_index: track_count,
            reason: format!("unexpected {} trailing bytes after final MTrk", bytes.len() - pos),
        });
    }

    Ok(MidiFile {
        format,
        division,
        tracks,
    })
}

fn parse_track(
    track_idx: usize,
    track_slice: &[u8],
    total_events: &mut usize,
) -> Result<MidiTrack, MidiError> {
    let mut cursor: usize = 0;
    let mut running_status: Option<u8> = None;
    let mut saw_end_of_track = false;
    let mut events = Vec::new();

    while cursor < track_slice.len() {
        if saw_end_of_track {
            return Err(MidiError::TrackLengthMismatch {
                track_index: track_idx,
                reason: format!(
                    "trailing {} bytes after EndOfTrack (FF 2F 00)",
                    track_slice.len() - cursor
                ),
            });
        }
        if *total_events >= MAX_EVENTS {
            return Err(MidiError::LimitExceeded {
                limit: "MAX_EVENTS",
                actual: *total_events + 1,
                max: MAX_EVENTS,
            });
        }
        let (delta_ticks, vlq_len) = decode_vlq(&track_slice[cursor..])?;
        cursor += vlq_len;

        if cursor >= track_slice.len() {
            return Err(MidiError::UnexpectedEof {
                context: "MIDI event status byte",
            });
        }

        let first = track_slice[cursor];
        let kind = if first < 0x80 {
            let status = running_status.ok_or(MidiError::MissingStatusByte {
                track_index: track_idx,
                offset: cursor,
            })?;
            let (msg, used) =
                ChannelMessage::decode_with_status(status, &track_slice[cursor..], cursor)?;
            cursor += used;
            MidiEventKind::Channel(msg)
        } else {
            cursor += 1;
            match first {
                0x80..=0xEF => {
                    running_status = Some(first);
                    let (msg, used) =
                        ChannelMessage::decode_with_status(first, &track_slice[cursor..], cursor)?;
                    cursor += used;
                    MidiEventKind::Channel(msg)
                }
                0xF0 | 0xF7 => {
                    // MIDI 1.0 / SMF spec: SysEx strictly clears running status.
                    running_status = None;
                    let (len_u32, len_vlq) = decode_vlq(&track_slice[cursor..])?;
                    cursor += len_vlq;
                    let len = usize::try_from(len_u32).map_err(|_| MidiError::LimitExceeded {
                        limit: "MAX_SYSEX_BYTES",
                        actual: usize::MAX,
                        max: MAX_SYSEX_BYTES,
                    })?;
                    if len > MAX_SYSEX_BYTES {
                        return Err(MidiError::LimitExceeded {
                            limit: "MAX_SYSEX_BYTES",
                            actual: len,
                            max: MAX_SYSEX_BYTES,
                        });
                    }
                    let rem = track_slice.len() - cursor;
                    if len > rem {
                        return Err(MidiError::UnexpectedEof {
                            context: "SysEx payload",
                        });
                    }
                    let payload = track_slice[cursor..cursor + len].to_vec();
                    cursor += len;
                    MidiEventKind::SysEx {
                        kind: if first == 0xF0 {
                            SysExKind::F0
                        } else {
                            SysExKind::F7
                        },
                        data: payload,
                    }
                }
                0xFF => {
                    // MIDI 1.0 / SMF spec: Meta events strictly clear running status.
                    running_status = None;
                    if cursor >= track_slice.len() {
                        return Err(MidiError::UnexpectedEof {
                            context: "Meta event type",
                        });
                    }
                    let meta_type = track_slice[cursor];
                    if meta_type >= 0x80 {
                        return Err(MidiError::InvalidDataByte {
                            byte: meta_type,
                            offset: cursor,
                        });
                    }
                    cursor += 1;
                    let (len_u32, len_vlq) = decode_vlq(&track_slice[cursor..])?;
                    cursor += len_vlq;
                    let len = usize::try_from(len_u32).map_err(|_| MidiError::LimitExceeded {
                        limit: "MAX_META_BYTES",
                        actual: usize::MAX,
                        max: MAX_META_BYTES,
                    })?;
                    if len > MAX_META_BYTES {
                        return Err(MidiError::LimitExceeded {
                            limit: "MAX_META_BYTES",
                            actual: len,
                            max: MAX_META_BYTES,
                        });
                    }
                    let rem = track_slice.len() - cursor;
                    if len > rem {
                        return Err(MidiError::UnexpectedEof {
                            context: "Meta event payload",
                        });
                    }
                    if meta_type == 0x2F {
                        if len != 0 {
                            return Err(MidiError::TrackLengthMismatch {
                                track_index: track_idx,
                                reason: format!("EndOfTrack must have length 0, got {len}"),
                            });
                        }
                        saw_end_of_track = true;
                    }
                    let payload = track_slice[cursor..cursor + len].to_vec();
                    cursor += len;
                    MidiEventKind::Meta {
                        meta_type,
                        data: payload,
                    }
                }
                other => {
                    return Err(MidiError::InvalidStatusByte {
                        status: other,
                        offset: cursor - 1,
                    });
                }
            }
        };

        *total_events += 1;
        events.push(MidiEvent { delta_ticks, kind });
    }

    if !saw_end_of_track {
        return Err(MidiError::TrackLengthMismatch {
            track_index: track_idx,
            reason: "MTrk ended without EndOfTrack (FF 2F 00)".to_string(),
        });
    }

    Ok(MidiTrack { events })
}

/// Encode a validated [`MidiFile`] into canonical Standard MIDI File bytes.
pub fn encode_smf(file: &MidiFile) -> Result<Vec<u8>, MidiError> {
    file.validate()?;
    let division_u16 = file.division.to_u16()?;
    let track_count_u16 = u16::try_from(file.tracks.len()).map_err(|_| MidiError::LimitExceeded {
        limit: "MAX_TRACKS",
        actual: file.tracks.len(),
        max: MAX_TRACKS,
    })?;

    let mut out = Vec::with_capacity(14 + file.tracks.len() * 16);
    out.extend_from_slice(MTHD_MAGIC);
    out.extend_from_slice(&MTHD_HEADER_LEN.to_be_bytes());
    out.extend_from_slice(&file.format.to_u16().to_be_bytes());
    out.extend_from_slice(&track_count_u16.to_be_bytes());
    out.extend_from_slice(&division_u16.to_be_bytes());

    let mut track_buf = Vec::new();
    for (track_idx, track) in file.tracks.iter().enumerate() {
        track_buf.clear();
        for ev in &track.events {
            encode_vlq_into(ev.delta_ticks, &mut track_buf)?;
            match &ev.kind {
                MidiEventKind::Channel(msg) => {
                    msg.encode_into(&mut track_buf)?;
                }
                MidiEventKind::SysEx { kind, data } => {
                    track_buf.push(match kind {
                        SysExKind::F0 => 0xF0,
                        SysExKind::F7 => 0xF7,
                    });
                    let len_u32 = u32::try_from(data.len()).map_err(|_| {
                        MidiError::LimitExceeded {
                            limit: "MAX_SYSEX_BYTES",
                            actual: data.len(),
                            max: MAX_SYSEX_BYTES,
                        }
                    })?;
                    encode_vlq_into(len_u32, &mut track_buf)?;
                    track_buf.extend_from_slice(data);
                }
                MidiEventKind::Meta { meta_type, data } => {
                    track_buf.push(0xFF);
                    track_buf.push(*meta_type);
                    let len_u32 = u32::try_from(data.len()).map_err(|_| {
                        MidiError::LimitExceeded {
                            limit: "MAX_META_BYTES",
                            actual: data.len(),
                            max: MAX_META_BYTES,
                        }
                    })?;
                    encode_vlq_into(len_u32, &mut track_buf)?;
                    track_buf.extend_from_slice(data);
                }
            }
            let projected = out
                .len()
                .checked_add(CHUNK_PREFIX_LEN)
                .and_then(|v| v.checked_add(track_buf.len()))
                .ok_or(MidiError::ArithmeticOverflow {
                    context: "SMF encoded byte size",
                })?;
            if projected > MAX_MIDI_BYTES {
                return Err(MidiError::LimitExceeded {
                    limit: "MAX_MIDI_BYTES",
                    actual: projected,
                    max: MAX_MIDI_BYTES,
                });
            }
        }
        let track_len_u32 = u32::try_from(track_buf.len()).map_err(|_| {
            MidiError::TrackLengthMismatch {
                track_index: track_idx,
                reason: "encoded track exceeded 32-bit chunk length".to_string(),
            }
        })?;
        out.extend_from_slice(MTRK_MAGIC);
        out.extend_from_slice(&track_len_u32.to_be_bytes());
        out.extend_from_slice(&track_buf);
    }

    if out.len() > MAX_MIDI_BYTES {
        return Err(MidiError::LimitExceeded {
            limit: "MAX_MIDI_BYTES",
            actual: out.len(),
            max: MAX_MIDI_BYTES,
        });
    }
    Ok(out)
}

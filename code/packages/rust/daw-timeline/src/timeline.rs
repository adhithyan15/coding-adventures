//! Multi-track non-destructive DAW arrangement timeline and zero-allocation
//! sample-accurate block scheduler (`DAW04`).

use crate::clip::{split_clip_bounds, ClipInstance, ClipSource, ClipSourceKind};
use crate::error::{
    validate_block_frames, TimelineError, MAX_CLIPS, MAX_TRACKS, MAX_TRACK_NAME_LEN,
};
use crate::transport::{Transport, TransportState, VibhagMarker};

/// Track domain kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Audio,
    Midi,
    Instrument,
    Automation,
}

impl TrackKind {
    #[inline]
    fn accepts(self, source: &ClipSourceKind) -> bool {
        matches!(
            (self, source),
            (Self::Audio, ClipSourceKind::Audio(_))
                | (Self::Midi | Self::Instrument, ClipSourceKind::Midi(_))
                | (Self::Automation, ClipSourceKind::Automation(_))
        )
    }
}

/// Per-track clip overlap policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementPolicy {
    /// Reject overlapping clip placements on the same track.
    NonOverlapping,
    /// Allow layered / overlapping clip placements on the same track.
    Layered,
}

/// Single arrangement track owning non-destructive [`ClipInstance`] placements.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: u64,
    pub name: String,
    pub kind: TrackKind,
    pub muted: bool,
    pub solo: bool,
    pub policy: PlacementPolicy,
    clips: Vec<ClipInstance>,
}

impl Track {
    /// Read-only view of clip placements on this track.
    #[inline]
    pub fn clips(&self) -> &[ClipInstance] {
        &self.clips
    }
}

/// Sample-accurate event payload emitted by [`Timeline::schedule_block`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScheduledEventKind {
    /// Piano-roll / MPE note onset.
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
        pitch_bend_cents: f64,
        timbre: f64,
        pressure: f64,
    },
    /// Piano-roll note release.
    NoteOff { channel: u8, note: u8 },
    /// Automation breakpoint control value.
    AutomationValue { value: f64 },
    /// Audio source playback slice.
    AudioSlice {
        source_id: u64,
        source_start_frame: u64,
        frame_count: u64,
        gain: f64,
    },
    /// Transport cycle/loop boundary wrap (`from_tick -> to_tick`).
    LoopWrap { from_tick: u64, to_tick: u64 },
    /// Indian *Tala* subdivision marker (*Sam* / *Tali* / *Khali*).
    TalaMarker {
        avartan: u64,
        matra: u8,
        vibhag: u8,
        marker: VibhagMarker,
    },
}

/// Sample-accurate event emitted into caller-supplied slice during block scheduling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScheduledEvent {
    /// Frame offset within `[0, block_frames)`.
    pub sample_offset: u32,
    /// Originating track ID (`0` for transport-level events like `LoopWrap` / `TalaMarker`).
    pub track_id: u64,
    /// Originating clip placement ID (`0` for transport-level events).
    pub clip_id: u64,
    /// Timeline tick at which this event fires.
    pub tick: u64,
    /// Event payload.
    pub kind: ScheduledEventKind,
}

/// Multi-track arrangement timeline and sample-accurate real-time scheduler.
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    pub transport: Transport,
    tracks: Vec<Track>,
    sources: Vec<ClipSource>,
    next_track_id: u64,
    next_source_id: u64,
    next_clip_id: u64,
    emit_tala_markers: bool,
}

impl Timeline {
    /// Construct an empty [`Timeline`] with validated transport defaults.
    pub fn new(ppqn: u16, sample_rate_hz: f64, initial_bpm: f64) -> Result<Self, TimelineError> {
        let transport = Transport::new(ppqn, sample_rate_hz, initial_bpm)?;
        Ok(Self {
            transport,
            tracks: Vec::new(),
            sources: Vec::new(),
            next_track_id: 1,
            next_source_id: 1,
            next_clip_id: 1,
            emit_tala_markers: false,
        })
    }

    /// Enable or disable emission of `TalaMarker` events on vibhag/Sam boundaries.
    pub fn set_emit_tala_markers(&mut self, enabled: bool) {
        self.emit_tala_markers = enabled;
    }

    /// Read-only slice of tracks.
    #[inline]
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// Read-only slice of immutable source clips.
    #[inline]
    pub fn sources(&self) -> &[ClipSource] {
        &self.sources
    }

    /// Total clip placements across all tracks.
    pub fn total_clips(&self) -> usize {
        self.tracks.iter().map(|t| t.clips.len()).sum()
    }

    /// Add a track (bounded by [`MAX_TRACKS`] and [`MAX_TRACK_NAME_LEN`]).
    pub fn add_track(
        &mut self,
        name: &str,
        kind: TrackKind,
        policy: PlacementPolicy,
    ) -> Result<u64, TimelineError> {
        if self.tracks.len() >= MAX_TRACKS {
            return Err(TimelineError::LimitExceeded {
                limit: "MAX_TRACKS",
                actual: self.tracks.len() + 1,
                max: MAX_TRACKS,
            });
        }
        if name.is_empty() || name.len() > MAX_TRACK_NAME_LEN {
            return Err(TimelineError::InvalidParameter {
                field: "name",
                reason: format!("track name byte length {} out of range 1..={MAX_TRACK_NAME_LEN}", name.len()),
            });
        }
        let id = self.next_track_id;
        self.next_track_id = self
            .next_track_id
            .checked_add(1)
            .ok_or(TimelineError::ArithmeticOverflow {
                context: "Timeline::add_track id",
            })?;
        self.tracks.push(Track {
            id,
            name: name.to_string(),
            kind,
            muted: false,
            solo: false,
            policy,
            clips: Vec::new(),
        });
        Ok(id)
    }

    /// Set track mute state.
    pub fn set_track_mute(&mut self, track_id: u64, muted: bool) -> Result<(), TimelineError> {
        let track = self
            .tracks
            .iter_mut()
            .find(|t| t.id == track_id)
            .ok_or(TimelineError::NotFound {
                entity: "track",
                id: track_id,
            })?;
        track.muted = muted;
        Ok(())
    }

    /// Set track solo state.
    pub fn set_track_solo(&mut self, track_id: u64, solo: bool) -> Result<(), TimelineError> {
        let track = self
            .tracks
            .iter_mut()
            .find(|t| t.id == track_id)
            .ok_or(TimelineError::NotFound {
                entity: "track",
                id: track_id,
            })?;
        track.solo = solo;
        Ok(())
    }

    /// Determine whether `track_id` is audible under DAW solo-in-place rules.
    pub fn is_track_audible(&self, track_id: u64) -> Result<bool, TimelineError> {
        let any_solo = self.tracks.iter().any(|t| t.solo);
        let track = self
            .tracks
            .iter()
            .find(|t| t.id == track_id)
            .ok_or(TimelineError::NotFound {
                entity: "track",
                id: track_id,
            })?;
        Ok(Self::track_audible_flag(track, any_solo))
    }

    #[inline]
    fn track_audible_flag(track: &Track, any_solo: bool) -> bool {
        if any_solo {
            track.solo && !track.muted
        } else {
            !track.muted
        }
    }

    /// Register an immutable source clip in the timeline pool (bounded by [`MAX_CLIPS`]).
    pub fn register_source(&mut self, kind: ClipSourceKind) -> Result<u64, TimelineError> {
        if self.sources.len() >= MAX_CLIPS {
            return Err(TimelineError::LimitExceeded {
                limit: "MAX_CLIPS",
                actual: self.sources.len() + 1,
                max: MAX_CLIPS,
            });
        }
        let validated_kind = match kind {
            ClipSourceKind::Midi(c) => ClipSourceKind::Midi(crate::clip::MidiClip::new(
                c.length_ticks(),
                c.events().to_vec(),
            )?),
            ClipSourceKind::Audio(c) => ClipSourceKind::Audio(crate::clip::AudioClip::new(
                c.length_ticks(),
                c.source_frames(),
                c.sample_rate_hz(),
                c.channels(),
            )?),
            ClipSourceKind::Automation(c) => {
                ClipSourceKind::Automation(crate::clip::AutomationClip::new(
                    c.length_ticks(),
                    c.points().to_vec(),
                )?)
            }
        };
        let id = self.next_source_id;
        self.next_source_id =
            self.next_source_id
                .checked_add(1)
                .ok_or(TimelineError::ArithmeticOverflow {
                    context: "Timeline::register_source id",
                })?;
        self.sources.push(ClipSource {
            id,
            kind: validated_kind,
        });
        Ok(id)
    }

    /// Look up an immutable source clip by ID.
    pub fn get_source(&self, source_id: u64) -> Option<&ClipSource> {
        self.sources.iter().find(|s| s.id == source_id)
    }

    /// Place a non-destructive clip instance onto `track_id` referencing `source_id`.
    pub fn place_clip(
        &mut self,
        track_id: u64,
        source_id: u64,
        timeline_start_tick: u64,
        timeline_duration_ticks: u64,
        source_offset_ticks: u64,
        gain: f64,
    ) -> Result<u64, TimelineError> {
        let total = self.total_clips();
        if total >= MAX_CLIPS {
            return Err(TimelineError::LimitExceeded {
                limit: "MAX_CLIPS",
                actual: total + 1,
                max: MAX_CLIPS,
            });
        }
        if timeline_duration_ticks == 0 {
            return Err(TimelineError::InvalidParameter {
                field: "timeline_duration_ticks",
                reason: "clip placement duration must be >= 1".to_string(),
            });
        }
        let new_end = timeline_start_tick
            .checked_add(timeline_duration_ticks)
            .ok_or(TimelineError::ArithmeticOverflow {
                context: "Timeline::place_clip end_tick",
            })?;
        let gain = ClipInstance::validate_gain(gain)?;

        let src = self
            .sources
            .iter()
            .find(|s| s.id == source_id)
            .ok_or(TimelineError::NotFound {
                entity: "source",
                id: source_id,
            })?;
        let src_len = src.kind.length_ticks();
        if source_offset_ticks >= src_len {
            return Err(TimelineError::InvalidParameter {
                field: "source_offset_ticks",
                reason: format!(
                    "source_offset_ticks {source_offset_ticks} must be < source length {src_len}"
                ),
            });
        }

        let track_idx = self
            .tracks
            .iter()
            .position(|t| t.id == track_id)
            .ok_or(TimelineError::NotFound {
                entity: "track",
                id: track_id,
            })?;
        if !self.tracks[track_idx].kind.accepts(&src.kind) {
            return Err(TimelineError::InvalidParameter {
                field: "source_id",
                reason: "source clip kind does not match track kind".to_string(),
            });
        }

        if self.tracks[track_idx].policy == PlacementPolicy::NonOverlapping {
            for existing in &self.tracks[track_idx].clips {
                let ex_end = existing.timeline_end_tick()?;
                if timeline_start_tick < ex_end && existing.timeline_start_tick < new_end {
                    return Err(TimelineError::Overlap {
                        context: "place_clip on NonOverlapping track",
                    });
                }
            }
        }

        let clip_id = self.next_clip_id;
        self.next_clip_id =
            self.next_clip_id
                .checked_add(1)
                .ok_or(TimelineError::ArithmeticOverflow {
                    context: "Timeline::place_clip id",
                })?;

        self.tracks[track_idx].clips.push(ClipInstance {
            clip_id,
            source_id,
            timeline_start_tick,
            timeline_duration_ticks,
            source_offset_ticks,
            loop_enabled: false,
            loop_start_tick: 0,
            loop_length_ticks: src_len,
            gain,
            muted: false,
        });
        Ok(clip_id)
    }

    /// Non-destructively split `clip_id` at `split_tick` into `(left_clip_id, right_clip_id)`.
    ///
    /// Never mutates the underlying [`ClipSource`]. Fails transactionally if
    /// `MAX_CLIPS` would be exceeded or `split_tick` is outside `(start, end)`.
    pub fn split_clip(
        &mut self,
        track_id: u64,
        clip_id: u64,
        split_tick: u64,
    ) -> Result<(u64, u64), TimelineError> {
        let total = self.total_clips();
        if total >= MAX_CLIPS {
            return Err(TimelineError::LimitExceeded {
                limit: "MAX_CLIPS",
                actual: total + 1,
                max: MAX_CLIPS,
            });
        }
        let track_idx = self
            .tracks
            .iter()
            .position(|t| t.id == track_id)
            .ok_or(TimelineError::NotFound {
                entity: "track",
                id: track_id,
            })?;
        let clip_idx = self.tracks[track_idx]
            .clips
            .iter()
            .position(|c| c.clip_id == clip_id)
            .ok_or(TimelineError::NotFound {
                entity: "clip",
                id: clip_id,
            })?;

        let orig = self.tracks[track_idx].clips[clip_idx];
        let src_len = self
            .get_source(orig.source_id)
            .ok_or(TimelineError::NotFound {
                entity: "source",
                id: orig.source_id,
            })?
            .kind
            .length_ticks();
        let (left_duration, raw_right_offset) = split_clip_bounds(
            orig.timeline_start_tick,
            orig.timeline_duration_ticks,
            orig.source_offset_ticks,
            split_tick,
        )?;
        let right_duration = orig.timeline_duration_ticks - left_duration;
        let right_offset = if orig.loop_enabled
            && orig.loop_length_ticks > 0
            && raw_right_offset >= orig.loop_start_tick
        {
            orig.loop_start_tick
                + ((raw_right_offset - orig.loop_start_tick) % orig.loop_length_ticks)
        } else {
            if !orig.loop_enabled && raw_right_offset >= src_len {
                return Err(TimelineError::InvalidParameter {
                    field: "split_tick",
                    reason: format!(
                        "non-looped split produces right source_offset_ticks {raw_right_offset} >= source length {src_len}"
                    ),
                });
            }
            raw_right_offset
        };

        let right_id = self.next_clip_id;
        self.next_clip_id =
            self.next_clip_id
                .checked_add(1)
                .ok_or(TimelineError::ArithmeticOverflow {
                    context: "Timeline::split_clip id",
                })?;

        self.tracks[track_idx].clips[clip_idx].timeline_duration_ticks = left_duration;
        self.tracks[track_idx].clips.insert(
            clip_idx + 1,
            ClipInstance {
                clip_id: right_id,
                source_id: orig.source_id,
                timeline_start_tick: split_tick,
                timeline_duration_ticks: right_duration,
                source_offset_ticks: right_offset,
                loop_enabled: orig.loop_enabled,
                loop_start_tick: orig.loop_start_tick,
                loop_length_ticks: orig.loop_length_ticks,
                gain: orig.gain,
                muted: orig.muted,
            },
        );
        Ok((clip_id, right_id))
    }

    /// Non-destructively trim `clip_id` to `[new_start_tick, new_start_tick + new_duration_ticks)`.
    pub fn trim_clip(
        &mut self,
        track_id: u64,
        clip_id: u64,
        new_start_tick: u64,
        new_duration_ticks: u64,
    ) -> Result<(), TimelineError> {
        if new_duration_ticks == 0 {
            return Err(TimelineError::InvalidParameter {
                field: "new_duration_ticks",
                reason: "trimmed clip duration must be >= 1".to_string(),
            });
        }
        let new_end = new_start_tick
            .checked_add(new_duration_ticks)
            .ok_or(TimelineError::ArithmeticOverflow {
                context: "Timeline::trim_clip end_tick",
            })?;

        let track_idx = self
            .tracks
            .iter()
            .position(|t| t.id == track_id)
            .ok_or(TimelineError::NotFound {
                entity: "track",
                id: track_id,
            })?;
        let clip_idx = self.tracks[track_idx]
            .clips
            .iter()
            .position(|c| c.clip_id == clip_id)
            .ok_or(TimelineError::NotFound {
                entity: "clip",
                id: clip_id,
            })?;

        let orig = self.tracks[track_idx].clips[clip_idx];
        let src_len = self
            .get_source(orig.source_id)
            .ok_or(TimelineError::NotFound {
                entity: "source",
                id: orig.source_id,
            })?
            .kind
            .length_ticks();

        let new_source_offset = if new_start_tick >= orig.timeline_start_tick {
            let delta = new_start_tick - orig.timeline_start_tick;
            let raw = orig
                .source_offset_ticks
                .checked_add(delta)
                .ok_or(TimelineError::ArithmeticOverflow {
                    context: "Timeline::trim_clip source_offset",
                })?;
            if orig.loop_enabled
                && orig.loop_length_ticks > 0
                && raw >= orig.loop_start_tick
            {
                orig.loop_start_tick + ((raw - orig.loop_start_tick) % orig.loop_length_ticks)
            } else if raw < src_len {
                raw
            } else {
                return Err(TimelineError::InvalidParameter {
                    field: "new_start_tick",
                    reason: "trim start advances past source clip length".to_string(),
                });
            }
        } else {
            let delta = orig.timeline_start_tick - new_start_tick;
            if delta > orig.source_offset_ticks {
                return Err(TimelineError::InvalidParameter {
                    field: "new_start_tick",
                    reason: "cannot trim start earlier than source offset 0".to_string(),
                });
            }
            orig.source_offset_ticks - delta
        };

        if self.tracks[track_idx].policy == PlacementPolicy::NonOverlapping {
            for (idx, existing) in self.tracks[track_idx].clips.iter().enumerate() {
                if idx == clip_idx {
                    continue;
                }
                let ex_end = existing.timeline_end_tick()?;
                if new_start_tick < ex_end && existing.timeline_start_tick < new_end {
                    return Err(TimelineError::Overlap {
                        context: "trim_clip on NonOverlapping track",
                    });
                }
            }
        }

        let clip = &mut self.tracks[track_idx].clips[clip_idx];
        clip.timeline_start_tick = new_start_tick;
        clip.timeline_duration_ticks = new_duration_ticks;
        clip.source_offset_ticks = new_source_offset;
        Ok(())
    }

    /// Non-destructively slip the content inside `clip_id` by `delta_ticks` without
    /// changing `timeline_start_tick` or `timeline_duration_ticks`.
    pub fn slip_clip(
        &mut self,
        track_id: u64,
        clip_id: u64,
        delta_ticks: i64,
    ) -> Result<(), TimelineError> {
        let track_idx = self
            .tracks
            .iter()
            .position(|t| t.id == track_id)
            .ok_or(TimelineError::NotFound {
                entity: "track",
                id: track_id,
            })?;
        let clip_idx = self.tracks[track_idx]
            .clips
            .iter()
            .position(|c| c.clip_id == clip_id)
            .ok_or(TimelineError::NotFound {
                entity: "clip",
                id: clip_id,
            })?;

        let orig = self.tracks[track_idx].clips[clip_idx];
        let src_len = self
            .get_source(orig.source_id)
            .ok_or(TimelineError::NotFound {
                entity: "source",
                id: orig.source_id,
            })?
            .kind
            .length_ticks();

        let shifted = i128::from(orig.source_offset_ticks) + i128::from(delta_ticks);
        if shifted < 0 {
            return Err(TimelineError::InvalidParameter {
                field: "delta_ticks",
                reason: "slip_clip would move source_offset_ticks below 0".to_string(),
            });
        }
        let new_offset = u64::try_from(shifted).map_err(|_| TimelineError::ArithmeticOverflow {
            context: "Timeline::slip_clip new_offset",
        })?;
        if new_offset >= src_len {
            return Err(TimelineError::InvalidParameter {
                field: "delta_ticks",
                reason: format!(
                    "slip_clip new source_offset_ticks {new_offset} must be < source length {src_len}"
                ),
            });
        }

        self.tracks[track_idx].clips[clip_idx].source_offset_ticks = new_offset;
        Ok(())
    }

    /// Enable or configure non-destructive clip-level looping inside `clip_id`'s source buffer.
    pub fn set_clip_loop(
        &mut self,
        track_id: u64,
        clip_id: u64,
        enabled: bool,
        loop_start_tick: u64,
        loop_length_ticks: u64,
    ) -> Result<(), TimelineError> {
        let track_idx = self
            .tracks
            .iter()
            .position(|t| t.id == track_id)
            .ok_or(TimelineError::NotFound {
                entity: "track",
                id: track_id,
            })?;
        let clip_idx = self.tracks[track_idx]
            .clips
            .iter()
            .position(|c| c.clip_id == clip_id)
            .ok_or(TimelineError::NotFound {
                entity: "clip",
                id: clip_id,
            })?;

        let source_id = self.tracks[track_idx].clips[clip_idx].source_id;
        let src_len = self
            .get_source(source_id)
            .ok_or(TimelineError::NotFound {
                entity: "source",
                id: source_id,
            })?
            .kind
            .length_ticks();

        if enabled {
            if loop_length_ticks == 0 {
                return Err(TimelineError::InvalidParameter {
                    field: "loop_length_ticks",
                    reason: "clip loop_length_ticks must be >= 1".to_string(),
                });
            }
            let loop_end = loop_start_tick.checked_add(loop_length_ticks).ok_or(
                TimelineError::ArithmeticOverflow {
                    context: "Timeline::set_clip_loop loop_end",
                },
            )?;
            if loop_end > src_len {
                return Err(TimelineError::InvalidParameter {
                    field: "loop_length_ticks",
                    reason: format!("clip loop end {loop_end} exceeds source length {src_len}"),
                });
            }
        }

        let clip = &mut self.tracks[track_idx].clips[clip_idx];
        clip.loop_enabled = enabled;
        clip.loop_start_tick = loop_start_tick;
        clip.loop_length_ticks = loop_length_ticks;
        Ok(())
    }

    /// Sample-accurate, **zero-heap-allocation**, transactional block scheduler.
    ///
    /// Emits events in `[0, block_frames)` into caller-supplied `out_events` across
    /// tempo-map transitions and transport loop wrap boundaries.
    ///
    /// If `block_frames` is invalid or `out_events` is too small, fails closed
    /// without mutating `self.transport`.
    pub fn schedule_block(
        &mut self,
        block_frames: usize,
        out_events: &mut [ScheduledEvent],
    ) -> Result<usize, TimelineError> {
        let frames = validate_block_frames(block_frames)?;
        if !matches!(
            self.transport.state(),
            TransportState::Playing | TransportState::Recording
        ) {
            return Ok(0);
        }

        let sr = self.transport.sample_rate_hz();
        let ppqn = f64::from(self.transport.ppqn());
        let loop_enabled = self.transport.loop_enabled();
        let loop_start = self.transport.loop_start_tick();
        let loop_end = self.transport.loop_end_tick();
        let loop_len = if loop_enabled {
            if loop_start >= loop_end {
                return Err(TimelineError::InvalidParameter {
                    field: "loop_end_tick",
                    reason: "loop_start_tick must be < loop_end_tick".to_string(),
                });
            }
            loop_end - loop_start
        } else {
            0
        };

        let mut cur_tick = self.transport.position_ticks();
        let mut cur_phase = self.transport.sub_tick_phase();
        let mut cur_samples = self.transport.position_samples();
        let mut written = 0usize;
        let mut epoch_start = 0usize;
        let any_solo = self.tracks.iter().any(|t| t.solo);
        let loop_end_opt = if loop_enabled { Some(loop_end) } else { None };

        for f in 0..frames {
            let sample_offset = f as u32;
            let remaining_frames = (frames - f) as u64;
            let mut skip_audio_at_tick: Option<u64> = None;

            if f == 0 && !(loop_enabled && cur_tick >= loop_end) {
                self.emit_audio_slices_at_tick(
                    sample_offset,
                    cur_tick,
                    remaining_frames,
                    loop_end_opt,
                    any_solo,
                    out_events,
                    &mut written,
                )?;
                skip_audio_at_tick = Some(cur_tick);
            }

            // Handle exact boundary loop wrap before advancing frame `f`.
            if loop_enabled && cur_tick >= loop_end {
                let overshoot = cur_tick - loop_end;
                let wrapped = loop_start + (overshoot % loop_len);
                self.emit_loop_wrap_note_offs(
                    sample_offset,
                    loop_end,
                    any_solo,
                    out_events,
                    &mut written,
                )?;
                Self::push_event(
                    out_events,
                    &mut written,
                    ScheduledEvent {
                        sample_offset,
                        track_id: 0,
                        clip_id: 0,
                        tick: loop_end,
                        kind: ScheduledEventKind::LoopWrap {
                            from_tick: loop_end,
                            to_tick: wrapped,
                        },
                    },
                )?;
                Self::sort_epoch(&mut out_events[epoch_start..written]);
                epoch_start = written;
                cur_tick = wrapped;
                self.emit_audio_slices_at_tick(
                    sample_offset,
                    cur_tick,
                    remaining_frames,
                    loop_end_opt,
                    any_solo,
                    out_events,
                    &mut written,
                )?;
                skip_audio_at_tick = Some(cur_tick);
            }

            let bpm = self.transport.tempo_map().tempo_at_tick(cur_tick);
            let ticks_per_frame = (bpm / 60.0) * ppqn / sr;
            let (step_ticks, next_phase) = Self::advance_frame_phase(cur_phase, ticks_per_frame)?;
            let lo_tick = Self::cursor_unemitted(cur_tick, cur_phase)?;

            if loop_enabled {
                let dist_to_end = loop_end - cur_tick;
                let crosses = step_ticks > dist_to_end
                    || (step_ticks == dist_to_end && next_phase > 0.0);

                if !crosses {
                    let next_tick = cur_tick.checked_add(step_ticks).ok_or(
                        TimelineError::ArithmeticOverflow {
                            context: "schedule_block next_tick",
                        },
                    )?;
                    let hi_tick = Self::cursor_unemitted(next_tick, next_phase)?;
                    if lo_tick < hi_tick {
                        self.emit_tick_range(
                            sample_offset,
                            lo_tick,
                            hi_tick,
                            remaining_frames,
                            loop_end_opt,
                            skip_audio_at_tick,
                            any_solo,
                            out_events,
                            &mut written,
                        )?;
                    }
                    cur_tick = next_tick;
                    cur_phase = next_phase;
                } else {
                    if lo_tick < loop_end {
                        self.emit_tick_range(
                            sample_offset,
                            lo_tick,
                            loop_end,
                            remaining_frames,
                            loop_end_opt,
                            skip_audio_at_tick,
                            any_solo,
                            out_events,
                            &mut written,
                        )?;
                    }

                    let overshoot_ticks = step_ticks - dist_to_end;
                    let full_wraps = overshoot_ticks / loop_len;
                    let rem_in_loop = overshoot_ticks % loop_len;

                    self.emit_loop_wrap_note_offs(
                        sample_offset,
                        loop_end,
                        any_solo,
                        out_events,
                        &mut written,
                    )?;
                    Self::push_event(
                        out_events,
                        &mut written,
                        ScheduledEvent {
                            sample_offset,
                            track_id: 0,
                            clip_id: 0,
                            tick: loop_end,
                            kind: ScheduledEventKind::LoopWrap {
                                from_tick: loop_end,
                                to_tick: loop_start,
                            },
                        },
                    )?;
                    Self::sort_epoch(&mut out_events[epoch_start..written]);
                    epoch_start = written;

                    for _ in 0..full_wraps {
                        self.emit_audio_slices_at_tick(
                            sample_offset,
                            loop_start,
                            remaining_frames,
                            loop_end_opt,
                            any_solo,
                            out_events,
                            &mut written,
                        )?;
                        self.emit_tick_range(
                            sample_offset,
                            loop_start,
                            loop_end,
                            remaining_frames,
                            loop_end_opt,
                            Some(loop_start),
                            any_solo,
                            out_events,
                            &mut written,
                        )?;
                        self.emit_loop_wrap_note_offs(
                            sample_offset,
                            loop_end,
                            any_solo,
                            out_events,
                            &mut written,
                        )?;
                        Self::push_event(
                            out_events,
                            &mut written,
                            ScheduledEvent {
                                sample_offset,
                                track_id: 0,
                                clip_id: 0,
                                tick: loop_end,
                                kind: ScheduledEventKind::LoopWrap {
                                    from_tick: loop_end,
                                    to_tick: loop_start,
                                },
                            },
                        )?;
                        Self::sort_epoch(&mut out_events[epoch_start..written]);
                        epoch_start = written;
                    }

                    let tail_tick = loop_start + rem_in_loop;
                    let tail_hi = Self::cursor_unemitted(tail_tick, next_phase)?;
                    self.emit_audio_slices_at_tick(
                        sample_offset,
                        loop_start,
                        remaining_frames,
                        loop_end_opt,
                        any_solo,
                        out_events,
                        &mut written,
                    )?;
                    if loop_start < tail_hi {
                        self.emit_tick_range(
                            sample_offset,
                            loop_start,
                            tail_hi,
                            remaining_frames,
                            loop_end_opt,
                            Some(loop_start),
                            any_solo,
                            out_events,
                            &mut written,
                        )?;
                    }
                    cur_tick = tail_tick;
                    cur_phase = next_phase;
                }
            } else {
                let next_tick = cur_tick.checked_add(step_ticks).ok_or(
                    TimelineError::ArithmeticOverflow {
                        context: "schedule_block next_tick",
                    },
                )?;
                let hi_tick = Self::cursor_unemitted(next_tick, next_phase)?;
                if lo_tick < hi_tick {
                    self.emit_tick_range(
                        sample_offset,
                        lo_tick,
                        hi_tick,
                        remaining_frames,
                        None,
                        skip_audio_at_tick,
                        any_solo,
                        out_events,
                        &mut written,
                    )?;
                }
                cur_tick = next_tick;
                cur_phase = next_phase;
            }

            cur_samples =
                cur_samples
                    .checked_add(1)
                    .ok_or(TimelineError::ArithmeticOverflow {
                        context: "Timeline::schedule_block samples",
                    })?;
        }

        Self::sort_epoch(&mut out_events[epoch_start..written]);

        // Commit transport state ONLY after all events fit and succeeded.
        self.transport.commit_cursor(cur_tick, cur_phase, cur_samples);
        Ok(written)
    }

    /// Convenience alias for [`Self::schedule_block`].
    #[inline]
    pub fn advance_block(
        &mut self,
        block_frames: usize,
        out_events: &mut [ScheduledEvent],
    ) -> Result<usize, TimelineError> {
        self.schedule_block(block_frames, out_events)
    }

    #[inline]
    fn cursor_unemitted(tick: u64, phase: f64) -> Result<u64, TimelineError> {
        if phase == 0.0 {
            Ok(tick)
        } else {
            tick.checked_add(1).ok_or(TimelineError::ArithmeticOverflow {
                context: "schedule_block cursor_unemitted",
            })
        }
    }

    #[inline]
    fn advance_frame_phase(cur_phase: f64, ticks_per_frame: f64) -> Result<(u64, f64), TimelineError> {
        let total = cur_phase + ticks_per_frame;
        let whole_f = total.floor();
        if !whole_f.is_finite() || !(0.0..18_446_744_073_709_551_616.0).contains(&whole_f) {
            return Err(TimelineError::ArithmeticOverflow {
                context: "schedule_block advance_frame_phase",
            });
        }
        let mut step_ticks = whole_f as u64;
        let mut next_phase = total - whole_f;
        if next_phase < 1.0e-12 {
            next_phase = 0.0;
        } else if 1.0 - next_phase < 1.0e-12 {
            step_ticks = step_ticks.checked_add(1).ok_or(TimelineError::ArithmeticOverflow {
                context: "schedule_block snap step_ticks",
            })?;
            next_phase = 0.0;
        }
        Ok((step_ticks, next_phase))
    }

    #[inline]
    fn kind_priority(kind: &ScheduledEventKind) -> u8 {
        match kind {
            ScheduledEventKind::NoteOff { .. } => 0,
            ScheduledEventKind::TalaMarker { .. } => 1,
            ScheduledEventKind::AutomationValue { .. } => 2,
            ScheduledEventKind::AudioSlice { .. } => 3,
            ScheduledEventKind::NoteOn { .. } => 4,
            ScheduledEventKind::LoopWrap { .. } => 5,
        }
    }

    #[inline]
    fn sort_epoch(events: &mut [ScheduledEvent]) {
        // In-place unstable sort allocates ZERO heap memory.
        events.sort_unstable_by_key(|e| (e.sample_offset, e.tick, Self::kind_priority(&e.kind)));
    }

    #[inline]
    fn push_event(
        out_events: &mut [ScheduledEvent],
        written: &mut usize,
        ev: ScheduledEvent,
    ) -> Result<(), TimelineError> {
        if *written >= out_events.len() {
            return Err(TimelineError::BufferTooSmall {
                required: *written + 1,
                capacity: out_events.len(),
            });
        }
        out_events[*written] = ev;
        *written += 1;
        Ok(())
    }

    fn emit_loop_wrap_note_offs(
        &self,
        sample_offset: u32,
        loop_end: u64,
        any_solo: bool,
        out_events: &mut [ScheduledEvent],
        written: &mut usize,
    ) -> Result<(), TimelineError> {
        for track in &self.tracks {
            if !Self::track_audible_flag(track, any_solo) {
                continue;
            }
            for clip in &track.clips {
                if clip.muted {
                    continue;
                }
                let clip_end = clip.timeline_end_tick()?;
                if loop_end <= clip.timeline_start_tick || loop_end > clip_end {
                    continue;
                }
                let Some(src) = self.get_source(clip.source_id) else {
                    continue;
                };
                if let ClipSourceKind::Midi(midi) = &src.kind {
                    let src_len = midi.length_ticks();
                    if !clip.loop_enabled {
                        let clip_src_start = clip.source_offset_ticks;
                        for ev in midi.events() {
                            if ev.start_tick < clip_src_start {
                                continue;
                            }
                            let tl_on = clip
                                .timeline_start_tick
                                .saturating_add(ev.start_tick - clip_src_start);
                            if tl_on >= loop_end || tl_on >= clip_end {
                                continue;
                            }
                            let ev_end = ev.end_tick()?;
                            let tl_off = clip_end.min(
                                clip.timeline_start_tick
                                    .saturating_add(ev_end - clip_src_start),
                            );
                            if tl_off >= loop_end {
                                Self::push_event(
                                    out_events,
                                    written,
                                    ScheduledEvent {
                                        sample_offset,
                                        track_id: track.id,
                                        clip_id: clip.clip_id,
                                        tick: loop_end,
                                        kind: ScheduledEventKind::NoteOff {
                                            channel: ev.channel,
                                            note: ev.note,
                                        },
                                    },
                                )?;
                            }
                        }
                    } else if let Some(prev_src) =
                        clip.map_timeline_tick_to_source(loop_end - 1, src_len)?
                    {
                        for ev in midi.events() {
                            if ev.start_tick <= prev_src && ev.end_tick()? > prev_src {
                                Self::push_event(
                                    out_events,
                                    written,
                                    ScheduledEvent {
                                        sample_offset,
                                        track_id: track.id,
                                        clip_id: clip.clip_id,
                                        tick: loop_end,
                                        kind: ScheduledEventKind::NoteOff {
                                            channel: ev.channel,
                                            note: ev.note,
                                        },
                                    },
                                )?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_audio_slices_at_tick(
        &self,
        sample_offset: u32,
        tick: u64,
        remaining_frames: u64,
        transport_loop_end: Option<u64>,
        any_solo: bool,
        out_events: &mut [ScheduledEvent],
        written: &mut usize,
    ) -> Result<(), TimelineError> {
        let sr = self.transport.sample_rate_hz();
        let ppqn = f64::from(self.transport.ppqn());
        let bpm = self.transport.tempo_map().tempo_at_tick(tick);
        for track in &self.tracks {
            if track.kind != TrackKind::Audio || !Self::track_audible_flag(track, any_solo) {
                continue;
            }
            for clip in &track.clips {
                if clip.muted {
                    continue;
                }
                let clip_end = clip.timeline_end_tick()?;
                if tick < clip.timeline_start_tick || tick >= clip_end {
                    continue;
                }
                if let Some(src) = self.get_source(clip.source_id) {
                    if let ClipSourceKind::Audio(audio) = &src.kind {
                        if let Some(src_tick) =
                            clip.map_timeline_tick_to_source(tick, audio.length_ticks())?
                        {
                            let frame_num = u128::from(src_tick) * u128::from(audio.source_frames());
                            let start_frame = u64::try_from(frame_num / u128::from(audio.length_ticks()))
                                .map_err(|_| TimelineError::ArithmeticOverflow {
                                    context: "emit_audio_slices source_start_frame",
                                })?;
                            let avail = audio.source_frames().saturating_sub(start_frame);

                            let mut until_tick = clip_end;
                            if let Some(t_loop_end) = transport_loop_end {
                                if t_loop_end > tick {
                                    until_tick = until_tick.min(t_loop_end);
                                }
                            }
                            if clip.loop_enabled && clip.loop_length_ticks > 0 {
                                let clip_loop_end = clip.loop_start_tick + clip.loop_length_ticks;
                                if src_tick < clip_loop_end {
                                    let ticks_to_clip_loop = clip_loop_end - src_tick;
                                    until_tick = until_tick.min(tick.saturating_add(ticks_to_clip_loop));
                                }
                            }
                            let delta_ticks = until_tick.saturating_sub(tick);
                            let frames_to_boundary = if delta_ticks == 0 {
                                0
                            } else {
                                let f_est = ((delta_ticks as f64) * 60.0 * sr / (ppqn * bpm)).round();
                                (f_est.max(1.0).min(u64::MAX as f64)) as u64
                            };
                            let slice_frames = remaining_frames.min(avail).min(frames_to_boundary);
                            if slice_frames > 0 {
                                Self::push_event(
                                    out_events,
                                    written,
                                    ScheduledEvent {
                                        sample_offset,
                                        track_id: track.id,
                                        clip_id: clip.clip_id,
                                        tick,
                                        kind: ScheduledEventKind::AudioSlice {
                                            source_id: src.id,
                                            source_start_frame: start_frame,
                                            frame_count: slice_frames,
                                            gain: clip.gain,
                                        },
                                    },
                                )?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_tick_range(
        &self,
        sample_offset: u32,
        lo_tick: u64,
        hi_tick: u64,
        remaining_frames: u64,
        transport_loop_end: Option<u64>,
        skip_audio_at_tick: Option<u64>,
        any_solo: bool,
        out_events: &mut [ScheduledEvent],
        written: &mut usize,
    ) -> Result<(), TimelineError> {
        if self.emit_tala_markers {
            let matra_ticks = self.transport.tala().matra_ticks();
            let first_matra_boundary = if lo_tick.is_multiple_of(matra_ticks) {
                Some(lo_tick)
            } else {
                lo_tick.checked_add(matra_ticks - (lo_tick % matra_ticks))
            };
            if let Some(mut m_tick) = first_matra_boundary {
                while m_tick < hi_tick {
                    let pos = self.transport.tala().position_at_tick(m_tick)?;
                    if pos.is_sam || pos.is_vibhag_start {
                        Self::push_event(
                            out_events,
                            written,
                            ScheduledEvent {
                                sample_offset,
                                track_id: 0,
                                clip_id: 0,
                                tick: m_tick,
                                kind: ScheduledEventKind::TalaMarker {
                                    avartan: pos.avartan,
                                    matra: pos.matra,
                                    vibhag: pos.vibhag,
                                    marker: pos.marker,
                                },
                            },
                        )?;
                    }
                    let Some(next) = m_tick.checked_add(matra_ticks) else {
                        break;
                    };
                    m_tick = next;
                }
            }
        }

        for track in &self.tracks {
            if !Self::track_audible_flag(track, any_solo) {
                continue;
            }
            for clip in &track.clips {
                if clip.muted {
                    continue;
                }
                let clip_end = clip.timeline_end_tick()?;
                if hi_tick <= clip.timeline_start_tick || lo_tick > clip_end {
                    continue;
                }
                let overlap_lo = lo_tick.max(clip.timeline_start_tick);
                let overlap_hi_excl_end = hi_tick.min(clip_end);
                let Some(src) = self.get_source(clip.source_id) else {
                    continue;
                };

                match &src.kind {
                    ClipSourceKind::Midi(midi) => {
                        let src_len = midi.length_ticks();
                        if !clip.loop_enabled {
                            let clip_src_start = clip.source_offset_ticks;
                            for ev in midi.events() {
                                if ev.start_tick < clip_src_start {
                                    continue;
                                }
                                let tl_on = clip
                                    .timeline_start_tick
                                    .saturating_add(ev.start_tick - clip_src_start);
                                if tl_on >= clip_end {
                                    continue;
                                }
                                if tl_on >= overlap_lo && tl_on < overlap_hi_excl_end {
                                    Self::push_event(
                                        out_events,
                                        written,
                                        ScheduledEvent {
                                            sample_offset,
                                            track_id: track.id,
                                            clip_id: clip.clip_id,
                                            tick: tl_on,
                                            kind: ScheduledEventKind::NoteOn {
                                                channel: ev.channel,
                                                note: ev.note,
                                                velocity: ev.velocity,
                                                pitch_bend_cents: ev.pitch_bend_cents,
                                                timbre: ev.timbre,
                                                pressure: ev.pressure,
                                            },
                                        },
                                    )?;
                                }
                                let ev_end = ev.end_tick()?;
                                let tl_off = clip_end.min(
                                    clip.timeline_start_tick
                                        .saturating_add(ev_end - clip_src_start),
                                );
                                if tl_off >= lo_tick && tl_off < hi_tick && tl_off <= clip_end {
                                    Self::push_event(
                                        out_events,
                                        written,
                                        ScheduledEvent {
                                            sample_offset,
                                            track_id: track.id,
                                            clip_id: clip.clip_id,
                                            tick: tl_off,
                                            kind: ScheduledEventKind::NoteOff {
                                                channel: ev.channel,
                                                note: ev.note,
                                            },
                                        },
                                    )?;
                                }
                            }
                        } else {
                            // Looped MIDI clip: handle [overlap_lo, overlap_hi_excl_end) and exact clip_end.
                            for tl_tick in overlap_lo..overlap_hi_excl_end {
                                let rel = tl_tick - clip.timeline_start_tick;
                                let raw_src = clip.source_offset_ticks.checked_add(rel).ok_or(
                                    TimelineError::ArithmeticOverflow {
                                        context: "emit_tick_range looped midi raw_src",
                                    },
                                )?;
                                let wrapped_now = clip.loop_length_ticks > 0
                                    && raw_src > clip.loop_start_tick
                                    && (raw_src - clip.loop_start_tick)
                                        .is_multiple_of(clip.loop_length_ticks);
                                if wrapped_now {
                                    let clip_loop_end = clip
                                        .loop_start_tick
                                        .checked_add(clip.loop_length_ticks)
                                        .ok_or(TimelineError::ArithmeticOverflow {
                                            context: "emit_tick_range clip_loop_end",
                                        })?;
                                    for ev in midi.events() {
                                        if ev.start_tick < clip_loop_end
                                            && ev.end_tick()? >= clip_loop_end
                                            && ev.start_tick >= clip.loop_start_tick
                                        {
                                            Self::push_event(
                                                out_events,
                                                written,
                                                ScheduledEvent {
                                                    sample_offset,
                                                    track_id: track.id,
                                                    clip_id: clip.clip_id,
                                                    tick: tl_tick,
                                                    kind: ScheduledEventKind::NoteOff {
                                                        channel: ev.channel,
                                                        note: ev.note,
                                                    },
                                                },
                                            )?;
                                        }
                                    }
                                }
                                if let Some(src_tick) =
                                    clip.map_timeline_tick_to_source(tl_tick, src_len)?
                                {
                                    for ev in midi.events() {
                                        if ev.start_tick == src_tick {
                                            Self::push_event(
                                                out_events,
                                                written,
                                                ScheduledEvent {
                                                    sample_offset,
                                                    track_id: track.id,
                                                    clip_id: clip.clip_id,
                                                    tick: tl_tick,
                                                    kind: ScheduledEventKind::NoteOn {
                                                        channel: ev.channel,
                                                        note: ev.note,
                                                        velocity: ev.velocity,
                                                        pitch_bend_cents: ev.pitch_bend_cents,
                                                        timbre: ev.timbre,
                                                        pressure: ev.pressure,
                                                    },
                                                },
                                            )?;
                                        }
                                        if !wrapped_now && ev.end_tick()? == src_tick {
                                            Self::push_event(
                                                out_events,
                                                written,
                                                ScheduledEvent {
                                                    sample_offset,
                                                    track_id: track.id,
                                                    clip_id: clip.clip_id,
                                                    tick: tl_tick,
                                                    kind: ScheduledEventKind::NoteOff {
                                                        channel: ev.channel,
                                                        note: ev.note,
                                                    },
                                                },
                                            )?;
                                        }
                                    }
                                }
                            }
                            if lo_tick <= clip_end && clip_end < hi_tick {
                                if let Some(last_src) =
                                    clip.map_timeline_tick_to_source(clip_end - 1, src_len)?
                                {
                                    for ev in midi.events() {
                                        if ev.start_tick <= last_src && ev.end_tick()? > last_src {
                                            Self::push_event(
                                                out_events,
                                                written,
                                                ScheduledEvent {
                                                    sample_offset,
                                                    track_id: track.id,
                                                    clip_id: clip.clip_id,
                                                    tick: clip_end,
                                                    kind: ScheduledEventKind::NoteOff {
                                                        channel: ev.channel,
                                                        note: ev.note,
                                                    },
                                                },
                                            )?;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    ClipSourceKind::Automation(auto) => {
                        if overlap_lo >= overlap_hi_excl_end {
                            continue;
                        }
                        let src_len = auto.length_ticks();
                        if !clip.loop_enabled {
                            let clip_src_start = clip.source_offset_ticks;
                            let span_rel_lo = overlap_lo - clip.timeline_start_tick;
                            let span_rel_hi = overlap_hi_excl_end - clip.timeline_start_tick;
                            let src_lo = clip_src_start.saturating_add(span_rel_lo);
                            let src_hi = clip_src_start.saturating_add(span_rel_hi).min(src_len);
                            for pt in auto.points() {
                                if pt.tick >= src_lo && pt.tick < src_hi {
                                    let tl_tick = clip
                                        .timeline_start_tick
                                        .saturating_add(pt.tick - clip_src_start);
                                    Self::push_event(
                                        out_events,
                                        written,
                                        ScheduledEvent {
                                            sample_offset,
                                            track_id: track.id,
                                            clip_id: clip.clip_id,
                                            tick: tl_tick,
                                            kind: ScheduledEventKind::AutomationValue {
                                                value: pt.value,
                                            },
                                        },
                                    )?;
                                }
                            }
                        } else {
                            for tl_tick in overlap_lo..overlap_hi_excl_end {
                                if let Some(src_tick) =
                                    clip.map_timeline_tick_to_source(tl_tick, src_len)?
                                {
                                    if let Ok(idx) =
                                        auto.points().binary_search_by_key(&src_tick, |p| p.tick)
                                    {
                                        Self::push_event(
                                            out_events,
                                            written,
                                            ScheduledEvent {
                                                sample_offset,
                                                track_id: track.id,
                                                clip_id: clip.clip_id,
                                                tick: tl_tick,
                                                kind: ScheduledEventKind::AutomationValue {
                                                    value: auto.points()[idx].value,
                                                },
                                            },
                                        )?;
                                    }
                                }
                            }
                        }
                    }
                    ClipSourceKind::Audio(_audio) => {
                        if overlap_lo >= overlap_hi_excl_end {
                            continue;
                        }
                        if overlap_lo == clip.timeline_start_tick
                            && skip_audio_at_tick != Some(overlap_lo)
                        {
                            self.emit_audio_slices_at_tick(
                                sample_offset,
                                overlap_lo,
                                remaining_frames,
                                transport_loop_end,
                                any_solo,
                                out_events,
                                written,
                            )?;
                        } else if clip.loop_enabled && clip.loop_length_ticks > 0 {
                            for tl_tick in overlap_lo..overlap_hi_excl_end {
                                if Some(tl_tick) == skip_audio_at_tick
                                    || tl_tick == clip.timeline_start_tick
                                {
                                    continue;
                                }
                                let rel = tl_tick - clip.timeline_start_tick;
                                let raw_src = clip.source_offset_ticks.checked_add(rel).ok_or(
                                    TimelineError::ArithmeticOverflow {
                                        context: "emit_tick_range looped audio raw_src",
                                    },
                                )?;
                                if raw_src > clip.loop_start_tick
                                    && (raw_src - clip.loop_start_tick)
                                        .is_multiple_of(clip.loop_length_ticks)
                                {
                                    self.emit_audio_slices_at_tick(
                                        sample_offset,
                                        tl_tick,
                                        remaining_frames,
                                        transport_loop_end,
                                        any_solo,
                                        out_events,
                                        written,
                                    )?;
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

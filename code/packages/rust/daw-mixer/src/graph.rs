//! Acyclic aux/submix bus routing graph (`StudioMixer`, `DAW02`).
//!
//! ```text
//!   Strip 0..S-1 ──► [target_bus + pre/post AuxSends]
//!                          │
//!                          ▼
//!   Bus k (topo order) ──► [pre-fader sends] ─► [gain/mute/pan/limiter] ─┬─► parent_bus
//!                                                                        └─► [post-fader sends]
//!                          │
//!                          ▼
//!   Bus 0 (Master) ──► out_master (written atomically after full pass succeeds)
//! ```
//!
//! Every routing change (`set_bus_parent`, `add_bus_send`) runs iterative Kahn's
//! topological sort (**CWE-674 / CWE-835**) on a candidate edge list before
//! committing state, rejecting any self-loop or multi-hop cycle fail-closed.

use std::collections::VecDeque;
use std::f64::consts::FRAC_PI_2;

use crate::block::AudioBlock;
use crate::error::{
    checked_sample_count, db_to_linear, flush_denormal_unchecked, validate_finite,
    validate_gain_linear, validate_pan, validate_sample_rate, MixerError, MAX_BUSES, MAX_SENDS,
    MAX_STRIPS,
};
use crate::limiter::{SafetyLimiter, SafetyLimiterConfig};
use crate::strip::{channel_pan_gain, AuxSend, ChannelStrip, SoloMode};

/// Routing and processing bus inside [`StudioMixer`].
#[derive(Debug, Clone, PartialEq)]
pub struct Bus {
    gain_linear: f64,
    mute: bool,
    polarity_invert: bool,
    pan: f64,
    parent_bus: Option<usize>,
    sends: Vec<AuxSend>,
    limiter: Option<SafetyLimiter>,
}

impl Default for Bus {
    fn default() -> Self {
        Self {
            gain_linear: 1.0,
            mute: false,
            polarity_invert: false,
            pan: 0.0,
            parent_bus: None,
            sends: Vec::new(),
            limiter: None,
        }
    }
}

impl Bus {
    /// Current linear bus fader gain.
    #[inline]
    pub fn gain_linear(&self) -> f64 {
        self.gain_linear
    }

    /// Whether this bus is muted.
    #[inline]
    pub fn is_muted(&self) -> bool {
        self.mute
    }

    /// Whether bus polarity is inverted.
    #[inline]
    pub fn is_polarity_inverted(&self) -> bool {
        self.polarity_invert
    }

    /// Current bus pan in `[-1.0, 1.0]`.
    #[inline]
    pub fn pan(&self) -> f64 {
        self.pan
    }

    /// Optional parent bus index (`None` for root / Master output buses).
    #[inline]
    pub fn parent_bus(&self) -> Option<usize> {
        self.parent_bus
    }

    /// Configured bus-to-bus aux sends.
    #[inline]
    pub fn sends(&self) -> &[AuxSend] {
        &self.sends
    }

    /// Optional safety limiter attached to this bus.
    #[inline]
    pub fn limiter(&self) -> Option<&SafetyLimiter> {
        self.limiter.as_ref()
    }
}

/// Studio mixer combining [`ChannelStrip`]s, acyclic [`Bus`] routing, and master limiting.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioMixer {
    channels: usize,
    frames: usize,
    sample_rate_hz: f64,
    buses: Vec<Bus>,
    strips: Vec<ChannelStrip>,
    topo_order: Vec<usize>,
}

impl StudioMixer {
    /// Construct a [`StudioMixer`] with `bus_count` (`1..=MAX_BUSES`) buses.
    ///
    /// Bus `0` is the Master root bus (`parent_bus: None`). Additional buses
    /// (`1..bus_count`) default to `parent_bus: Some(0)`.
    pub fn new(
        channels: usize,
        frames: usize,
        sample_rate_hz: f64,
        bus_count: usize,
    ) -> Result<Self, MixerError> {
        let _ = checked_sample_count(channels, frames)?;
        let sr = validate_sample_rate(sample_rate_hz)?;
        if bus_count == 0 {
            return Err(MixerError::OutOfRange {
                field: "bus_count",
                detail: "bus_count must be >= 1".to_string(),
            });
        }
        if bus_count > MAX_BUSES {
            return Err(MixerError::LimitExceeded {
                limit: "MAX_BUSES",
                actual: bus_count,
                max: MAX_BUSES,
            });
        }

        let mut buses = Vec::with_capacity(bus_count);
        for i in 0..bus_count {
            let parent_bus = if i == 0 { None } else { Some(0) };
            buses.push(Bus {
                parent_bus,
                ..Bus::default()
            });
        }
        let topo_order = Self::kahn_toposort(&buses).ok_or(MixerError::CycleDetected {
            source: 0,
            target: 0,
        })?;

        Ok(Self {
            channels,
            frames,
            sample_rate_hz: sr,
            buses,
            strips: Vec::new(),
            topo_order,
        })
    }

    /// Block channel count.
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Block frame count.
    #[inline]
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Configured buses (`0..bus_count`).
    #[inline]
    pub fn buses(&self) -> &[Bus] {
        &self.buses
    }

    /// Configured channel strips (`0..strip_count`).
    #[inline]
    pub fn strips(&self) -> &[ChannelStrip] {
        &self.strips
    }

    /// Current valid iterative Kahn topological evaluation order of bus indices.
    #[inline]
    pub fn topo_order(&self) -> &[usize] {
        &self.topo_order
    }

    /// Total number of aux sends across all strips and buses (`<= MAX_SENDS`).
    pub fn total_sends(&self) -> usize {
        let strip_sends = self
            .strips
            .iter()
            .fold(0usize, |acc, s| acc.saturating_add(s.sends().len()));
        let bus_sends = self
            .buses
            .iter()
            .fold(0usize, |acc, b| acc.saturating_add(b.sends.len()));
        strip_sends.saturating_add(bus_sends)
    }

    /// Add a [`ChannelStrip`] after validating strip/bus/send bounds.
    pub fn add_strip(&mut self, strip: ChannelStrip) -> Result<usize, MixerError> {
        if self.strips.len() >= MAX_STRIPS {
            return Err(MixerError::LimitExceeded {
                limit: "MAX_STRIPS",
                actual: self.strips.len() + 1,
                max: MAX_STRIPS,
            });
        }
        self.validate_bus_index(strip.target_bus())?;
        for send in strip.sends() {
            self.validate_bus_index(send.bus_index)?;
        }
        let new_total_sends = self
            .total_sends()
            .checked_add(strip.sends().len())
            .ok_or(MixerError::CheckedOverflow {
                context: "total_sends",
            })?;
        if new_total_sends > MAX_SENDS {
            return Err(MixerError::LimitExceeded {
                limit: "MAX_SENDS",
                actual: new_total_sends,
                max: MAX_SENDS,
            });
        }

        let idx = self.strips.len();
        self.strips.push(strip);
        Ok(idx)
    }

    /// Read-only access to a strip by index.
    pub fn strip(&self, strip_idx: usize) -> Result<&ChannelStrip, MixerError> {
        self.strips
            .get(strip_idx)
            .ok_or_else(|| MixerError::OutOfRange {
                field: "strip_idx",
                detail: format!("strip {strip_idx} >= {}", self.strips.len()),
            })
    }

    /// Set linear fader gain on strip `strip_idx`.
    pub fn set_strip_gain_linear(
        &mut self,
        strip_idx: usize,
        gain: f64,
    ) -> Result<(), MixerError> {
        self.validate_strip_index(strip_idx)?;
        self.strips[strip_idx].set_gain_linear(gain)
    }

    /// Set dBFS fader gain on strip `strip_idx`.
    pub fn set_strip_gain_db(&mut self, strip_idx: usize, db: f64) -> Result<(), MixerError> {
        self.validate_strip_index(strip_idx)?;
        self.strips[strip_idx].set_gain_db(db)
    }

    /// Set mute flag on strip `strip_idx`.
    pub fn set_strip_mute(&mut self, strip_idx: usize, mute: bool) -> Result<(), MixerError> {
        self.validate_strip_index(strip_idx)?;
        self.strips[strip_idx].set_mute(mute);
        Ok(())
    }

    /// Set polarity inversion on strip `strip_idx`.
    pub fn set_strip_polarity_invert(
        &mut self,
        strip_idx: usize,
        invert: bool,
    ) -> Result<(), MixerError> {
        self.validate_strip_index(strip_idx)?;
        self.strips[strip_idx].set_polarity_invert(invert);
        Ok(())
    }

    /// Set constant-power pan on strip `strip_idx`.
    pub fn set_strip_pan(&mut self, strip_idx: usize, pan: f64) -> Result<(), MixerError> {
        self.validate_strip_index(strip_idx)?;
        self.strips[strip_idx].set_pan(pan)
    }

    /// Retarget strip `strip_idx` to `target_bus`, validating against `bus_count`.
    pub fn set_strip_target_bus(
        &mut self,
        strip_idx: usize,
        target_bus: usize,
    ) -> Result<(), MixerError> {
        self.validate_strip_index(strip_idx)?;
        self.validate_bus_index(target_bus)?;
        self.strips[strip_idx].set_target_bus(target_bus)
    }

    /// Add an [`AuxSend`] to strip `strip_idx`, enforcing `bus_count` and `MAX_SENDS`.
    pub fn add_strip_send(
        &mut self,
        strip_idx: usize,
        send: AuxSend,
    ) -> Result<(), MixerError> {
        if strip_idx >= self.strips.len() {
            return Err(MixerError::OutOfRange {
                field: "strip_idx",
                detail: format!("strip {strip_idx} >= {}", self.strips.len()),
            });
        }
        self.validate_bus_index(send.bus_index)?;
        let current_sends = self.total_sends();
        if current_sends >= MAX_SENDS {
            return Err(MixerError::LimitExceeded {
                limit: "MAX_SENDS",
                actual: current_sends + 1,
                max: MAX_SENDS,
            });
        }
        self.strips[strip_idx].add_send(send)
    }

    /// Toggle solo on `strip_idx` using [`SoloMode::Exclusive`] or [`SoloMode::Multi`].
    pub fn set_strip_solo(
        &mut self,
        strip_idx: usize,
        solo: bool,
        mode: SoloMode,
    ) -> Result<(), MixerError> {
        if strip_idx >= self.strips.len() {
            return Err(MixerError::OutOfRange {
                field: "strip_idx",
                detail: format!("strip {strip_idx} >= {}", self.strips.len()),
            });
        }
        if solo && mode == SoloMode::Exclusive {
            for s in &mut self.strips {
                s.set_solo(false);
            }
        }
        self.strips[strip_idx].set_solo(solo);
        Ok(())
    }

    /// Configure linear gain on bus `bus_idx`.
    pub fn set_bus_gain_linear(
        &mut self,
        bus_idx: usize,
        gain: f64,
    ) -> Result<(), MixerError> {
        self.validate_bus_index(bus_idx)?;
        let g = validate_gain_linear(gain)?;
        self.buses[bus_idx].gain_linear = g;
        Ok(())
    }

    /// Configure dBFS gain on bus `bus_idx`.
    pub fn set_bus_gain_db(&mut self, bus_idx: usize, db: f64) -> Result<(), MixerError> {
        self.validate_bus_index(bus_idx)?;
        let g = db_to_linear(db)?;
        self.buses[bus_idx].gain_linear = g;
        Ok(())
    }

    /// Set mute flag on bus `bus_idx`.
    pub fn set_bus_mute(&mut self, bus_idx: usize, mute: bool) -> Result<(), MixerError> {
        self.validate_bus_index(bus_idx)?;
        self.buses[bus_idx].mute = mute;
        Ok(())
    }

    /// Set polarity inversion on bus `bus_idx`.
    pub fn set_bus_polarity_invert(
        &mut self,
        bus_idx: usize,
        invert: bool,
    ) -> Result<(), MixerError> {
        self.validate_bus_index(bus_idx)?;
        self.buses[bus_idx].polarity_invert = invert;
        Ok(())
    }

    /// Set pan on bus `bus_idx`.
    pub fn set_bus_pan(&mut self, bus_idx: usize, pan: f64) -> Result<(), MixerError> {
        self.validate_bus_index(bus_idx)?;
        let p = validate_pan(pan)?;
        self.buses[bus_idx].pan = p;
        Ok(())
    }

    /// Attach or remove a [`SafetyLimiter`] on bus `bus_idx`.
    pub fn set_bus_limiter(
        &mut self,
        bus_idx: usize,
        config: Option<SafetyLimiterConfig>,
    ) -> Result<(), MixerError> {
        self.validate_bus_index(bus_idx)?;
        let limiter = match config {
            Some(cfg) => Some(SafetyLimiter::new(self.channels, self.sample_rate_hz, cfg)?),
            None => None,
        };
        self.buses[bus_idx].limiter = limiter;
        Ok(())
    }

    /// Set `parent_bus` for `bus_idx` atomically, rejecting any cycle (**CWE-674 / CWE-835**).
    pub fn set_bus_parent(
        &mut self,
        bus_idx: usize,
        parent_bus: Option<usize>,
    ) -> Result<(), MixerError> {
        self.validate_bus_index(bus_idx)?;
        if let Some(p) = parent_bus {
            self.validate_bus_index(p)?;
            if p == bus_idx {
                return Err(MixerError::CycleDetected {
                    source: bus_idx,
                    target: p,
                });
            }
        }
        let mut candidate = self.buses.clone();
        candidate[bus_idx].parent_bus = parent_bus;
        let order = Self::kahn_toposort(&candidate).ok_or(MixerError::CycleDetected {
            source: bus_idx,
            target: parent_bus.unwrap_or(bus_idx),
        })?;
        self.buses = candidate;
        self.topo_order = order;
        Ok(())
    }

    /// Add an aux send from `source_bus` to `send.bus_index` atomically,
    /// rejecting capacity overflows (`MAX_SENDS`) and routing cycles (**CWE-674 / CWE-835**).
    pub fn add_bus_send(
        &mut self,
        source_bus: usize,
        send: AuxSend,
    ) -> Result<(), MixerError> {
        self.validate_bus_index(source_bus)?;
        self.validate_bus_index(send.bus_index)?;
        let current_sends = self.total_sends();
        if current_sends >= MAX_SENDS {
            return Err(MixerError::LimitExceeded {
                limit: "MAX_SENDS",
                actual: current_sends + 1,
                max: MAX_SENDS,
            });
        }
        let clean = AuxSend::new(send.bus_index, send.level_linear, send.pre_fader)?;
        if source_bus == clean.bus_index {
            return Err(MixerError::CycleDetected {
                source: source_bus,
                target: clean.bus_index,
            });
        }

        let mut candidate = self.buses.clone();
        candidate[source_bus].sends.push(clean);
        let order = Self::kahn_toposort(&candidate).ok_or(MixerError::CycleDetected {
            source: source_bus,
            target: clean.bus_index,
        })?;
        self.buses = candidate;
        self.topo_order = order;
        Ok(())
    }

    /// Render all strips through the acyclic bus graph and copy Master (`bus 0`)
    /// into `out_master`.
    ///
    /// **Atomic error guarantee**: `out_master` is never modified if any validation
    /// or arithmetic check fails.
    pub fn process(
        &mut self,
        strip_inputs: &[AudioBlock],
        out_master: &mut AudioBlock,
    ) -> Result<(), MixerError> {
        self.validate_block_geometry(out_master)?;
        let bus_blocks = self.process_with_bus_outputs(strip_inputs)?;
        out_master.copy_from(&bus_blocks[0])
    }

    /// Render all strips through the acyclic bus graph and return every bus buffer.
    pub fn process_with_bus_outputs(
        &mut self,
        strip_inputs: &[AudioBlock],
    ) -> Result<Vec<AudioBlock>, MixerError> {
        let total_sends = self.total_sends();
        if total_sends > MAX_SENDS {
            return Err(MixerError::LimitExceeded {
                limit: "MAX_SENDS",
                actual: total_sends,
                max: MAX_SENDS,
            });
        }
        if strip_inputs.len() != self.strips.len() {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{} strip input blocks", self.strips.len()),
                actual: format!("{} strip input blocks", strip_inputs.len()),
            });
        }
        for blk in strip_inputs {
            self.validate_block_geometry(blk)?;
            for &s in blk.samples() {
                let _ = validate_finite("sample", s)?;
            }
        }

        let bus_count = self.buses.len();
        let mut bus_blocks = Vec::with_capacity(bus_count);
        for _ in 0..bus_count {
            bus_blocks.push(AudioBlock::new(
                self.channels,
                self.frames,
                self.sample_rate_hz,
            )?);
        }

        let any_solo = self.strips.iter().any(|s| s.is_soloed());
        let mut scratch = AudioBlock::new(self.channels, self.frames, self.sample_rate_hz)?;

        // 1. Render every channel strip into its target bus and pre/post aux sends.
        for (strip, input) in self.strips.iter().zip(strip_inputs.iter()) {
            self.validate_bus_index(strip.target_bus())?;
            for send in strip.sends() {
                self.validate_bus_index(send.bus_index)?;
            }

            // Pre-fader sends tap post-polarity, pre-fader/pre-mute/pre-pan.
            let has_pre = strip.sends().iter().any(|s| s.pre_fader);
            if has_pre {
                let pol = if strip.is_polarity_inverted() {
                    -1.0
                } else {
                    1.0
                };
                scratch.clear();
                scratch.accumulate_from(input, pol)?;
                for send in strip.sends() {
                    if send.pre_fader && send.level_linear > 0.0 {
                        bus_blocks[send.bus_index]
                            .accumulate_from(&scratch, send.level_linear)?;
                    }
                }
            }

            // Post-fader main + post-fader aux sends.
            strip.process_into(input, any_solo, &mut scratch)?;
            bus_blocks[strip.target_bus()].accumulate_from(&scratch, 1.0)?;
            for send in strip.sends() {
                if !send.pre_fader && send.level_linear > 0.0 {
                    bus_blocks[send.bus_index].accumulate_from(&scratch, send.level_linear)?;
                }
            }
        }

        // 2. Evaluate buses iteratively in Kahn topological order.
        //    Commit bus limiters into cloned candidates until all arithmetic passes,
        //    keeping error paths clean on self.
        let mut bus_limiters: Vec<Option<SafetyLimiter>> =
            self.buses.iter().map(|b| b.limiter.clone()).collect();

        for &u in &self.topo_order {
            let bus = &self.buses[u];

            // Pre-fader bus sends (post-polarity, pre-fader/mute/pan).
            if bus.sends.iter().any(|s| s.pre_fader) {
                let pol = if bus.polarity_invert { -1.0 } else { 1.0 };
                scratch.clear();
                scratch.accumulate_from(&bus_blocks[u], pol)?;
                for send in &bus.sends {
                    if send.pre_fader && send.level_linear > 0.0 {
                        bus_blocks[send.bus_index]
                            .accumulate_from(&scratch, send.level_linear)?;
                    }
                }
            }

            // Apply bus polarity, gain, mute, pan in-place into scratch, then copy back.
            Self::apply_bus_stage(bus, &bus_blocks[u], &mut scratch)?;
            if let Some(limiter) = bus_limiters[u].as_mut() {
                let _ = limiter.process_block(&mut scratch)?;
            }
            bus_blocks[u].copy_from(&scratch)?;

            // Post-fader bus sends.
            for send in &bus.sends {
                if !send.pre_fader && send.level_linear > 0.0 {
                    bus_blocks[send.bus_index].accumulate_from(&scratch, send.level_linear)?;
                }
            }

            // Route to parent bus if any.
            if let Some(parent) = bus.parent_bus {
                bus_blocks[parent].accumulate_from(&scratch, 1.0)?;
            }
        }

        for (bus, lim) in self.buses.iter_mut().zip(bus_limiters) {
            bus.limiter = lim;
        }

        Ok(bus_blocks)
    }

    fn apply_bus_stage(
        bus: &Bus,
        input: &AudioBlock,
        output: &mut AudioBlock,
    ) -> Result<(), MixerError> {
        if bus.mute || bus.gain_linear == 0.0 {
            output.clear();
            return Ok(());
        }
        let channels = input.channels();
        let pan_gains = bus_balance_gains(bus.pan)?;
        let polarity = if bus.polarity_invert { -1.0 } else { 1.0 };

        let mut ch_gains = Vec::with_capacity(channels);
        for ch in 0..channels {
            let pan_mul = if bus.pan == 0.0 {
                1.0
            } else {
                channel_pan_gain(pan_gains, ch, channels)
            };
            let g = polarity * bus.gain_linear * pan_mul;
            if !g.is_finite() {
                return Err(MixerError::NonFiniteOutput);
            }
            ch_gains.push(g);
        }

        for (ch, &g) in ch_gains.iter().enumerate() {
            let src = input.channel(ch)?;
            let dst = output.channel_mut(ch)?;
            for (d, &s) in dst.iter_mut().zip(src.iter()) {
                let v = s * g;
                if !v.is_finite() {
                    return Err(MixerError::NonFiniteOutput);
                }
                *d = flush_denormal_unchecked(v);
            }
        }
        Ok(())
    }

    fn validate_bus_index(&self, bus_idx: usize) -> Result<(), MixerError> {
        if bus_idx >= self.buses.len() {
            return Err(MixerError::InvalidRouting {
                detail: format!("bus index {bus_idx} >= bus_count ({})", self.buses.len()),
            });
        }
        Ok(())
    }

    fn validate_strip_index(&self, strip_idx: usize) -> Result<(), MixerError> {
        if strip_idx >= self.strips.len() {
            return Err(MixerError::OutOfRange {
                field: "strip_idx",
                detail: format!("strip {strip_idx} >= {}", self.strips.len()),
            });
        }
        Ok(())
    }

    fn validate_block_geometry(&self, block: &AudioBlock) -> Result<(), MixerError> {
        if block.channels() != self.channels || block.frames() != self.frames {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{}ch x {}fr", self.channels, self.frames),
                actual: format!("{}ch x {}fr", block.channels(), block.frames()),
            });
        }
        if (block.sample_rate_hz() - self.sample_rate_hz).abs() > f64::EPSILON {
            return Err(MixerError::DimensionMismatch {
                expected: format!("{} Hz", self.sample_rate_hz),
                actual: format!("{} Hz", block.sample_rate_hz()),
            });
        }
        Ok(())
    }

    /// Iterative Kahn topological sort over bus parent and send edges (**CWE-674 / CWE-835**).
    fn kahn_toposort(buses: &[Bus]) -> Option<Vec<usize>> {
        let n = buses.len();
        let mut in_degree = vec![0usize; n];
        let mut outgoing = vec![Vec::new(); n];

        for (src, bus) in buses.iter().enumerate() {
            if let Some(parent) = bus.parent_bus {
                if parent >= n || parent == src {
                    return None;
                }
                outgoing[src].push(parent);
                in_degree[parent] += 1;
            }
            for send in &bus.sends {
                let dst = send.bus_index;
                if dst >= n || dst == src {
                    return None;
                }
                outgoing[src].push(dst);
                in_degree[dst] += 1;
            }
        }

        let mut queue = VecDeque::with_capacity(n);
        for (node, &deg) in in_degree.iter().enumerate() {
            if deg == 0 {
                queue.push_back(node);
            }
        }

        let mut order = Vec::with_capacity(n);
        while let Some(u) = queue.pop_front() {
            order.push(u);
            for &v in &outgoing[u] {
                in_degree[v] -= 1;
                if in_degree[v] == 0 {
                    queue.push_back(v);
                }
            }
        }

        if order.len() == n {
            Some(order)
        } else {
            None
        }
    }
}

/// Unity-center (`0 dB`) stereo/multichannel balance law for buses:
/// - `pan == 0.0` -> `(1.0, 1.0)` (unity pass-through across arbitrary bus depth)
/// - `pan < 0.0` -> `(1.0, sin((pan + 1.0) * π/2))`
/// - `pan > 0.0` -> `(cos(pan * π/2), 1.0)`
fn bus_balance_gains(pan: f64) -> Result<(f64, f64), MixerError> {
    let p = validate_pan(pan)?;
    if p == 0.0 {
        return Ok((1.0, 1.0));
    }
    if p == -1.0 {
        return Ok((1.0, 0.0));
    }
    if p == 1.0 {
        return Ok((0.0, 1.0));
    }
    if p < 0.0 {
        let right = flush_denormal_unchecked(((p + 1.0) * FRAC_PI_2).sin().clamp(0.0, 1.0));
        Ok((1.0, right))
    } else {
        let left = flush_denormal_unchecked((p * FRAC_PI_2).cos().clamp(0.0, 1.0));
        Ok((left, 1.0))
    }
}

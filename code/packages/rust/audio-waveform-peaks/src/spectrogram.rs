//! 2D STFT Spectrogram LOD Tile Cache (`AUD07`).
//!
//! [`SpectrogramCache`] partitions a time-frequency STFT magnitude/dB
//! spectrogram (computed via `dsp-stft`) into fixed-dimension tiles
//! (`tile_frames x tile_bins`) across up to [`MAX_LEVELS`] (`20`) time-LOD
//! levels (`stride = 2^level`), bounded globally by [`MAX_TILES`] (`65_536`).
//!
//! - **Zero uncharged full-buffer scans or `.clone()`**: `push_chunk` computes
//!   STFT only for newly completed frames; `update_dirty_range` recomputes only
//!   the overlapping `[first_stft, last_stft)` frames and stages only affected
//!   dirty tiles per level.
//! - **`O(1)` zoom/pan rendering (`query_tiles`)**: chooses the coarsest LOD
//!   level whose time stride `<= target_time_stride`, returning intersecting tiles
//!   and a downsampled `width x height` (`<= max_width x max_height`) grid
//!   while enforcing [`WorkBudget`] directly upfront (including radix-2 /
//!   Bluestein FFT butterfly ops and cloned tile cell counts) and inside every
//!   inner loop.
//! - **Exact weighted RMS (`CWE-682`)**: combines `mag_rms^2` weighted by each
//!   column's actual covered level-0 STFT frame count across every LOD level
//!   and query region.
//! - **Atomic data rollback**: every mutating call validates samples, tile
//!   budgets, cumulative allocations (`<= MAX_ALLOC_BYTES`), and `WorkBudget`
//!   before modifying `self`; spent work remains charged to `WorkBudget`.

use crate::budget::WorkBudget;
use crate::error::{
    canonicalize_sample_f32, canonicalize_sample_f64_to_f32, checked_alloc_count, flush_ftz_f32,
    validate_sample_rate, PeaksError, MAX_CHUNK_FRAMES, MAX_LEVELS, MAX_QUERY_BINS,
    MAX_SOURCE_FRAMES, MAX_TILES,
};
use crate::warrant_ops::{
    dirty_stft_frame_bounds_u64, select_mip_level_u64, validate_chunk_bounds_u64,
    validate_frame_range_u64, validate_tile_budget_u64,
};
use dsp_stft::{stft, WindowType, MAX_SAMPLES as DSP_STFT_MAX_SAMPLES};
use pcm_audio::{pcm16_to_f32, PcmAudio, INTEGER_TOLERANCE};

/// Minimum allowed STFT FFT size (`2`).
pub const MIN_FFT_SIZE: u32 = 2;

/// Minimum allowed dB floor (`-200.0` dBFS).
pub const MIN_DB_FLOOR: f32 = -200.0;

/// Maximum allowed dB floor (`-1.0` dBFS).
pub const MAX_DB_FLOOR: f32 = -1.0;

/// Configuration for [`SpectrogramCache`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectrogramConfig {
    /// Sample rate in Hertz (`8000..=384000`).
    pub sample_rate_hz: u32,
    /// FFT window length (`2..=MAX_QUERY_BINS`).
    pub n_fft: u32,
    /// Hop length in source audio frames (`1..=MAX_CHUNK_FRAMES`).
    pub hop_length: u32,
    /// Analysis window function from `dsp_stft`.
    pub window: WindowType,
    /// Number of time columns per tile (`1..=MAX_CHUNK_FRAMES`).
    pub tile_frames: usize,
    /// Number of frequency bins per tile (`1..=MAX_QUERY_BINS`).
    pub tile_bins: usize,
    /// Minimum dB clamp (`[-200.0, -1.0]`).
    pub db_floor: f32,
}

impl SpectrogramConfig {
    /// Construct and validate a [`SpectrogramConfig`].
    pub fn new(
        sample_rate_hz: u32,
        n_fft: u32,
        hop_length: u32,
        window: WindowType,
        tile_frames: usize,
        tile_bins: usize,
        db_floor: f32,
    ) -> Result<Self, PeaksError> {
        let cfg = Self {
            sample_rate_hz,
            n_fft,
            hop_length,
            window,
            tile_frames,
            tile_bins,
            db_floor,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    /// Validate all configuration parameters and zero-divisor invariants.
    pub fn validate(&self) -> Result<(), PeaksError> {
        let _ = validate_sample_rate(self.sample_rate_hz)?;
        if self.n_fft == 0 {
            return Err(PeaksError::ZeroDivision {
                context: "SpectrogramConfig (n_fft == 0)",
            });
        }
        if self.hop_length == 0 {
            return Err(PeaksError::ZeroDivision {
                context: "SpectrogramConfig (hop_length == 0)",
            });
        }
        if self.tile_frames == 0 {
            return Err(PeaksError::ZeroDivision {
                context: "SpectrogramConfig (tile_frames == 0)",
            });
        }
        if self.tile_bins == 0 {
            return Err(PeaksError::ZeroDivision {
                context: "SpectrogramConfig (tile_bins == 0)",
            });
        }
        if self.n_fft < MIN_FFT_SIZE {
            return Err(PeaksError::InvalidParameter {
                field: "n_fft",
                reason: format!("n_fft must be >= {MIN_FFT_SIZE}"),
            });
        }
        if self.n_fft as usize > MAX_QUERY_BINS {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_QUERY_BINS",
                actual: self.n_fft as u64,
                max: MAX_QUERY_BINS as u64,
            });
        }
        if self.hop_length as usize > MAX_CHUNK_FRAMES {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_CHUNK_FRAMES",
                actual: self.hop_length as u64,
                max: MAX_CHUNK_FRAMES as u64,
            });
        }
        if self.tile_frames > MAX_CHUNK_FRAMES {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_CHUNK_FRAMES",
                actual: self.tile_frames as u64,
                max: MAX_CHUNK_FRAMES as u64,
            });
        }
        if self.tile_bins > MAX_QUERY_BINS {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_QUERY_BINS",
                actual: self.tile_bins as u64,
                max: MAX_QUERY_BINS as u64,
            });
        }
        if !self.db_floor.is_finite()
            || self.db_floor < MIN_DB_FLOOR
            || self.db_floor > MAX_DB_FLOOR
        {
            return Err(PeaksError::InvalidParameter {
                field: "db_floor",
                reason: format!(
                    "db_floor must be finite in [{MIN_DB_FLOOR}, {MAX_DB_FLOOR}]"
                ),
            });
        }
        let tile_cells = (self.tile_frames as u64)
            .checked_mul(self.tile_bins as u64)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "tile cell count",
            })?;
        let _ = checked_alloc_count(
            tile_cells,
            std::mem::size_of::<SpectrogramCell>(),
            "single SpectrogramTile",
        )?;
        Ok(())
    }

    /// Number of non-negative frequency bins (`n_fft / 2 + 1`).
    pub fn freq_bins(&self) -> usize {
        (self.n_fft as usize) / 2 + 1
    }
}

impl Default for SpectrogramConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000,
            n_fft: 256,
            hop_length: 128,
            window: WindowType::Hann,
            tile_frames: 64,
            tile_bins: 64,
            db_floor: -120.0,
        }
    }
}

/// Time-frequency summary cell stored in a [`SpectrogramTile`] or query grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpectrogramCell {
    /// Minimum linear STFT magnitude in the summarized region (`>= 0.0`).
    pub mag_min: f32,
    /// Maximum linear STFT magnitude in the summarized region (`>= mag_min`).
    pub mag_max: f32,
    /// Root-mean-square STFT magnitude in the summarized region (`>= 0.0`).
    pub mag_rms: f32,
    /// Maximum log-magnitude in dB (`20 * log10(max(mag_max, 1e-12))`, clamped `>= db_floor`).
    pub db_max: f32,
}

/// Single 2D time-frequency tile at LOD `level`.
///
/// Cells are stored in column-major time-then-frequency order:
/// `cells[col * height + row]` for `col in 0..width`, `row in 0..height`.
#[derive(Debug, Clone, PartialEq)]
pub struct SpectrogramTile {
    /// LOD level index (`0..MAX_LEVELS`).
    pub level: usize,
    /// Tile coordinate along time (`0..tiles_x`).
    pub tile_x: usize,
    /// Tile coordinate along frequency (`0..tiles_y`).
    pub tile_y: usize,
    /// Time stride in level-0 STFT frames per column (`2^level`).
    pub stride: u64,
    /// First level-0 STFT frame index covered by column `0` of this tile.
    pub frame_offset: u64,
    /// First frequency bin index covered by row `0` of this tile.
    pub bin_offset: usize,
    /// Number of valid columns in this tile (`1..=tile_frames`).
    pub width: usize,
    /// Number of valid frequency rows in this tile (`1..=tile_bins`).
    pub height: usize,
    /// `width * height` cells in `[col * height + row]` order.
    pub cells: Vec<SpectrogramCell>,
}

impl SpectrogramTile {
    /// Lookup cell at local `(col, row)` within this tile.
    pub fn cell(&self, col: usize, row: usize) -> Option<SpectrogramCell> {
        if col < self.width && row < self.height {
            Some(self.cells[col * self.height + row])
        } else {
            None
        }
    }
}

/// Output of [`SpectrogramCache::query_tiles`].
#[derive(Debug, Clone, PartialEq)]
pub struct SpectrogramQueryResult {
    /// Queried source start frame (inclusive).
    pub start_frame: u64,
    /// Queried source end frame (exclusive).
    pub end_frame: u64,
    /// Queried frequency start bin (inclusive).
    pub low_bin: usize,
    /// Queried frequency end bin (exclusive).
    pub high_bin: usize,
    /// Selected LOD level (`0..active_levels`).
    pub mip_level: usize,
    /// Time stride (`2^mip_level`) in STFT frames.
    pub stride: u64,
    /// Width of `summary` grid (`<= max_width`).
    pub width: usize,
    /// Height of `summary` grid (`<= max_height`).
    pub height: usize,
    /// Cached LOD tiles intersecting the queried viewport.
    pub tiles: Vec<SpectrogramTile>,
    /// Downsampled `width * height` summary cells in `[col * height + row]` order.
    pub summary: Vec<SpectrogramCell>,
}

impl SpectrogramQueryResult {
    /// Lookup summary cell at `(col, row)` (`col < width`, `row < height`).
    pub fn summary_cell(&self, col: usize, row: usize) -> Option<SpectrogramCell> {
        if col < self.width && row < self.height {
            Some(self.summary[col * self.height + row])
        } else {
            None
        }
    }
}

/// Headless 2D STFT spectrogram LOD tile cache.
#[derive(Debug, Clone, PartialEq)]
pub struct SpectrogramCache {
    config: SpectrogramConfig,
    freq_bins: usize,
    tiles_y: usize,
    samples: Vec<f32>,
    total_stft_frames: u64,
    /// `levels[level]` stores tiles in `tx * tiles_y + ty` row-major tile order.
    levels: Vec<Vec<SpectrogramTile>>,
    total_tiles: usize,
}

impl SpectrogramCache {
    /// Construct an empty [`SpectrogramCache`] with `config`.
    pub fn new(config: SpectrogramConfig) -> Result<Self, PeaksError> {
        config.validate()?;
        let freq_bins = config.freq_bins();
        let tiles_y = freq_bins.div_ceil(config.tile_bins);
        Ok(Self {
            config,
            freq_bins,
            tiles_y,
            samples: Vec::new(),
            total_stft_frames: 0,
            levels: Vec::new(),
            total_tiles: 0,
        })
    }

    /// Construct a [`SpectrogramCache`] from an `f32` mono sample slice.
    pub fn from_samples(config: SpectrogramConfig, samples: &[f32]) -> Result<Self, PeaksError> {
        let mut budget = WorkBudget::default_max();
        Self::from_samples_with_budget(config, samples, &mut budget)
    }

    /// Construct a [`SpectrogramCache`] from an `f32` mono sample slice charging `budget`.
    pub fn from_samples_with_budget(
        config: SpectrogramConfig,
        samples: &[f32],
        budget: &mut WorkBudget,
    ) -> Result<Self, PeaksError> {
        let mut cache = Self::new(config)?;
        cache.push_chunk_with_budget(samples, budget)?;
        Ok(cache)
    }

    /// Construct a [`SpectrogramCache`] from one channel of a [`pcm_audio::PcmAudio`] container.
    pub fn from_pcm_audio(
        config: SpectrogramConfig,
        pcm: &PcmAudio,
        channel: usize,
    ) -> Result<Self, PeaksError> {
        let mut budget = WorkBudget::default_max();
        Self::from_pcm_audio_with_budget(config, pcm, channel, &mut budget)
    }

    /// Construct a [`SpectrogramCache`] from one channel of a [`pcm_audio::PcmAudio`]
    /// container, validating matching sample rate and sharing one [`WorkBudget`].
    pub fn from_pcm_audio_with_budget(
        config: SpectrogramConfig,
        pcm: &PcmAudio,
        channel: usize,
        budget: &mut WorkBudget,
    ) -> Result<Self, PeaksError> {
        let mut cache = Self::new(config)?;
        let pcm_sr = pcm.format().sample_rate_hz();
        if !pcm_sr.is_finite() || (pcm_sr - (config.sample_rate_hz as f64)).abs() > INTEGER_TOLERANCE {
            return Err(PeaksError::InvalidParameter {
                field: "sample_rate_hz",
                reason: format!(
                    "PCM sample rate {pcm_sr} Hz does not match SpectrogramConfig sample_rate_hz {} Hz",
                    config.sample_rate_hz
                ),
            });
        }
        let ch_count = pcm.format().channel_count() as usize;
        if channel >= ch_count {
            return Err(PeaksError::OutOfBounds {
                context: "channel index exceeds PCM channel count",
            });
        }
        let samples = pcm.samples();
        if samples.is_empty() {
            return Ok(cache);
        }
        if !samples.len().is_multiple_of(ch_count) {
            return Err(PeaksError::PcmFailure(
                "PCM sample buffer length is not divisible by channel count".to_string(),
            ));
        }
        let total = samples.len() / ch_count;

        let mut offset = 0usize;
        while offset < total {
            let chunk_frames = (total - offset).min(MAX_CHUNK_FRAMES);
            let next_total =
                validate_chunk_bounds_u64(cache.samples.len() as u64, chunk_frames as u64)?.frames;
            let old_stft = cache.total_stft_frames;
            let new_stft =
                compute_total_stft_frames(next_total, config.n_fft, config.hop_length);
            let layout = compute_tile_layout(
                next_total,
                new_stft,
                cache.freq_bins,
                config.tile_frames,
                config.tile_bins,
                cache.tiles_y,
            )?;
            let est = estimate_stft_and_tile_work(
                chunk_frames as u64,
                old_stft,
                new_stft,
                new_stft,
                config.n_fft,
                cache.freq_bins,
                layout.tiles_x_per_level.len(),
            );
            budget.check_available(est)?;

            let mut ch_buf = Vec::with_capacity(chunk_frames);
            for f in 0..chunk_frames {
                ch_buf.push(pcm16_to_f32(samples[(offset + f) * ch_count + channel]));
            }
            cache.push_chunk_with_budget(&ch_buf, budget)?;
            offset += chunk_frames;
        }
        Ok(cache)
    }

    /// Active configuration.
    pub fn config(&self) -> SpectrogramConfig {
        self.config
    }

    /// Number of frequency bins (`n_fft / 2 + 1`).
    pub fn freq_bins(&self) -> usize {
        self.freq_bins
    }

    /// Total source audio frames stored.
    pub fn total_source_frames(&self) -> u64 {
        self.samples.len() as u64
    }

    /// Total strict-mode STFT frames currently cached.
    pub fn total_stft_frames(&self) -> u64 {
        self.total_stft_frames
    }

    /// Number of active LOD levels (`<= MAX_LEVELS`).
    pub fn num_levels(&self) -> usize {
        self.levels.len()
    }

    /// Total cached tiles across all active LOD levels (`<= MAX_TILES`).
    pub fn total_tiles(&self) -> usize {
        self.total_tiles
    }

    /// Read-only access to the cached tiles at `level` (`0..num_levels()`).
    pub fn level_tiles(&self, level: usize) -> Result<&[SpectrogramTile], PeaksError> {
        self.levels.get(level).map(Vec::as_slice).ok_or(PeaksError::OutOfBounds {
            context: "spectrogram LOD level out of bounds",
        })
    }

    /// Append a chunk of `f32` audio samples with default [`WorkBudget`].
    pub fn push_chunk(&mut self, samples: &[f32]) -> Result<(), PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.push_chunk_with_budget(samples, &mut budget)
    }

    /// Append a chunk of `f64` audio samples with default [`WorkBudget`].
    pub fn push_chunk_f64(&mut self, samples: &[f64]) -> Result<(), PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.push_chunk_f64_with_budget(samples, &mut budget)
    }

    /// Append a chunk of `f32` audio samples charging `budget` directly upfront
    /// and per inner loop. Data state rolls back atomically on error; spent work
    /// remains charged to `budget`.
    pub fn push_chunk_with_budget(
        &mut self,
        samples: &[f32],
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let next_total =
            validate_chunk_bounds_u64(self.samples.len() as u64, samples.len() as u64)?.frames;
        let old_stft = self.total_stft_frames;
        let new_stft =
            compute_total_stft_frames(next_total, self.config.n_fft, self.config.hop_length);
        let new_layout = compute_tile_layout(
            next_total,
            new_stft,
            self.freq_bins,
            self.config.tile_frames,
            self.config.tile_bins,
            self.tiles_y,
        )?;
        let total_work = estimate_stft_and_tile_work(
            samples.len() as u64,
            old_stft,
            new_stft,
            new_stft,
            self.config.n_fft,
            self.freq_bins,
            new_layout.tiles_x_per_level.len(),
        );
        budget.check_available(total_work)?;

        let mut clean = Vec::with_capacity(samples.len());
        for &s in samples {
            budget.charge(1)?;
            clean.push(canonicalize_sample_f32("sample", s)?);
        }
        self.apply_push_clean(clean, next_total, old_stft, new_stft, new_layout, budget)
    }

    /// Append a chunk of `f64` audio samples charging `budget` directly upfront
    /// and per inner loop.
    pub fn push_chunk_f64_with_budget(
        &mut self,
        samples: &[f64],
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let next_total =
            validate_chunk_bounds_u64(self.samples.len() as u64, samples.len() as u64)?.frames;
        let old_stft = self.total_stft_frames;
        let new_stft =
            compute_total_stft_frames(next_total, self.config.n_fft, self.config.hop_length);
        let new_layout = compute_tile_layout(
            next_total,
            new_stft,
            self.freq_bins,
            self.config.tile_frames,
            self.config.tile_bins,
            self.tiles_y,
        )?;
        let total_work = estimate_stft_and_tile_work(
            samples.len() as u64,
            old_stft,
            new_stft,
            new_stft,
            self.config.n_fft,
            self.freq_bins,
            new_layout.tiles_x_per_level.len(),
        );
        budget.check_available(total_work)?;

        let mut clean = Vec::with_capacity(samples.len());
        for &s in samples {
            budget.charge(1)?;
            clean.push(canonicalize_sample_f64_to_f32("sample", s)?);
        }
        self.apply_push_clean(clean, next_total, old_stft, new_stft, new_layout, budget)
    }

    /// Incrementally recompute only the STFT frames and LOD tiles touched by
    /// overwriting source samples `[start_frame, start_frame + samples.len())`.
    pub fn update_dirty_range(
        &mut self,
        start_frame: u64,
        samples: &[f32],
    ) -> Result<(), PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.update_dirty_range_with_budget(start_frame, samples, &mut budget)
    }

    /// Incrementally recompute only the STFT frames and LOD tiles touched by
    /// overwriting `[start_frame, start_frame + samples.len())` with `f64` samples.
    pub fn update_dirty_range_f64(
        &mut self,
        start_frame: u64,
        samples: &[f64],
    ) -> Result<(), PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.update_dirty_range_f64_with_budget(start_frame, samples, &mut budget)
    }

    /// Incrementally recompute dirty STFT frames and LOD tiles charging `budget`
    /// directly upfront and per inner loop. Data state rolls back atomically on
    /// error; spent work remains charged to `budget`.
    pub fn update_dirty_range_with_budget(
        &mut self,
        start_frame: u64,
        samples: &[f32],
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let end_frame = self.validate_dirty_range(start_frame, samples.len())?;
        let (first_stft, last_stft) = dirty_stft_frame_bounds_u64(
            start_frame,
            end_frame,
            self.config.n_fft as u64,
            self.config.hop_length as u64,
            self.total_stft_frames,
        )?;
        let total_work = estimate_stft_and_tile_work(
            samples.len() as u64,
            first_stft,
            last_stft,
            self.total_stft_frames,
            self.config.n_fft,
            self.freq_bins,
            self.levels.len(),
        );
        budget.check_available(total_work)?;

        let mut clean = Vec::with_capacity(samples.len());
        for &s in samples {
            budget.charge(1)?;
            clean.push(canonicalize_sample_f32("sample", s)?);
        }
        self.apply_dirty_clean(start_frame, end_frame, first_stft, last_stft, clean, budget)
    }

    /// Incrementally recompute dirty STFT frames and LOD tiles with `f64` samples
    /// charging `budget` directly upfront and per inner loop.
    pub fn update_dirty_range_f64_with_budget(
        &mut self,
        start_frame: u64,
        samples: &[f64],
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let end_frame = self.validate_dirty_range(start_frame, samples.len())?;
        let (first_stft, last_stft) = dirty_stft_frame_bounds_u64(
            start_frame,
            end_frame,
            self.config.n_fft as u64,
            self.config.hop_length as u64,
            self.total_stft_frames,
        )?;
        let total_work = estimate_stft_and_tile_work(
            samples.len() as u64,
            first_stft,
            last_stft,
            self.total_stft_frames,
            self.config.n_fft,
            self.freq_bins,
            self.levels.len(),
        );
        budget.check_available(total_work)?;

        let mut clean = Vec::with_capacity(samples.len());
        for &s in samples {
            budget.charge(1)?;
            clean.push(canonicalize_sample_f64_to_f32("sample", s)?);
        }
        self.apply_dirty_clean(start_frame, end_frame, first_stft, last_stft, clean, budget)
    }

    /// Query 2D spectrogram LOD tiles and a downsampled `width x height` summary
    /// over source range `[start_frame, end_frame)` and bin range `[low_bin, high_bin)`.
    pub fn query_tiles(
        &self,
        start_frame: u64,
        end_frame: u64,
        low_bin: usize,
        high_bin: usize,
        max_width: usize,
        max_height: usize,
    ) -> Result<SpectrogramQueryResult, PeaksError> {
        let mut budget = WorkBudget::default_max();
        self.query_tiles_with_budget(
            start_frame,
            end_frame,
            low_bin,
            high_bin,
            max_width,
            max_height,
            &mut budget,
        )
    }

    /// Query 2D spectrogram LOD tiles charging `budget` directly upfront and
    /// per cloned tile cell and summary cell.
    #[allow(clippy::too_many_arguments)]
    pub fn query_tiles_with_budget(
        &self,
        start_frame: u64,
        end_frame: u64,
        low_bin: usize,
        high_bin: usize,
        max_width: usize,
        max_height: usize,
        budget: &mut WorkBudget,
    ) -> Result<SpectrogramQueryResult, PeaksError> {
        if max_width == 0 || max_height == 0 {
            return Err(PeaksError::ZeroDivision {
                context: "query_tiles (max_width or max_height == 0)",
            });
        }
        if max_width > MAX_QUERY_BINS {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_QUERY_BINS",
                actual: max_width as u64,
                max: MAX_QUERY_BINS as u64,
            });
        }
        if max_height > MAX_QUERY_BINS {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_QUERY_BINS",
                actual: max_height as u64,
                max: MAX_QUERY_BINS as u64,
            });
        }
        if low_bin >= high_bin {
            return Err(PeaksError::InvalidParameter {
                field: "low_bin",
                reason: "low_bin must be strictly less than high_bin".to_string(),
            });
        }
        if high_bin > self.freq_bins {
            return Err(PeaksError::OutOfBounds {
                context: "high_bin exceeds freq_bins",
            });
        }
        let (s, e) =
            validate_frame_range_u64(start_frame, end_frame, self.samples.len() as u64)?;

        budget.check_available(1)?;

        if self.total_stft_frames == 0 || self.levels.is_empty() {
            budget.charge(1)?;
            return Ok(SpectrogramQueryResult {
                start_frame: s,
                end_frame: e,
                low_bin,
                high_bin,
                mip_level: 0,
                stride: 1,
                width: 0,
                height: 0,
                tiles: Vec::new(),
                summary: Vec::new(),
            });
        }

        let (stft_start, stft_end) = dirty_stft_frame_bounds_u64(
            s,
            e,
            self.config.n_fft as u64,
            self.config.hop_length as u64,
            self.total_stft_frames,
        )?;
        if stft_start >= stft_end {
            budget.charge(1)?;
            return Ok(SpectrogramQueryResult {
                start_frame: s,
                end_frame: e,
                low_bin,
                high_bin,
                mip_level: 0,
                stride: 1,
                width: 0,
                height: 0,
                tiles: Vec::new(),
                summary: Vec::new(),
            });
        }

        let stft_span = stft_end - stft_start;
        let target_stride = (stft_span / (max_width as u64)).max(1);
        let mip = select_mip_level_u64(target_stride, self.levels.len() as u64)?;
        let level = mip.level as usize;
        let stride = mip.stride;

        let grid_frames_l = self.total_stft_frames.div_ceil(stride);
        let col_start = (stft_start / stride).min(grid_frames_l - 1) as usize;
        let col_end = ((stft_end - 1) / stride + 1).min(grid_frames_l) as usize;
        let col_span = col_end - col_start;
        let bin_span = high_bin - low_bin;

        let out_w = col_span.min(max_width);
        let out_h = bin_span.min(max_height);

        let tx_lo = col_start / self.config.tile_frames;
        let tx_hi = col_end.div_ceil(self.config.tile_frames);
        let ty_lo = low_bin / self.config.tile_bins;
        let ty_hi = high_bin.div_ceil(self.config.tile_bins);

        let tile_grid_count = validate_tile_budget_u64(
            (tx_hi - tx_lo) as u64,
            (ty_hi - ty_lo) as u64,
            0,
        )?
        .tiles;

        let level_slice = &self.levels[level];
        let mut cloned_tile_cells = 0_u64;
        for tx in tx_lo..tx_hi {
            for ty in ty_lo..ty_hi {
                let idx = tx * self.tiles_y + ty;
                cloned_tile_cells = cloned_tile_cells
                    .checked_add(level_slice[idx].cells.len() as u64)
                    .ok_or(PeaksError::ArithmeticOverflow {
                        context: "cloned tile cells",
                    })?;
            }
        }
        let summary_count = (out_w as u64)
            .checked_mul(out_h as u64)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "spectrogram query summary count",
            })?;
        let total_out_cells = cloned_tile_cells
            .checked_add(summary_count)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "spectrogram query output cells",
            })?;
        let _ = checked_alloc_count(
            total_out_cells,
            std::mem::size_of::<SpectrogramCell>(),
            "spectrogram query output",
        )?;

        let reduction_cells = (col_span as u64)
            .checked_mul(bin_span as u64)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "spectrogram query reduction cells",
            })?;
        let min_work = cloned_tile_cells
            .saturating_add(summary_count)
            .saturating_add(reduction_cells);
        budget.check_available(min_work)?;

        let mut tiles = Vec::with_capacity(tile_grid_count as usize);
        for tx in tx_lo..tx_hi {
            for ty in ty_lo..ty_hi {
                let idx = tx * self.tiles_y + ty;
                let tile = &level_slice[idx];
                budget.charge(tile.cells.len() as u64)?;
                tiles.push(tile.clone());
            }
        }

        let mut summary = Vec::with_capacity(summary_count as usize);
        for ox in 0..out_w {
            let c0 = col_start + (ox * col_span) / out_w;
            let c1 = (col_start + ((ox + 1) * col_span) / out_w).max(c0 + 1);
            for oy in 0..out_h {
                budget.charge(1)?;
                let b0 = low_bin + (oy * bin_span) / out_h;
                let b1 = (low_bin + ((oy + 1) * bin_span) / out_h).max(b0 + 1);
                let cell = reduce_level_region(
                    level_slice,
                    level,
                    self.total_stft_frames,
                    self.tiles_y,
                    self.config.tile_frames,
                    self.config.tile_bins,
                    c0,
                    c1,
                    b0,
                    b1,
                    self.config.db_floor,
                    budget,
                )?;
                summary.push(cell);
            }
        }

        Ok(SpectrogramQueryResult {
            start_frame: s,
            end_frame: e,
            low_bin,
            high_bin,
            mip_level: level,
            stride,
            width: out_w,
            height: out_h,
            tiles,
            summary,
        })
    }

    fn validate_dirty_range(&self, start_frame: u64, len: usize) -> Result<u64, PeaksError> {
        if len == 0 {
            return Err(PeaksError::InvalidParameter {
                field: "samples",
                reason: "dirty range length must be >= 1".to_string(),
            });
        }
        if len > MAX_CHUNK_FRAMES {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_CHUNK_FRAMES",
                actual: len as u64,
                max: MAX_CHUNK_FRAMES as u64,
            });
        }
        let end_frame = start_frame
            .checked_add(len as u64)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "dirty range end",
            })?;
        let _ = validate_frame_range_u64(start_frame, end_frame, self.samples.len() as u64)?;
        Ok(end_frame)
    }

    fn apply_push_clean(
        &mut self,
        clean: Vec<f32>,
        _next_total: u64,
        old_stft: u64,
        new_stft: u64,
        new_layout: TileLayout,
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let stft_new_frames = new_stft - old_stft;
        if stft_new_frames == 0 {
            self.samples.extend(clean);
            self.total_stft_frames = new_stft;
            self.total_tiles = new_layout.total_tiles;
            return Ok(());
        }

        let read_virtual = |idx: u64| -> f32 {
            let i = idx as usize;
            if i < self.samples.len() {
                self.samples[i]
            } else {
                clean[i - self.samples.len()]
            }
        };

        let new_l0_cells = compute_stft_cells_for_range(
            &self.config,
            old_stft,
            new_stft,
            &read_virtual,
            budget,
        )?;

        // Stage ONLY the contiguous dirty column strip per level (zero existing.clone()).
        let staged = stage_dirty_tile_patches(
            &self.levels,
            &new_layout.tiles_x_per_level,
            self.tiles_y,
            self.config.tile_frames,
            self.config.tile_bins,
            new_stft,
            self.freq_bins,
            self.config.db_floor,
            old_stft as usize,
            new_stft as usize,
            new_l0_cells,
            budget,
        )?;

        self.samples.extend(clean);
        self.total_stft_frames = new_stft;
        commit_staged_tile_patches(
            &mut self.levels,
            staged,
            self.tiles_y,
            self.config.tile_frames,
            self.config.tile_bins,
            self.freq_bins,
            self.config.db_floor,
        );
        self.total_tiles = new_layout.total_tiles;
        Ok(())
    }

    fn apply_dirty_clean(
        &mut self,
        start_frame: u64,
        end_frame: u64,
        first_stft: u64,
        last_stft: u64,
        clean: Vec<f32>,
        budget: &mut WorkBudget,
    ) -> Result<(), PeaksError> {
        let dirty_stft_count = last_stft.saturating_sub(first_stft);
        if dirty_stft_count == 0 || self.levels.is_empty() {
            let start_idx = start_frame as usize;
            self.samples[start_idx..start_idx + clean.len()].copy_from_slice(&clean);
            return Ok(());
        }

        let read_virtual = |idx: u64| -> f32 {
            if idx >= start_frame && idx < end_frame {
                clean[(idx - start_frame) as usize]
            } else {
                self.samples[idx as usize]
            }
        };

        let dirty_l0_cells = compute_stft_cells_for_range(
            &self.config,
            first_stft,
            last_stft,
            &read_virtual,
            budget,
        )?;

        let existing_tx_per_level: Vec<usize> = self
            .levels
            .iter()
            .map(|lvl| lvl.len() / self.tiles_y.max(1))
            .collect();

        let staged = stage_dirty_tile_patches(
            &self.levels,
            &existing_tx_per_level,
            self.tiles_y,
            self.config.tile_frames,
            self.config.tile_bins,
            self.total_stft_frames,
            self.freq_bins,
            self.config.db_floor,
            first_stft as usize,
            last_stft as usize,
            dirty_l0_cells,
            budget,
        )?;

        let start_idx = start_frame as usize;
        self.samples[start_idx..start_idx + clean.len()].copy_from_slice(&clean);
        commit_staged_tile_patches(
            &mut self.levels,
            staged,
            self.tiles_y,
            self.config.tile_frames,
            self.config.tile_bins,
            self.freq_bins,
            self.config.db_floor,
        );
        Ok(())
    }
}

struct TileLayout {
    tiles_x_per_level: Vec<usize>,
    total_tiles: usize,
}

struct StagedLevelPatch {
    level: usize,
    col_lo: usize,
    col_hi: usize,
    grid_frames: usize,
    target_tx: usize,
    /// `(col_hi - col_lo) * freq_bins` cells in `[local_col * freq_bins + bin]` order.
    cells: Vec<SpectrogramCell>,
}

fn fft_ops_per_frame(n_fft: u32) -> u64 {
    let nf = n_fft as u64;
    if n_fft.is_power_of_two() {
        let log2_n = (n_fft.trailing_zeros() as u64).max(1);
        // Window multiply + radix-2 butterfly stages.
        nf.saturating_add(nf.saturating_mul(log2_n))
    } else {
        // Bluestein FFT pads to M >= 2*N - 1 power-of-two and executes 3 radix-2 M-point FFTs.
        let min_len = (2_u64 * nf).saturating_sub(1);
        let m = min_len.next_power_of_two();
        let log2_m = (m.trailing_zeros() as u64).max(1);
        nf.saturating_add(3_u64.saturating_mul(m).saturating_mul(log2_m))
            .saturating_add(2_u64.saturating_mul(nf))
    }
}

fn estimate_stft_and_tile_work(
    sample_len: u64,
    first_stft: u64,
    last_stft: u64,
    total_stft_frames: u64,
    n_fft: u32,
    freq_bins: usize,
    num_levels: usize,
) -> u64 {
    let dirty_frames = last_stft.saturating_sub(first_stft);
    if dirty_frames == 0 {
        return sample_len;
    }
    let bins_u64 = freq_bins as u64;
    let per_frame_fft = fft_ops_per_frame(n_fft);
    // Sample canonicalization + per-frame FFT/window + magnitude/dB cells + l0 tile writes.
    let mut total = sample_len
        .saturating_add(dirty_frames.saturating_mul(per_frame_fft))
        .saturating_add(dirty_frames.saturating_mul(bins_u64).saturating_mul(2));

    let mut lo = first_stft;
    let mut hi = last_stft;
    let mut lvl = 1usize;
    while lvl < num_levels.max(1) && lo < total_stft_frames {
        let lo_k = lo >> 1;
        let hi_k = hi.div_ceil(2);
        let cols_k = hi_k.saturating_sub(lo_k);
        total = total.saturating_add(cols_k.saturating_mul(bins_u64));
        lo = lo_k;
        hi = hi_k;
        lvl += 1;
    }
    total
}

fn compute_total_stft_frames(total_source: u64, n_fft: u32, hop_length: u32) -> u64 {
    let nf = n_fft as u64;
    let hop = hop_length as u64;
    if total_source < nf {
        0
    } else {
        1 + (total_source - nf) / hop
    }
}

fn compute_tile_layout(
    total_source_frames: u64,
    total_stft_frames: u64,
    freq_bins: usize,
    tile_frames: usize,
    tile_bins: usize,
    tiles_y: usize,
) -> Result<TileLayout, PeaksError> {
    if total_stft_frames == 0 {
        let _ = checked_alloc_count(
            total_source_frames,
            std::mem::size_of::<f32>(),
            "SpectrogramCache sample buffer",
        )?;
        return Ok(TileLayout {
            tiles_x_per_level: Vec::new(),
            total_tiles: 0,
        });
    }
    let mut tiles_x_per_level = Vec::new();
    let mut total_tiles_u64 = 0_u64;
    let mut total_cells_u64 = 0_u64;

    for lvl in 0..MAX_LEVELS {
        let stride = 1_u64 << lvl;
        let grid_frames = total_stft_frames.div_ceil(stride);
        let tiles_x = grid_frames.div_ceil(tile_frames as u64);
        let checked = validate_tile_budget_u64(tiles_x, tiles_y as u64, total_tiles_u64)?;
        total_tiles_u64 = checked.tiles;
        tiles_x_per_level.push(tiles_x as usize);

        let level_cells = grid_frames
            .checked_mul(freq_bins as u64)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "spectrogram level cell count",
            })?;
        total_cells_u64 = total_cells_u64
            .checked_add(level_cells)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "spectrogram total cell count",
            })?;

        let _ = tile_bins;
        if grid_frames <= 1 {
            break;
        }
    }

    let sample_bytes = total_source_frames
        .checked_mul(std::mem::size_of::<f32>() as u64)
        .ok_or(PeaksError::ArithmeticOverflow {
            context: "SpectrogramCache sample bytes",
        })?;
    let cell_bytes = total_cells_u64
        .checked_mul(std::mem::size_of::<SpectrogramCell>() as u64)
        .ok_or(PeaksError::ArithmeticOverflow {
            context: "SpectrogramCache tile cell bytes",
        })?;
    let cumulative_bytes = sample_bytes
        .checked_add(cell_bytes)
        .ok_or(PeaksError::ArithmeticOverflow {
            context: "SpectrogramCache cumulative bytes",
        })?;
    let _ = checked_alloc_count(cumulative_bytes, 1, "SpectrogramCache cumulative memory")?;

    let total_tiles = usize::try_from(total_tiles_u64).map_err(|_| PeaksError::LimitExceeded {
        limit: "MAX_TILES",
        actual: total_tiles_u64,
        max: MAX_TILES as u64,
    })?;
    Ok(TileLayout {
        tiles_x_per_level,
        total_tiles,
    })
}

fn col_frame_count(col: usize, level: usize, total_stft_frames: u64) -> u64 {
    let stride = 1_u64 << level;
    let start = (col as u64) << level;
    if start >= total_stft_frames {
        0
    } else {
        (total_stft_frames - start).min(stride)
    }
}

#[allow(clippy::too_many_arguments)]
fn stage_dirty_tile_patches(
    existing_levels: &[Vec<SpectrogramTile>],
    target_tx_per_level: &[usize],
    tiles_y: usize,
    tile_frames: usize,
    tile_bins: usize,
    total_stft_frames: u64,
    freq_bins: usize,
    db_floor: f32,
    dirty_l0_start: usize,
    dirty_l0_end: usize,
    l0_cells: Vec<SpectrogramCell>,
    budget: &mut WorkBudget,
) -> Result<Vec<StagedLevelPatch>, PeaksError> {
    let num_levels = target_tx_per_level.len();
    let mut staged: Vec<StagedLevelPatch> = Vec::with_capacity(num_levels);
    if num_levels == 0 {
        return Ok(staged);
    }

    // Account for writing the level-0 dirty strip into tiles during commit.
    let l0_write_cost = (dirty_l0_end - dirty_l0_start) as u64 * (freq_bins as u64);
    budget.charge(l0_write_cost)?;

    staged.push(StagedLevelPatch {
        level: 0,
        col_lo: dirty_l0_start,
        col_hi: dirty_l0_end,
        grid_frames: total_stft_frames as usize,
        target_tx: target_tx_per_level[0],
        cells: l0_cells,
    });

    let mut lo_col = dirty_l0_start;
    let mut hi_col = dirty_l0_end;
    for (lvl, &target_tx) in target_tx_per_level.iter().enumerate().skip(1) {
        let lo_k = lo_col >> 1;
        let hi_k = hi_col.div_ceil(2);
        let stride_k = 1_u64 << lvl;
        let grid_frames_k = total_stft_frames.div_ceil(stride_k) as usize;
        let prev_grid_frames = total_stft_frames.div_ceil(1_u64 << (lvl - 1)) as usize;

        let prev_patch = &staged[lvl - 1];
        let prev_col_lo = prev_patch.col_lo;
        let prev_col_hi = prev_patch.col_hi;

        let read_prev_cell = |col: usize, bin: usize| -> SpectrogramCell {
            if col >= prev_col_lo && col < prev_col_hi {
                prev_patch.cells[(col - prev_col_lo) * freq_bins + bin]
            } else {
                let tx = col / tile_frames;
                let lc = col % tile_frames;
                let ty = bin / tile_bins;
                let lb = bin % tile_bins;
                let tile = &existing_levels[lvl - 1][tx * tiles_y + ty];
                tile.cells[lc * tile.height + lb]
            }
        };

        let mut cells_k = Vec::with_capacity((hi_k - lo_k) * freq_bins);
        for col_k in lo_k..hi_k {
            let c0 = col_k * 2;
            let c1 = (c0 + 1 < prev_grid_frames).then_some(c0 + 1);
            let w0 = col_frame_count(c0, lvl - 1, total_stft_frames);
            let w1 = c1.map(|col1| col_frame_count(col1, lvl - 1, total_stft_frames));

            for bin in 0..freq_bins {
                budget.charge(1)?;
                let cell0 = read_prev_cell(c0, bin);
                let cell = match (c1, w1) {
                    (Some(col1), Some(weight1)) => {
                        let cell1 = read_prev_cell(col1, bin);
                        combine_two_cells_weighted(cell0, w0, cell1, weight1, db_floor)?
                    }
                    _ => cell0,
                };
                cells_k.push(cell);
            }
        }

        staged.push(StagedLevelPatch {
            level: lvl,
            col_lo: lo_k,
            col_hi: hi_k,
            grid_frames: grid_frames_k,
            target_tx,
            cells: cells_k,
        });
        lo_col = lo_k;
        hi_col = hi_k;
    }

    let _ = MAX_SOURCE_FRAMES;
    Ok(staged)
}

fn commit_staged_tile_patches(
    levels: &mut Vec<Vec<SpectrogramTile>>,
    staged: Vec<StagedLevelPatch>,
    tiles_y: usize,
    tile_frames: usize,
    tile_bins: usize,
    freq_bins: usize,
    db_floor: f32,
) {
    let zero_cell = SpectrogramCell {
        mag_min: 0.0,
        mag_max: 0.0,
        mag_rms: 0.0,
        db_max: db_floor,
    };

    for patch in staged {
        while levels.len() <= patch.level {
            levels.push(Vec::new());
        }
        let target = &mut levels[patch.level];
        let stride = 1_u64 << patch.level;
        let existing_tx = target.len() / tiles_y.max(1);

        if existing_tx > 0 {
            let tail_tx = existing_tx - 1;
            let new_w = (patch.grid_frames - tail_tx * tile_frames).min(tile_frames);
            for ty in 0..tiles_y {
                let tile = &mut target[tail_tx * tiles_y + ty];
                if tile.width != new_w {
                    tile.width = new_w;
                    tile.cells.resize(new_w * tile.height, zero_cell);
                }
            }
        }

        for tx in existing_tx..patch.target_tx {
            let col_start = tx * tile_frames;
            let width = (patch.grid_frames - col_start).min(tile_frames);
            for ty in 0..tiles_y {
                let bin_offset = ty * tile_bins;
                let height = (freq_bins - bin_offset).min(tile_bins);
                target.push(SpectrogramTile {
                    level: patch.level,
                    tile_x: tx,
                    tile_y: ty,
                    stride,
                    frame_offset: (col_start as u64) * stride,
                    bin_offset,
                    width,
                    height,
                    cells: vec![zero_cell; width * height],
                });
            }
        }

        for col in patch.col_lo..patch.col_hi {
            let tx = col / tile_frames;
            let local_col = col % tile_frames;
            let src_base = (col - patch.col_lo) * freq_bins;
            for ty in 0..tiles_y {
                let tile = &mut target[tx * tiles_y + ty];
                let h = tile.height;
                let bin_off = tile.bin_offset;
                tile.cells[local_col * h..local_col * h + h]
                    .copy_from_slice(&patch.cells[src_base + bin_off..src_base + bin_off + h]);
            }
        }
    }
}

fn compute_stft_cells_for_range<F>(
    config: &SpectrogramConfig,
    first_stft: u64,
    last_stft: u64,
    read_sample: &F,
    budget: &mut WorkBudget,
) -> Result<Vec<SpectrogramCell>, PeaksError>
where
    F: Fn(u64) -> f32,
{
    let nf = config.n_fft as u64;
    let hop = config.hop_length as u64;
    let bins = config.freq_bins();
    let total_frames = (last_stft - first_stft) as usize;
    let out_count = (total_frames as u64)
        .checked_mul(bins as u64)
        .ok_or(PeaksError::ArithmeticOverflow {
            context: "STFT output cell count",
        })?;
    let alloc_cells = checked_alloc_count(
        out_count,
        std::mem::size_of::<SpectrogramCell>(),
        "STFT dirty cells",
    )?;
    let mut cells = Vec::with_capacity(alloc_cells);

    let floats_per_frame = bins * 2;
    let max_frames_by_out = (DSP_STFT_MAX_SAMPLES / floats_per_frame).max(1);
    let max_frames_by_in = if (DSP_STFT_MAX_SAMPLES as u64) >= nf {
        (((DSP_STFT_MAX_SAMPLES as u64) - nf) / hop + 1) as usize
    } else {
        1
    };
    let batch_cap = max_frames_by_out
        .min(max_frames_by_in)
        .clamp(1, MAX_CHUNK_FRAMES);

    let per_frame_fft_ops = fft_ops_per_frame(config.n_fft);
    let mut cur = first_stft;
    while cur < last_stft {
        let batch_frames = ((last_stft - cur) as usize).min(batch_cap);
        let batch_fft_cost = (batch_frames as u64)
            .checked_mul(per_frame_fft_ops)
            .ok_or(PeaksError::ArithmeticOverflow {
                context: "STFT FFT work cost",
            })?;
        // Charge actual window + radix-2/Bluestein FFT ops BEFORE calling dsp_stft::stft.
        budget.charge(batch_fft_cost)?;

        let sig_start = cur * hop;
        let sig_len = ((batch_frames as u64 - 1) * hop + nf) as usize;
        let mut sig = Vec::with_capacity(sig_len);
        for i in 0..sig_len {
            sig.push(read_sample(sig_start + i as u64));
        }

        let spec = stft(&sig, config.n_fft, config.hop_length, config.window)
            .map_err(|e| PeaksError::StftFailure(e.to_string()))?;

        let expected = batch_frames * bins * 2;
        if spec.len() != expected {
            return Err(PeaksError::StftFailure(format!(
                "unexpected STFT output length {} != {expected}",
                spec.len()
            )));
        }

        for m in 0..batch_frames {
            let frame_off = m * bins * 2;
            for k in 0..bins {
                budget.charge(1)?;
                let re = spec[frame_off + 2 * k] as f64;
                let im = spec[frame_off + 2 * k + 1] as f64;
                let mag_f64 = re.hypot(im);
                if !mag_f64.is_finite() {
                    return Err(PeaksError::StftFailure(
                        "non-finite STFT magnitude".to_string(),
                    ));
                }
                let mag = flush_ftz_f32(mag_f64 as f32)?;
                let db_raw = (20.0 * mag_f64.max(1.0e-12).log10()) as f32;
                let db_max = flush_ftz_f32(db_raw.max(config.db_floor))?;
                cells.push(SpectrogramCell {
                    mag_min: mag,
                    mag_max: mag,
                    mag_rms: mag,
                    db_max,
                });
            }
        }
        cur += batch_frames as u64;
    }

    Ok(cells)
}

fn combine_two_cells_weighted(
    a: SpectrogramCell,
    w_a: u64,
    b: SpectrogramCell,
    w_b: u64,
    db_floor: f32,
) -> Result<SpectrogramCell, PeaksError> {
    let mag_min = a.mag_min.min(b.mag_min);
    let mag_max = a.mag_max.max(b.mag_max);
    let db_max = a.db_max.max(b.db_max).max(db_floor);
    let total_w = w_a.saturating_add(w_b);
    let rms_raw = if total_w == 0 {
        0.0_f32
    } else {
        let a64 = a.mag_rms as f64;
        let b64 = b.mag_rms as f64;
        let sum_sq = a64 * a64 * (w_a as f64) + b64 * b64 * (w_b as f64);
        (sum_sq / (total_w as f64)).sqrt() as f32
    };
    Ok(SpectrogramCell {
        mag_min: flush_ftz_f32(mag_min)?,
        mag_max: flush_ftz_f32(mag_max)?,
        mag_rms: flush_ftz_f32(rms_raw)?,
        db_max: flush_ftz_f32(db_max)?,
    })
}

#[allow(clippy::too_many_arguments)]
fn reduce_level_region(
    level_tiles: &[SpectrogramTile],
    level: usize,
    total_stft_frames: u64,
    tiles_y: usize,
    tile_frames: usize,
    tile_bins: usize,
    col_start: usize,
    col_end: usize,
    bin_start: usize,
    bin_end: usize,
    db_floor: f32,
    budget: &mut WorkBudget,
) -> Result<SpectrogramCell, PeaksError> {
    let mut mag_min = f32::INFINITY;
    let mut mag_max = f32::NEG_INFINITY;
    let mut db_max = db_floor;
    let mut sum_sq = 0.0_f64;
    let mut total_weight = 0_u64;

    for c in col_start..col_end {
        let tx = c / tile_frames;
        let lc = c % tile_frames;
        let col_weight = col_frame_count(c, level, total_stft_frames);
        for b in bin_start..bin_end {
            budget.charge(1)?;
            let ty = b / tile_bins;
            let lb = b % tile_bins;
            let tile = &level_tiles[tx * tiles_y + ty];
            let cell = tile.cells[lc * tile.height + lb];
            mag_min = mag_min.min(cell.mag_min);
            mag_max = mag_max.max(cell.mag_max);
            db_max = db_max.max(cell.db_max);
            let r64 = cell.mag_rms as f64;
            sum_sq += r64 * r64 * (col_weight as f64);
            total_weight = total_weight.saturating_add(col_weight);
        }
    }

    if total_weight == 0 {
        return Err(PeaksError::ZeroDivision {
            context: "reduce_level_region (empty region)",
        });
    }
    let mag_rms = flush_ftz_f32((sum_sq / (total_weight as f64)).sqrt() as f32)?;
    Ok(SpectrogramCell {
        mag_min: flush_ftz_f32(mag_min)?,
        mag_max: flush_ftz_f32(mag_max)?,
        mag_rms,
        db_max: flush_ftz_f32(db_max)?,
    })
}

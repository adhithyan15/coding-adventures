//! # Running the chip and capturing its pins
//!
//! This module is the only place that drives the simulator. It has three jobs:
//!
//! * [`chip`] builds the Tiny Tapeout netlist `build_top(4, 8)`: four GPU lanes of 8 bits, the
//!   product shape of spec section 2.
//! * [`capture`] clocks a [`TopGpu`] and records the `uo_out` byte of every simulator lane after
//!   every clock. That is the monitor's view, one byte per pixel clock.
//! * [`render`] turns a frame number into the [`Frame`]s of the simulator lanes, by one of two
//!   routes that the spec allows:
//!
//!   - **Frame 0 from reset** (the natural run): release reset, clock 420,000 times, and recover
//!     the first frame. This frame carries the start-up exception of spec 4.6.
//!   - **Frame `n >= 1` from the seek point**: `TopGpu::seek` writes the counters to the
//!     pre-roll (`h = 770`, `v = 524`, counter `f = (n - 1) mod 256`), then 420,030 clocks are
//!     captured. The frame counter ticks at `(783, 524)`, so the frame after the seek point
//!     shows `f = n mod 256`. For `n = 256` the shown counter is 0, so the frame tests the wrap
//!     from 255.
//!
//! ## What `seek` promises, and why it is enough here
//!
//! `TopGpu::seek` is documented in `ingotg1-netlist` as a **test shortcut** that writes the
//! `h`, `v` and `f` flip-flops directly and leaves every other flop alone. The shader registers
//! are not cleared per group (spec 2.5), so the chip starts the frame with dirty registers. That
//! is safe because a valid shader defines every register it reads inside the group that reads
//! it, and the 30 pre-roll clocks compute group 0 of line 0 from scratch. The
//! `full_frame_seek_matches_the_natural_run` test checks that claim on the simulator: a frame
//! reached by seek is pixel-identical to the same frame reached by running the chip from reset.

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlError;
use ingotg1_netlist::{build_top, TopGpu, SLOTS};

use crate::recover::{find_frame_start, recover_frame, Frame, RecoverError};
use crate::timing::{FRAME_CLOCKS, SEEK_CAPTURE, SEEK_H, SEEK_LEAD, SEEK_V};

/// Everything that can go wrong in a render, with the layer that failed.
#[derive(Debug)]
pub enum RenderError {
    /// The netlist did not build (should not happen for the product shape).
    Build(String),
    /// The simulator refused a call (an unknown signal, a bad lane, a bad seek).
    Sim(HnlError),
    /// The pins did not describe a legal frame.
    Recover(RecoverError),
    /// A seeked capture's line 0 is not where the seek point puts it: the recovered frame start
    /// is not [`SEEK_LEAD`]. The seek and the pins disagree about the timing.
    SeekAlignment {
        /// The sample index at which the pins put line 0.
        found: usize,
    },
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::Build(msg) => write!(f, "netlist build failed: {msg}"),
            RenderError::Sim(e) => write!(f, "simulator: {e:?}"),
            RenderError::Recover(e) => write!(f, "frame recovery: {e}"),
            RenderError::SeekAlignment { found } => write!(
                f,
                "seeked capture: line 0 starts at sample {found}, expected {SEEK_LEAD}"
            ),
        }
    }
}

impl std::error::Error for RenderError {}

impl From<HnlError> for RenderError {
    fn from(e: HnlError) -> Self {
        RenderError::Sim(e)
    }
}

impl From<RecoverError> for RenderError {
    fn from(e: RecoverError) -> Self {
        RenderError::Recover(e)
    }
}

/// The product chip: `build_top(4, 8)`, the netlist of the whole Ingot-G1 (spec 2 and 3).
pub fn chip() -> Result<Netlist, RenderError> {
    build_top(4, 8).map_err(|e| RenderError::Build(format!("{e:?}")))
}

/// A harness for `netlist` with one ROM image per simulator lane, **in reset**. The ROM images
/// are the rotated images of [`ingotg1_isa::ShaderImage::rom_image`].
pub fn gpu(netlist: &Netlist, roms: &[[u8; SLOTS]]) -> Result<TopGpu, RenderError> {
    Ok(TopGpu::new(netlist, roms)?)
}

/// Clock `clocks` times and record the `uo_out` byte of every simulator lane after each clock.
///
/// `result[lane][i]` is the pins after edge `i + 1` after the last reset or seek. The alignment
/// is the one of `timing`: sample `i` shows canonical clock `i` of the run's first line, so from a
/// reset the first frame starts at sample 0, and from the seek point its line 0 starts at sample
/// [`crate::timing::SEEK_LEAD`].
pub fn capture(gpu: &mut TopGpu, clocks: usize) -> Result<Vec<Vec<u8>>, RenderError> {
    let lanes = gpu.lanes();
    let mut pins = vec![Vec::with_capacity(clocks); lanes];
    for _ in 0..clocks {
        gpu.tick()?;
        for (lane, samples) in pins.iter_mut().enumerate() {
            samples.push(gpu.uo(lane)? as u8);
        }
    }
    Ok(pins)
}

/// Reset the chip (so a dirty one is cleared), release it, and clock `clocks` times.
pub fn capture_from_reset(gpu: &mut TopGpu, clocks: usize) -> Result<Vec<Vec<u8>>, RenderError> {
    gpu.assert_reset()?;
    gpu.release()?;
    capture(gpu, clocks)
}

/// Release the chip from reset and seek to the pre-roll of a frame whose counter shows `shown_f`.
///
/// `TopGpu::new` leaves the chip **in reset**, and `seek` only writes the counters, so the
/// release must come first or the chip stays frozen at its reset values. The counter ticks at
/// (783, 524), so the frame after the seek point shows `shown_f` when the counter holds
/// `shown_f - 1` (mod 256) before the tick.
pub fn seek_before_frame(gpu: &mut TopGpu, shown_f: u8) -> Result<(), RenderError> {
    gpu.release()?;
    gpu.seek(SEEK_H, SEEK_V, u64::from(shown_f.wrapping_sub(1)))?;
    Ok(())
}

/// Seek to the pre-roll of a frame whose counter shows `shown_f`, then clock `clocks` times.
pub fn capture_seeked(
    gpu: &mut TopGpu,
    shown_f: u8,
    clocks: usize,
) -> Result<Vec<Vec<u8>>, RenderError> {
    seek_before_frame(gpu, shown_f)?;
    capture(gpu, clocks)
}

/// Recover the frame of a **seeked** capture of one lane, after checking that the pins put line 0
/// exactly [`SEEK_LEAD`] clocks after the seek point.
///
/// `recover_frame` finds line 0 from the vsync pulse alone, so it would accept a capture whose
/// timing is shifted. For a seeked run the position is known (`h = 770` of the last line), so a
/// different start means the chip or the seek is wrong, and it is an error and not a picture.
pub fn recover_seeked(pins: &[u8]) -> Result<Frame, RenderError> {
    let found = find_frame_start(pins)?;
    if found != SEEK_LEAD {
        return Err(RenderError::SeekAlignment { found });
    }
    Ok(recover_frame(pins)?)
}

/// The frames of the simulator lanes for frame number `n`, one [`Frame`] per lane.
///
/// `n = 0` is the first frame after reset (the start-up exception applies to it). `n >= 1` is
/// reached by seek and shows the counter value `n mod 256`.
pub fn render(gpu: &mut TopGpu, n: u64) -> Result<Vec<Frame>, RenderError> {
    if n == 0 {
        let pins = capture_from_reset(gpu, FRAME_CLOCKS)?;
        pins.iter()
            .map(|lane| recover_frame(lane).map_err(RenderError::from))
            .collect()
    } else {
        let shown = (n % 256) as u8;
        let pins = capture_seeked(gpu, shown, SEEK_CAPTURE)?;
        pins.iter().map(|lane| recover_seeked(lane)).collect()
    }
}

/// `frames` consecutive frames from reset, with no seek: the natural run, one `Vec<Frame>` per
/// frame, each with one [`Frame`] per simulator lane. Used to check the seek shortcut.
pub fn render_consecutive(gpu: &mut TopGpu, frames: usize) -> Result<Vec<Vec<Frame>>, RenderError> {
    let pins = capture_from_reset(gpu, frames * FRAME_CLOCKS)?;
    (0..frames)
        .map(|k| {
            pins.iter()
                .map(|lane| recover_frame(&lane[k * FRAME_CLOCKS..]).map_err(RenderError::from))
                .collect()
        })
        .collect()
}

/// The flip-flop indices (in `flop_names()` order) of the bus `net` inside instance `inst`,
/// least significant bit first. The builder names bit `n` of that bus `{inst}_u_{net}_{n}`
/// (the same naming `TopGpu::seek` relies on), so the bits are sorted by that `n`.
pub fn bus_flops(gpu: &TopGpu, inst: &str, net: &str) -> Vec<usize> {
    let prefix = format!("{inst}_u_{net}_");
    let mut bits: Vec<(usize, usize)> = gpu
        .sim()
        .flop_names()
        .iter()
        .enumerate()
        .filter_map(|(i, name)| {
            let bit: usize = name.strip_prefix(&prefix)?.parse().ok()?;
            Some((bit, i))
        })
        .collect();
    bits.sort_unstable();
    bits.into_iter().map(|(_, i)| i).collect()
}

/// The value of lane `lane` of the flip-flops at `indices`, least significant bit first.
pub fn flop_value(gpu: &TopGpu, indices: &[usize], lane: usize) -> u64 {
    let state = gpu.sim().state();
    indices.iter().enumerate().fold(0u64, |acc, (bit, &i)| {
        acc | (((state[i] >> lane) & 1) << bit)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each layer's error converts into `RenderError` and names its layer when printed.
    #[test]
    fn the_errors_convert_and_name_their_layer() {
        let sim: RenderError = HnlError::BadLane("lane 9".into()).into();
        assert!(matches!(sim, RenderError::Sim(_)));
        assert!(sim.to_string().starts_with("simulator:"), "{sim}");
        let rec: RenderError = RecoverError::NoVsync.into();
        assert!(matches!(rec, RenderError::Recover(_)));
        assert_eq!(
            rec.to_string(),
            "frame recovery: no vsync pulse in the capture"
        );
        let build = RenderError::Build("no room".into());
        assert_eq!(build.to_string(), "netlist build failed: no room");
        let shifted = RenderError::SeekAlignment { found: 31 };
        assert!(shifted.to_string().contains("31"), "{shifted}");
        assert!(shifted.to_string().contains("30"), "{shifted}");
        let as_error: &dyn std::error::Error = &build;
        assert!(as_error.source().is_none());
    }
}

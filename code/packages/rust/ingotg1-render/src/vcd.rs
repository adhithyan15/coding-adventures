//! # A VCD waveform of one group, and of the hsync pulse
//!
//! A waveform shows **why** a pixel has the colour it has. This module writes a VCD (IEEE 1364
//! value change dump, through `vcd-writer`) of the two places the chip is most often wrong:
//!
//! * **One group, around its slot 0.** Group 20 (screen columns 320..335, shader columns
//!   80..83) starts at canonical clock `h = 320` of line 0. The window is the 20 clocks from
//!   `h = 312`, so 8 clocks show the group before it starts and 12 show it running.
//! * **The hsync pulse.** The pulse of line 0 starts at `h = 656`. The window is the 20 clocks
//!   from `h = 644`, so 12 clocks precede the pulse and 8 show it.
//!
//! Both windows come from one run, started the way [`crate::chip::render`] starts the same frame:
//! for frame 0 (`from_reset`) the chip is reset and released, so the trace is the PPM's frame 0
//! with its start-up exception; for any other frame the trace seeks to the pre-roll. Either way
//! it clocks through the first line and records the windows only.
//!
//! ## What each signal is
//!
//! | VCD name | width | source (the same clock for every signal) |
//! |---|---:|---|
//! | `uo_out` | 8 | the pins: the Tiny VGA byte |
//! | `hsync_n`, `vsync_n` | 1 | `uo_out` bits 7 and 3 |
//! | `colour` | 6 | the colour `C = RRGGBB` read from the pins |
//! | `uio_out` | 8 | `rom_addr` (bits 3..0), `grp` (bit 4), `frm` (bit 5) |
//! | `rom_byte` | 8 | the shader byte the ROM answers at `rom_addr` (`ui_in`) |
//! | `h`, `v` | 10 | the timing brick's counters (flip-flops, inside the chip) |
//! | `t` | 4 | `h[3:0]`, the slot number (spec 4.6) |
//! | `f` | 8 | the frame counter (flip-flops, inside the glue) |
//!
//! The internal counters and the pins are read **after the same edge**, so the waveform shows
//! the registered delay honestly: `colour` lags `h` by the one output register (spec 4.6).
//!
//! The time unit is one pixel clock. The timescale is `1 ns` and each clock is 40 ns (the
//! 25 MHz of spec 4.1), so `#40` in the file is the second clock.

use ingotg1_netlist::{pin, TopGpu, SLOTS};
use vcd_writer::VcdWriter;

use crate::chip::{bus_flops, flop_value, seek_before_frame, RenderError};
use crate::colour::colour_of_pins;
use crate::timing::{HSYNC_OFFSET, SEEK_LEAD};

/// The group whose waveform is traced: group 20, screen columns 320..335.
pub const TRACED_GROUP: usize = 20;
/// Clocks in each window.
pub const WINDOW_CLOCKS: usize = 20;
/// Canonical clock of line 0 at which the group window starts: 8 clocks before `h = 16 x 20`.
pub const GROUP_WINDOW_START: usize = 16 * TRACED_GROUP - 8;
/// Canonical clock of line 0 at which the hsync window starts: 12 clocks before `h = 656`.
pub const HSYNC_WINDOW_START: usize = HSYNC_OFFSET - 12;

/// The clocks before line 0 in a trace: [`SEEK_LEAD`] after a seek, none from reset.
fn lead_of(from_reset: bool) -> usize {
    if from_reset {
        0
    } else {
        SEEK_LEAD
    }
}

/// The clock within the capture of canonical clock `c` of line 0 (line 0 starts at `lead`).
fn sample_of(lead: usize, c: usize) -> usize {
    lead + c
}

/// True when capture sample `i` is inside one of the two windows.
fn in_window(lead: usize, i: usize) -> bool {
    [GROUP_WINDOW_START, HSYNC_WINDOW_START]
        .iter()
        .any(|&start| i >= sample_of(lead, start) && i < sample_of(lead, start + WINDOW_CLOCKS))
}

/// The VCD text of the two windows of frame `shown_f` in simulator lane `lane`, whose ROM is
/// `rom` (the rotated image, as the lane was built with).
///
/// With `from_reset` the chip is reset and released first and the trace is the natural first
/// frame after reset (what `render` shows for frame 0, start-up exception included); the
/// timestamps then count from the first clock after reset. Otherwise the trace seeks to the
/// pre-roll of frame `shown_f` and the timestamps count from the seek point, so line 0 starts
/// [`SEEK_LEAD`] clocks in.
pub fn group_trace(
    gpu: &mut TopGpu,
    lane: usize,
    rom: &[u8; SLOTS],
    shown_f: u8,
    from_reset: bool,
) -> Result<String, RenderError> {
    let lead = lead_of(from_reset);
    if from_reset {
        gpu.assert_reset()?;
        gpu.release()?;
    } else {
        seek_before_frame(gpu, shown_f)?;
    }
    let h_bus = bus_flops(gpu, "u_vga", "h");
    let v_bus = bus_flops(gpu, "u_vga", "v");
    let f_bus = bus_flops(gpu, "u_lead", "f");

    let mut w = VcdWriter::new("1 ns");
    w.open_scope("ingotg1_top");
    let ids = [
        ("uo_out", 8),
        ("hsync_n", 1),
        ("vsync_n", 1),
        ("colour", 6),
        ("uio_out", 8),
        ("rom_byte", 8),
        ("h", 10),
        ("v", 10),
        ("t", 4),
        ("f", 8),
    ]
    .map(|(name, width)| w.declare(name, width, "wire"));
    w.close_scope();
    w.end_definitions();

    let end = sample_of(lead, HSYNC_WINDOW_START + WINDOW_CLOCKS);
    for i in 0..end {
        gpu.tick()?;
        if !in_window(lead, i) {
            continue;
        }
        let uo = gpu.uo(lane)? as u8;
        let uio = gpu.pins(pin::UIO_OUT, lane)?;
        let rom_byte = u64::from(rom[(uio & 0xF) as usize]);
        let h = flop_value(gpu, &h_bus, lane);
        let v = flop_value(gpu, &v_bus, lane);
        let f = flop_value(gpu, &f_bus, lane);
        let colour = colour_of_pins(uo);
        let values: [i64; 10] = [
            i64::from(uo),
            i64::from((uo >> 7) & 1),
            i64::from((uo >> 3) & 1),
            i64::from(colour),
            uio as i64,
            rom_byte as i64,
            h as i64,
            v as i64,
            (h & 0xF) as i64,
            f as i64,
        ];
        let time = 40 * i as u64;
        for (id, value) in ids.iter().zip(values) {
            w.value_change_at(time, id, value);
        }
    }
    Ok(w.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The windows are the ones the module doc describes: 8 clocks before the group, and 12
    /// before the pulse.
    #[test]
    fn the_windows_are_where_the_docs_say() {
        assert_eq!(GROUP_WINDOW_START, 312);
        assert_eq!(HSYNC_WINDOW_START, 644);
        for lead in [0, SEEK_LEAD] {
            assert!(in_window(lead, sample_of(lead, 312)));
            assert!(!in_window(lead, sample_of(lead, 311)));
            assert!(in_window(lead, sample_of(lead, 644 + 19)));
            assert!(!in_window(lead, sample_of(lead, 644 + 20)));
        }
        assert_eq!(lead_of(true), 0);
        assert_eq!(lead_of(false), 30);
    }
}

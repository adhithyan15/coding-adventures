//! # Timing at the pins (obligation P6d, GPU00 section 7.5 T-d)
//!
//! The brick proofs (P6a, P6c) and the glue proofs (P6b) are about *pieces*: next-state functions
//! and decode functions on cuts. None of them says what the **pins of the whole chip** do, clock
//! after clock, from reset. P6d does: it simulates the chip from reset for two frames (840,000
//! clocks) and the first two lines of a third, and compares **every pin on every clock** with this
//! file, which is the contract of section 7.5 written as plain integer code that shares no table or
//! function with the netlist generators (the pin order of the colour is written out below, from the spec, and
//! a test compares it with the generator's).
//!
//! ```text
//!   spec (this file, integers)                    chip (ingotg1-netlist, simulated)
//!   ---------------------------                   ---------------------------------
//!   clock c = 0, 1, ...                           from reset, rst_n released, 8 shaders at once
//!   h = c % 800   v = (c / 800) % 525             (one simulator lane per golden shader)
//!        |                                                |
//!        +--> expected pins  ----- compared ------<-------+   uo_out, uio_out, uio_oe, every clock
//! ```
//!
//! ## What the spec says of each pin (after edge `c`, the chip shows canonical cycle `c`)
//!
//! | pin | value |
//! |---|---|
//! | `hsync_n` (`uo_out[7]`) | low exactly for `h` in 656..752 (96 clocks per line) |
//! | `vsync_n` (`uo_out[3]`) | low exactly for `v` in 490..492 (two whole lines) |
//! | colour (`uo_out` R1 G1 B1 R0 G0 B0) | `0` outside `h < 640 and v < 480`; inside, the closed form of the golden shader the simulator lane runs (GPU00 section 8), at `x = h / 4`, `y = v / 2` and the frame number `f` |
//! | `rom_addr` (`uio_out[3:0]`, before edge `c`) | `h mod 16` |
//! | `grp` (`uio_out[4]`) | high exactly when `h mod 16 = 0` and `c > 0` |
//! | `frm` (`uio_out[5]`) | high exactly at `(h, v) = (784, 524)` |
//! | `uio_out[7:6]`, `uio_oe` | `0`, and the constant `0x3F` |
//! | the reset image, before the first edge | `uo_out = 0x88` (sync pins high, colour 0), `uio_out = 0` |
//!
//! ## The two frames, `hold` and `f`
//!
//! `f` increments at `(h, v) = (783, 524)` unless `hold` is high (the pin `uio_in[6]` through a
//! two-flop synchroniser). `f` is therefore **not periodic over one frame**: the run is made with
//! `hold = 0` through frame 0, so `f` becomes 1 for frame 1, and `hold = 1` from the first clock of
//! frame 1, so that the tick at the end of frame 1 does not happen and the first two lines of
//! frame 2 still show `f = 1`. A shader that moves with `f` (S5) shows both: a chip that ignores
//! `hold`, or reads it from the wrong pin, shows `f = 2` there.
//!
//! **Orbit closure** applies to `(h, v)` only: the brick's counters at clock 420,000 and at clock
//! 840,000 are the counters at clock 0, `(0, 0)`, and are read off the simulated flops.
//!
//! ## The start-up exception
//!
//! The 32 clocks after reset are excluded from the **colour** comparison, and only those: group 0
//! of line 0 is computed in a pre-roll that does not exist after reset, and group 1 runs its slot 0
//! as the reset no-op (GPU00 4.5). Every other pin is compared from clock 0.
//!
//! ## What this is, and is not
//!
//! A simulation of one run is a **`tested`** result: it is not a bounded model check (the engine's
//! `MAX_BMC_DEPTH` is 32), not an enumeration, and says nothing about a ROM other than the eight
//! goldens, an input other than `hold`, or a run longer than 3 frames. The receipt line binds the
//! chip's hash, this file's hash and a SHA-256 of the whole pin trace, so a different chip or a
//! different spec cannot keep the line.

use coding_adventures_sha256::Sha256Hasher;
use gate_netlist_format::Netlist;
use ingotg1_isa::reference::{closed_form, Golden};
use ingotg1_netlist::TopGpu;

/// The colour bit (index into `RRGGBB`, `c[5]` = R1) on each `uo_out` pin, written out from GPU00 section 5
/// and **not** imported from the netlist generator: `uo_out[0] = R1 = c[5]`, `[1] = G1 = c[3]`, `[2] = B1 =
/// c[1]`, `[3] = vsync_n`, `[4] = R0 = c[4]`, `[5] = G0 = c[2]`, `[6] = B0 = c[0]`, `[7] = hsync_n`.
/// A test (`tests/structure.rs`) asserts it equals `ingotg1_netlist::UO_COLOUR_BIT`.
pub const SPEC_UO_COLOUR_BIT: [Option<usize>; 8] = [
    Some(5),
    Some(3),
    Some(1),
    None,
    Some(4),
    Some(2),
    Some(0),
    None,
];

/// Clocks of a line.
pub const LINE: u64 = 800;
/// Clocks of a frame: 800 x 525.
pub const FRAME: u64 = 420_000;
/// The clocks simulated: two frames and two lines.
pub const CLOCKS: u64 = 2 * FRAME + 2 * LINE;
/// The colour is not compared for the first 32 clocks (see the module documentation).
pub const START_UP: u64 = 32;

/// The first mismatch between the chip and the spec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    /// The clock, counted from the release of reset.
    pub clock: u64,
    /// What differed.
    pub what: String,
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "clock {}: {}", self.clock, self.what)
    }
}

/// What a clean run observed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// Clocks simulated.
    pub clocks: u64,
    /// Simulator lanes (golden shaders) compared.
    pub shaders: usize,
    /// Clocks with `hsync_n` low.
    pub hsync_low: u64,
    /// Clocks with `vsync_n` low.
    pub vsync_low: u64,
    /// Clocks with `frm` high.
    pub frm_high: u64,
    /// Colour comparisons made (shader lanes times clocks from the end of the start-up).
    pub colours: u64,
    /// The frame counter `f`, read off the flops at clocks 0, `FRAME`, `2 * FRAME` and `CLOCKS`
    /// (the spec says [`f_of_frame`] of the frame that clock begins).
    pub f_read: [u64; 4],
    /// The SHA-256 of the pin trace: per clock, `uio_out` before the edge and `uo_out` of every
    /// lane after it.
    pub trace: String,
}

/// `hsync_n` is low exactly for `h` in 656..752: 16 clocks of front porch after the 640 visible
/// ones, then a 96-clock pulse, then 48 of back porch.
pub fn hsync_low(h: u64) -> bool {
    (656..752).contains(&h)
}

/// `vsync_n` is low exactly on lines 490 and 491: 10 lines of front porch after the 480 visible
/// ones, a 2-line pulse, then 33 lines of back porch.
pub fn vsync_low(v: u64) -> bool {
    (490..492).contains(&v)
}

/// The visible window: 640 clocks on 480 lines.
pub fn visible(h: u64, v: u64) -> bool {
    h < 640 && v < 480
}

/// The frame counter the spec expects in frame `frame` (see the module documentation).
pub fn f_of_frame(frame: u64) -> u8 {
    u8::from(frame >= 1)
}

/// The colour pins `RRGGBB` out of a `uo_out` word.
fn colour_of(uo: u64) -> u8 {
    let mut c = 0u8;
    for (i, bit) in SPEC_UO_COLOUR_BIT.iter().enumerate() {
        if let Some(bit) = bit {
            c |= (((uo >> i) & 1) as u8) << bit;
        }
    }
    c
}

/// The value of the flops named `<prefix><bit>` of simulator lane 0, and how many there are.
fn read_flops(gpu: &TopGpu, prefix: &str) -> (u64, usize) {
    let names = gpu.sim().flop_names();
    let state = gpu.sim().state();
    let mut count = 0;
    let mut value = 0u64;
    for (n, w) in names.iter().zip(&state) {
        if let Some(bit) = n.strip_prefix(prefix).and_then(|b| b.parse::<u32>().ok()) {
            count += 1;
            value |= (w & 1) << bit;
        }
    }
    (value, count)
}

/// `(h, v)` of the counters of simulator lane 0, read off the flops.
fn counters(gpu: &TopGpu) -> Result<(u64, u64), String> {
    let (h, nh) = read_flops(gpu, "u_vga_u_h_");
    let (v, nv) = read_flops(gpu, "u_vga_u_v_");
    if nh != 10 || nv != 10 {
        return Err("the counters h and v are not found in the simulator".into());
    }
    Ok((h, v))
}

/// The frame counter `f` of simulator lane 0, read off the eight flops `u_lead_u_f_<n>`.
fn frame_counter(gpu: &TopGpu) -> Result<u64, String> {
    let (f, n) = read_flops(gpu, "u_lead_u_f_");
    if n != 8 {
        return Err("the frame counter f is not found in the simulator".into());
    }
    Ok(f)
}

/// Run the chip `nl` from reset against the spec. `Err` is the first mismatch (or a simulator
/// error, as a mismatch at the clock it happened).
pub fn run(nl: &Netlist) -> Result<Run, Mismatch> {
    let fail = |clock: u64, what: String| Mismatch { clock, what };
    let roms: Vec<[u8; 16]> = Golden::ALL.iter().map(|g| g.image().rom_image()).collect();
    fn sim<E: std::fmt::Debug>(clock: u64, e: E) -> Mismatch {
        Mismatch {
            clock,
            what: format!("simulator: {e:?}"),
        }
    }
    let mut gpu = TopGpu::new(nl, &roms).map_err(|e| sim(0, e))?;
    gpu.release().map_err(|e| sim(0, e))?;
    let mut hasher = Sha256Hasher::new();
    let mut run = Run {
        clocks: CLOCKS,
        shaders: roms.len(),
        hsync_low: 0,
        vsync_low: 0,
        frm_high: 0,
        colours: 0,
        f_read: [0; 4],
        trace: String::new(),
    };
    // The reset image, before the first edge.
    let uo0 = gpu.uo(0).map_err(|e| sim(0, e))?;
    if uo0 != 0x88 {
        return Err(fail(
            0,
            format!("the reset image of uo_out is {uo0:#04x}, not 0x88"),
        ));
    }
    if counters(&gpu).map_err(|e| fail(0, e))? != (0, 0) {
        return Err(fail(0, "the counters are not (0, 0) after reset".into()));
    }
    for c in 0..CLOCKS {
        let (h, v, frame) = (c % LINE, (c / LINE) % 525, c / FRAME);
        if c == FRAME {
            // hold = 1 from the first clock of frame 1.
            gpu.set_hold(true).map_err(|e| sim(c, e))?;
        }
        if c == 0 || c == FRAME || c == 2 * FRAME {
            let f = frame_counter(&gpu).map_err(|e| fail(c, e))?;
            if f != u64::from(f_of_frame(frame)) {
                return Err(fail(
                    c,
                    format!(
                        "f is {f} at the start of frame {frame}, the spec says {}",
                        f_of_frame(frame)
                    ),
                ));
            }
            run.f_read[(c / FRAME) as usize] = f;
            let hv = counters(&gpu).map_err(|e| fail(c, e))?;
            if hv != (0, 0) {
                return Err(fail(
                    c,
                    format!("orbit closure: (h, v) = {hv:?}, not (0, 0)"),
                ));
            }
        }
        // Before the edge the chip is in canonical cycle c: the strobes are functions of it.
        let u = gpu.pins("uio_out", 0).map_err(|e| sim(c, e))?;
        let oe = gpu.pins("uio_oe", 0).map_err(|e| sim(c, e))?;
        hasher.update(&[u as u8]);
        let want_u = (h % 16)
            | (u64::from(h % 16 == 0 && c > 0) << 4)
            | (u64::from(h == 784 && v == 524) << 5);
        if u != want_u {
            return Err(fail(
                c,
                format!("uio_out is {u:#04x}, the spec says {want_u:#04x}"),
            ));
        }
        if oe != 0x3F {
            return Err(fail(c, format!("uio_oe is {oe:#04x}, not 0x3F")));
        }
        run.frm_high += (u >> 5) & 1;
        gpu.tick().map_err(|e| sim(c, e))?;
        // After the edge the pins show cycle c.
        let in_window = visible(h, v);
        for lane in 0..roms.len() {
            let uo = gpu.uo(lane).map_err(|e| sim(c, e))?;
            hasher.update(&[uo as u8]);
            let hs_low = hsync_low(h);
            let vs_low = vsync_low(v);
            if ((uo >> 7) & 1 == 0) != hs_low {
                return Err(fail(
                    c,
                    format!("lane {lane}: hsync_n is {} at h = {h}", uo >> 7 & 1),
                ));
            }
            if ((uo >> 3) & 1 == 0) != vs_low {
                return Err(fail(
                    c,
                    format!("lane {lane}: vsync_n is {} at v = {v}", uo >> 3 & 1),
                ));
            }
            if lane == 0 {
                run.hsync_low += u64::from(hs_low);
                run.vsync_low += u64::from(vs_low);
            }
            if c >= START_UP {
                let want = if in_window {
                    closed_form(
                        Golden::ALL[lane],
                        (h / 4) as u8,
                        (v / 2) as u8,
                        f_of_frame(frame),
                    )
                } else {
                    0
                };
                let got = colour_of(uo);
                if got != want {
                    return Err(fail(
                        c,
                        format!(
                            "lane {lane}: colour {got:#04x}, the spec says {want:#04x} (h = {h}, v = {v}, f = {})",
                            f_of_frame(frame)
                        ),
                    ));
                }
                run.colours += 1;
            }
        }
    }
    let f_end = frame_counter(&gpu).map_err(|e| fail(CLOCKS, e))?;
    if f_end != u64::from(f_of_frame(CLOCKS / FRAME)) {
        return Err(fail(CLOCKS, format!("f is {f_end} at the end of the run")));
    }
    run.f_read[3] = f_end;
    // Counts by brute force over the clock numbers: what the spec says the pins did in total.
    let count = |f: &dyn Fn(u64) -> bool| (0..CLOCKS).filter(|&c| f(c)).count() as u64;
    let want = (
        count(&|c| hsync_low(c % LINE)),
        count(&|c| vsync_low((c / LINE) % 525)),
        count(&|c| c % FRAME == 524 * LINE + 784),
    );
    if (run.hsync_low, run.vsync_low, run.frm_high) != want {
        return Err(fail(
            CLOCKS,
            format!(
                "pulse counts {:?} differ from the spec's {want:?}",
                (run.hsync_low, run.vsync_low, run.frm_high)
            ),
        ));
    }
    run.trace = hasher.hex_digest();
    Ok(run)
}

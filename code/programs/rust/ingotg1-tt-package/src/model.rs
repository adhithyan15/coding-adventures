//! # The pin model: what the chip must show on its pins, clock by clock
//!
//! The testbench compares the Verilog with vectors computed **here**, from the spec alone.
//! Nothing in this file reads the netlist: colours come from the hand-written closed forms of
//! the golden shaders (`ingotg1_isa::reference`), and the timing from the numbers of GPU00
//! sections 4.1, 4.6 and 5.
//!
//! ## Two counters that differ by one
//!
//! The VGA timing counts canonical clocks `c = v * 800 + h`.  The six colour bits and the two
//! syncs are **registered**, so the pins that show canonical clock `c` appear after `c + 1`
//! rising edges of the core.  `rom_addr`, `grp` and `frm` are not delayed that way: after `n`
//! edges `rom_addr` is `n mod 16`.
//!
//! ```text
//!   core edges n :   0      1        2        3       ...
//!   uo_out shows :  reset   c = 0    c = 1    c = 2
//!   rom_addr     :   0      1        2        3
//! ```
//!
//! One **vector** therefore is the 16-bit word `{uio_out, uo_out}` after `n = c + 1` edges.
//! Because a line is 800 = 50 x 16 clocks, the word depends only on the line `v`, the frame
//! number `f` and `h`: identical lines are stored once ([`Vectors`]).

use ingotg1_isa::reference::{closed_form, Golden};

/// Clocks per line (640 visible, then 16 front porch, 96 sync, 48 back porch).
pub const LINE: usize = 800;
/// Lines per frame (480 visible, then 10 front porch, 2 sync, 33 back porch).
pub const LINES: usize = 525;
/// Clocks per frame.
pub const FRAME: usize = LINE * LINES;
/// The edge count (modulo a frame) at which `frm` is high: canonical `(784, 524)`.
pub const FRM_AT: usize = 524 * LINE + 784;
/// The first frame's first clocks whose colour is not the shader's (spec 4.6, decision Q3).
pub const STARTUP_CLOCKS: usize = 32;

/// `uo_out` for canonical position `(h, v)` showing the 6-bit colour `rgb` (`RRGGBB`).
/// Outside the 640 x 480 window the colour is black whatever `rgb` says.
pub fn uo_out(h: usize, v: usize, rgb: u8) -> u8 {
    let hsync_n = !(656..752).contains(&h);
    let vsync_n = !(490..492).contains(&v);
    let rgb = if h < 640 && v < 480 { rgb } else { 0 };
    let bit = |i: u8| (rgb >> i) & 1;
    // The "Tiny VGA" order of spec section 5: {hs, B0, G0, R0, vs, B1, G1, R1}.
    (u8::from(hsync_n) << 7)
        | (bit(0) << 6)
        | (bit(2) << 5)
        | (bit(4) << 4)
        | (u8::from(vsync_n) << 3)
        | (bit(1) << 2)
        | (bit(3) << 1)
        | bit(5)
}

/// `uio_out` after `n >= 1` core edges: `{0, 0, frm, grp, rom_addr[3:0]}`.
pub fn uio_out(n: usize) -> u8 {
    let addr = (n % 16) as u8;
    let grp = u8::from(n.is_multiple_of(16) && n > 0);
    let frm = u8::from(n % FRAME == FRM_AT);
    (frm << 5) | (grp << 4) | addr
}

/// The colour of canonical position `(h, v)` in frame `f`: a shader pixel is 4 screen pixels
/// wide and 2 lines high.  Only meaningful inside the visible window.
pub fn colour(shader: Golden, h: usize, v: usize, f: u8) -> u8 {
    closed_form(shader, ((h / 4) & 0xFF) as u8, ((v / 2) & 0xFF) as u8, f)
}

/// The vectors of one line of frame `f`.
pub fn line(shader: Golden, v: usize, f: u8) -> Vec<u16> {
    (0..LINE)
        .map(|h| {
            let n = v * LINE + h + 1;
            let rgb = colour(shader, h, v, f);
            (u16::from(uio_out(n)) << 8) | u16::from(uo_out(h, v, rgb))
        })
        .collect()
}

/// The vectors of some frames, with identical lines stored once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vectors {
    /// The distinct lines, 800 words each.
    pub lines: Vec<Vec<u16>>,
    /// For every line of every frame, which entry of `lines` it is.
    pub index: Vec<usize>,
}

impl Vectors {
    /// The vectors of the frames whose frame numbers are `f`, in order.
    pub fn new(shader: Golden, f: &[u8]) -> Vectors {
        let mut lines: Vec<Vec<u16>> = Vec::new();
        let mut index = Vec::new();
        for &frame in f {
            for v in 0..LINES {
                let l = line(shader, v, frame);
                let at = lines.iter().position(|x| *x == l).unwrap_or_else(|| {
                    lines.push(l);
                    lines.len() - 1
                });
                index.push(at);
            }
        }
        Vectors { lines, index }
    }

    /// The vector for clock `c` counted from the first frame's `(0, 0)`, if `c` is in range.
    pub fn at(&self, c: usize) -> Option<u16> {
        let l = *self.index.get(c / LINE)?;
        self.lines.get(l)?.get(c % LINE).copied()
    }

    /// The `$readmemh` image of the distinct lines, one 4-digit word per line.
    pub fn lines_text(&self) -> String {
        self.lines
            .iter()
            .flatten()
            .map(|w| format!("{w:04x}\n"))
            .collect()
    }

    /// The `$readmemh` image of the line index, one 2-digit entry per line.
    pub fn index_text(&self) -> String {
        self.index.iter().map(|i| format!("{i:02x}\n")).collect()
    }
}

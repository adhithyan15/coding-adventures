//! # The mirror: what every one of the chip's 229 flip-flops should hold, from the models alone
//!
//! A [`Mirror`] is the harness's idea of the whole chip for **one scenario** (one simulator
//! lane of the netlist run): the shader array state, the instruction register, the beam and the
//! output registers. It is stepped by the ISA model on the concrete domain
//! (`ingotg1_isa::concrete::step_cases`, up to 64 scenarios per call) and, in parallel, by the
//! plain interpreter (`ingotg1_isa::interp::step`), and the two must agree after every clock.
//!
//! ```text
//!   the 229 flops (4 lanes x 8 bits)
//!
//!   timing brick   h[10] v[10]                                     20
//!   lead glue      grp frm hold_a hold_s   f[8]                    12
//!   front end      ir[8] done                                       9
//!   4 lanes        r0..r3 [4 x 8], moff, c[6], d[6]   (45 each)   180
//!   output regs    colour[6] hs vs                                  8
//!                                                                 ---
//!                                                                 229
//! ```
//!
//! ## One clock, from state `S_n` to `S_n+1`
//!
//! ```text
//!   byte   executed  = ir(S_n)                         (the byte fetched one clock ago)
//!   array' = array_step(array, Clock { byte: ir, t, g, y, f })      <- the ISA model
//!   ir'    = image.slot((t + 1) mod 16)                (the ROM answers the address now on the pins)
//!   colour'= d[(h'/4) mod 4] AND active(h', v')        (the display mux, before the edge)
//!   hs'    = hsync(h', v'),   vs' = vsync(h', v')      (stored active-high; the pins invert them)
//!   grp'   = (t = 15),        frm' = (h' = 783 and v' = 524)
//!   hold_a' = hold pin,       hold_s' = hold_a
//!   beam'  = beam.advance(hold_s)
//! ```
//!
//! Everything on the right is a function of `S_n` and the two chip inputs (ROM byte, hold pin).

use ingotg1_isa::concrete::step_cases;
use ingotg1_isa::interp;
use ingotg1_isa::opcodes::{LANES, REGS};
use ingotg1_isa::state::{ArrayScalar, Clock};
use ingotg1_isa::ShaderImage;

use crate::beam::Beam;
use crate::error::LockstepError;
use crate::report::{Divergence, Kind, Phase, Side};

/// One flip-flop of the chip, named by what it *means* (not by the builder's net name).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    /// Bit `bit` of register `reg` of GPU lane `lane`.
    Reg {
        /// GPU lane.
        lane: usize,
        /// Register number.
        reg: usize,
        /// Bit number.
        bit: usize,
    },
    /// The inverted mask of a lane.
    Moff {
        /// GPU lane.
        lane: usize,
    },
    /// Bit `bit` of a lane's colour register `c`.
    C {
        /// GPU lane.
        lane: usize,
        /// Bit number.
        bit: usize,
    },
    /// Bit `bit` of a lane's display register `d`.
    D {
        /// GPU lane.
        lane: usize,
        /// Bit number.
        bit: usize,
    },
    /// The shared `done` flop.
    Done,
    /// Bit of the instruction register.
    Ir(usize),
    /// Bit of the timing brick's `h`.
    H(usize),
    /// Bit of the timing brick's `v`.
    V(usize),
    /// Bit of the frame counter.
    F(usize),
    /// The registered slot-0 strobe.
    Grp,
    /// The registered frame strobe.
    Frm,
    /// First hold synchroniser flop.
    HoldA,
    /// Second hold synchroniser flop.
    HoldS,
    /// Bit of the six output colour registers.
    Colour(usize),
    /// The registered hsync (active high).
    Hs,
    /// The registered vsync (active high).
    Vs,
}

impl Field {
    /// The field the builder's flop name stands for, or `None` for a name this harness does not
    /// know (which makes [`crate::Layout::new`] refuse the netlist: a renamed flop must not be silently
    /// skipped).
    ///
    /// The builder numbers anonymous flops in creation order inside each module: in the lead glue
    /// `grp, frm, hold_a, hold_s` are `u_dff_r_0..3`; in the top the six colour registers, then
    /// `hs` and `vs` are `u_dff_r_0..7`. A mistake in this table cannot hide: the lock-step run
    /// compares every flop with its meaning and fails at once.
    pub fn parse(name: &str) -> Option<Field> {
        let num = |s: &str| s.parse::<usize>().ok();
        if let Some(rest) = name.strip_prefix("u_vga_u_h_") {
            return num(rest).filter(|&b| b < 10).map(Field::H);
        }
        if let Some(rest) = name.strip_prefix("u_vga_u_v_") {
            return num(rest).filter(|&b| b < 10).map(Field::V);
        }
        if let Some(rest) = name.strip_prefix("u_lead_u_f_") {
            return num(rest).filter(|&b| b < 8).map(Field::F);
        }
        if let Some(rest) = name.strip_prefix("u_lead_u_dff_r_") {
            return match num(rest)? {
                0 => Some(Field::Grp),
                1 => Some(Field::Frm),
                2 => Some(Field::HoldA),
                3 => Some(Field::HoldS),
                _ => None,
            };
        }
        if let Some(rest) = name.strip_prefix("u_front_u_ir_") {
            return num(rest).filter(|&b| b < 8).map(Field::Ir);
        }
        if name == "u_front_u_done_0" {
            return Some(Field::Done);
        }
        if let Some(rest) = name.strip_prefix("u_dff_r_") {
            return match num(rest)? {
                i @ 0..=5 => Some(Field::Colour(i)),
                6 => Some(Field::Hs),
                7 => Some(Field::Vs),
                _ => None,
            };
        }
        let rest = name.strip_prefix("u_lane")?;
        let (lane, rest) = rest.split_once("_u_")?;
        let lane = num(lane).filter(|&k| k < LANES)?;
        if let Some(r) = rest.strip_prefix('r') {
            let (reg, bit) = r.split_once("_q_")?;
            let (reg, bit) = (num(reg)?, num(bit)?);
            return (reg < REGS && bit < 8).then_some(Field::Reg { lane, reg, bit });
        }
        if rest == "moff_0" {
            return Some(Field::Moff { lane });
        }
        if let Some(bit) = rest.strip_prefix("c_q_") {
            return num(bit)
                .filter(|&b| b < 6)
                .map(|bit| Field::C { lane, bit });
        }
        if let Some(bit) = rest.strip_prefix("q_") {
            return num(bit)
                .filter(|&b| b < 6)
                .map(|bit| Field::D { lane, bit });
        }
        None
    }

    /// A readable name with the bit number split off: `("lane2.r1", Some(5))`. Used to assemble
    /// a whole register value in a divergence report.
    pub fn group(&self) -> (String, usize) {
        match *self {
            Field::Reg { lane, reg, bit } => (format!("lane{lane}.r{reg}"), bit),
            Field::Moff { lane } => (format!("lane{lane}.moff"), 0),
            Field::C { lane, bit } => (format!("lane{lane}.c"), bit),
            Field::D { lane, bit } => (format!("lane{lane}.d"), bit),
            Field::Done => ("done".into(), 0),
            Field::Ir(b) => ("ir".into(), b),
            Field::H(b) => ("h".into(), b),
            Field::V(b) => ("v".into(), b),
            Field::F(b) => ("f".into(), b),
            Field::Grp => ("grp".into(), 0),
            Field::Frm => ("frm".into(), 0),
            Field::HoldA => ("hold_a".into(), 0),
            Field::HoldS => ("hold_s".into(), 0),
            Field::Colour(b) => ("colour".into(), b),
            Field::Hs => ("hs".into(), 0),
            Field::Vs => ("vs".into(), 0),
        }
    }

    /// The GPU lane a field belongs to, if it is per-lane state.
    pub fn gpu_lane(&self) -> Option<usize> {
        match *self {
            Field::Reg { lane, .. }
            | Field::Moff { lane }
            | Field::C { lane, .. }
            | Field::D { lane, .. } => Some(lane),
            _ => None,
        }
    }
}

/// The harness's whole picture of the chip for one scenario.
#[derive(Clone, Debug)]
pub struct Mirror {
    /// The shader array as the ISA model (`lane_step` on the concrete domain) computes it.
    pub array: ArrayScalar,
    /// The same array as the plain interpreter computes it.
    pub plain: ArrayScalar,
    /// The instruction register: the byte executed this clock.
    pub ir: u8,
    /// Where the scan is.
    pub beam: Beam,
    /// The six colour output registers.
    pub colour: u8,
    /// Registered hsync, active high.
    pub hs: bool,
    /// Registered vsync, active high.
    pub vs: bool,
    /// Registered `t = 15`.
    pub grp: bool,
    /// Registered frame strobe.
    pub frm: bool,
    /// First hold synchroniser stage.
    pub hold_a: bool,
    /// Second hold synchroniser stage.
    pub hold_s: bool,
}

impl Mirror {
    /// A mirror in the state `array`, executing `ir`, at `beam`, with every output register,
    /// strobe and synchroniser flop at 0 (the state the chip is in right after reset).
    pub fn new(array: ArrayScalar, ir: u8, beam: Beam) -> Mirror {
        Mirror {
            array,
            plain: array,
            ir,
            beam,
            colour: 0,
            hs: false,
            vs: false,
            grp: false,
            frm: false,
            hold_a: false,
            hold_s: false,
        }
    }

    /// The value the flop `field` should hold.
    pub fn bit(&self, field: Field) -> bool {
        let lane = |k: usize| &self.array.lanes[k];
        match field {
            Field::Reg { lane: k, reg, bit } => (lane(k).r[reg] >> bit) & 1 == 1,
            Field::Moff { lane: k } => lane(k).moff,
            Field::C { lane: k, bit } => (lane(k).c >> bit) & 1 == 1,
            Field::D { lane: k, bit } => (lane(k).d >> bit) & 1 == 1,
            Field::Done => self.array.done,
            Field::Ir(b) => (self.ir >> b) & 1 == 1,
            Field::H(b) => (self.beam.h >> b) & 1 == 1,
            Field::V(b) => (self.beam.v >> b) & 1 == 1,
            Field::F(b) => (self.beam.f >> b) & 1 == 1,
            Field::Grp => self.grp,
            Field::Frm => self.frm,
            Field::HoldA => self.hold_a,
            Field::HoldS => self.hold_s,
            Field::Colour(b) => (self.colour >> b) & 1 == 1,
            Field::Hs => self.hs,
            Field::Vs => self.vs,
        }
    }

    /// The `uo_out` pins (spec section 5): `{ hsync_n, B0, G0, R0, vsync_n, B1, G1, R1 }`, bit 7
    /// first. Restated here from the spec, not imported from the netlist crate, so that a wrong
    /// constant there is caught.
    pub fn uo_out(&self) -> u8 {
        let c = |bit: usize| (self.colour >> bit) & 1;
        c(5) // R1, bit 0
            | c(3) << 1 // G1
            | c(1) << 2 // B1
            | u8::from(!self.vs) << 3 // vsync_n
            | c(4) << 4 // R0
            | c(2) << 5 // G0
            | c(0) << 6 // B0
            | u8::from(!self.hs) << 7 // hsync_n
    }

    /// The `uio_out` pins: `{ 0, 0, frm, grp, rom_addr[3:0] }`.
    pub fn uio_out(&self) -> u8 {
        self.beam.slot() | u8::from(self.grp) << 4 | u8::from(self.frm) << 5
    }

    /// The `uio_oe` pins: the constant `0011_1111`.
    pub const UIO_OE: u8 = 0x3F;

    /// The colour the display shows for the beam position of this mirror, from the model's `d`.
    pub fn shown(&self) -> u8 {
        if self.beam.active() {
            self.array.lanes[self.beam.display_lane()].d
        } else {
            0
        }
    }
}

/// The ISA model's inputs for the clock the mirror is about to execute.
pub fn clock_of(m: &Mirror) -> Clock {
    Clock {
        byte: m.ir,
        t: m.beam.slot(),
        g: m.beam.group(),
        y: m.beam.y(),
        f: m.beam.f,
    }
}

/// Step every mirror by one clock. `images[i]` is scenario `i`'s shader. The byte the ROM puts on
/// the bus is fetched here **from the unrotated image, one slot ahead**: `ir` is loaded with
/// `image.slot((t + 1) mod 16)` while the slot counter reads `t`. The netlist's ROM, by
/// contrast, holds `ShaderImage::rom_image()`; computing the rotation twice, in two places,
/// is what makes an off-by-one in either visible. `hold[i]` is the hold pin scenario `i` sees this
/// clock. The ISA model runs on all scenarios at once on the concrete domain; the plain interpreter runs on each separately; they must agree.
///
/// `clock` is the number of clocks stepped so far (for the report) and `names[i]` is scenario
/// `i`'s name. On disagreement the first one is returned as a [`Divergence`] (model on one side,
/// plain interpreter on the other) and the mirrors are left untouched.
pub fn step_all(
    mirrors: &mut [Mirror],
    images: &[ShaderImage],
    hold: &[bool],
    clock: u64,
    names: &[String],
) -> Result<(), LockstepError> {
    let cases: Vec<(ArrayScalar, Clock)> = mirrors.iter().map(|m| (m.array, clock_of(m))).collect();
    let model = step_cases(&cases).map_err(|e| LockstepError::Model(format!("{e:?}")))?;
    let mut plain: Vec<ArrayScalar> = mirrors.iter().map(|m| m.plain).collect();
    for (p, (_, clk)) in plain.iter_mut().zip(&cases) {
        interp::step(p, clk);
    }
    for (i, (m, p)) in model.iter().zip(&plain).enumerate() {
        if let Some(d) = first_array_difference(m, p) {
            let (field, lane, expected, got) = d;
            return Err(LockstepError::Diverged(Box::new(Divergence {
                clock,
                phase: Phase::Run,
                kind: Kind::State,
                scenario: i,
                scenario_name: names[i].clone(),
                lane,
                field,
                expected,
                got,
                expected_side: Side::Model,
                got_side: Side::Plain,
                beam: mirrors[i].beam,
                slot: mirrors[i].beam.slot(),
                also: 0,
            })));
        }
    }
    for (i, m) in mirrors.iter_mut().enumerate() {
        let next_colour = m.shown();
        let (hs, vs) = (m.beam.hsync_low(), m.beam.vsync_low());
        let (grp, frm) = (m.beam.slot() == 15, m.beam.frame_edge());
        m.array = model[i];
        m.plain = plain[i];
        m.ir = images[i].slot((usize::from(m.beam.slot()) + 1) % 16);
        m.colour = next_colour;
        m.hs = hs;
        m.vs = vs;
        m.grp = grp;
        m.frm = frm;
        let hold_s = m.hold_s;
        m.hold_s = m.hold_a;
        m.hold_a = hold[i];
        m.beam = m.beam.advance(hold_s);
    }
    Ok(())
}

/// The first field in which two array states differ: `(name, GPU lane, left, right)`.
fn first_array_difference(
    a: &ArrayScalar,
    b: &ArrayScalar,
) -> Option<(String, Option<usize>, u64, u64)> {
    for k in 0..LANES {
        let (x, y) = (&a.lanes[k], &b.lanes[k]);
        for r in 0..REGS {
            if x.r[r] != y.r[r] {
                return Some((
                    format!("lane{k}.r{r}"),
                    Some(k),
                    x.r[r].into(),
                    y.r[r].into(),
                ));
            }
        }
        if x.moff != y.moff {
            return Some((
                format!("lane{k}.moff"),
                Some(k),
                x.moff.into(),
                y.moff.into(),
            ));
        }
        if x.c != y.c {
            return Some((format!("lane{k}.c"), Some(k), x.c.into(), y.c.into()));
        }
        if x.d != y.d {
            return Some((format!("lane{k}.d"), Some(k), x.d.into(), y.d.into()));
        }
    }
    (a.done != b.done).then(|| ("done".to_string(), None, a.done.into(), b.done.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_flop_name_of_the_chip_parses_to_its_meaning() {
        assert_eq!(Field::parse("u_vga_u_h_9"), Some(Field::H(9)));
        assert_eq!(Field::parse("u_vga_u_v_0"), Some(Field::V(0)));
        assert_eq!(Field::parse("u_lead_u_f_7"), Some(Field::F(7)));
        assert_eq!(Field::parse("u_lead_u_dff_r_0"), Some(Field::Grp));
        assert_eq!(Field::parse("u_lead_u_dff_r_1"), Some(Field::Frm));
        assert_eq!(Field::parse("u_lead_u_dff_r_2"), Some(Field::HoldA));
        assert_eq!(Field::parse("u_lead_u_dff_r_3"), Some(Field::HoldS));
        assert_eq!(Field::parse("u_front_u_ir_5"), Some(Field::Ir(5)));
        assert_eq!(Field::parse("u_front_u_done_0"), Some(Field::Done));
        assert_eq!(Field::parse("u_dff_r_5"), Some(Field::Colour(5)));
        assert_eq!(Field::parse("u_dff_r_6"), Some(Field::Hs));
        assert_eq!(Field::parse("u_dff_r_7"), Some(Field::Vs));
        assert_eq!(
            Field::parse("u_lane3_u_r2_q_7"),
            Some(Field::Reg {
                lane: 3,
                reg: 2,
                bit: 7
            })
        );
        assert_eq!(
            Field::parse("u_lane1_u_moff_0"),
            Some(Field::Moff { lane: 1 })
        );
        assert_eq!(
            Field::parse("u_lane0_u_c_q_5"),
            Some(Field::C { lane: 0, bit: 5 })
        );
        assert_eq!(
            Field::parse("u_lane2_u_q_3"),
            Some(Field::D { lane: 2, bit: 3 })
        );
    }

    #[test]
    fn unknown_or_out_of_range_names_do_not_parse() {
        for name in [
            "",
            "u_vga_u_h_10",
            "u_vga_u_v_x",
            "u_lead_u_f_8",
            "u_lead_u_dff_r_4",
            "u_front_u_ir_8",
            "u_front_u_done_1",
            "u_dff_r_8",
            "u_lane4_u_moff_0",
            "u_lane0_u_r4_q_0",
            "u_lane0_u_r0_q_8",
            "u_lane0_u_moff_1",
            "u_lane0_u_c_q_6",
            "u_lane0_u_q_6",
            "u_lane0_u_zz",
            "u_lane0",
            "u_lane0_u_rX_q_0",
            "something_else",
        ] {
            assert_eq!(Field::parse(name), None, "{name:?}");
        }
    }

    #[test]
    fn groups_and_gpu_lanes() {
        assert_eq!(
            Field::Reg {
                lane: 2,
                reg: 1,
                bit: 5
            }
            .group(),
            ("lane2.r1".into(), 5)
        );
        assert_eq!(Field::Moff { lane: 1 }.group(), ("lane1.moff".into(), 0));
        assert_eq!(Field::C { lane: 0, bit: 2 }.group(), ("lane0.c".into(), 2));
        assert_eq!(Field::D { lane: 3, bit: 1 }.group(), ("lane3.d".into(), 1));
        for (f, name) in [
            (Field::Done, "done"),
            (Field::Ir(1), "ir"),
            (Field::H(1), "h"),
            (Field::V(1), "v"),
            (Field::F(1), "f"),
            (Field::Grp, "grp"),
            (Field::Frm, "frm"),
            (Field::HoldA, "hold_a"),
            (Field::HoldS, "hold_s"),
            (Field::Colour(1), "colour"),
            (Field::Hs, "hs"),
            (Field::Vs, "vs"),
        ] {
            assert_eq!(f.group().0, name);
            assert_eq!(f.gpu_lane(), None);
        }
        assert_eq!(Field::D { lane: 3, bit: 0 }.gpu_lane(), Some(3));
        assert_eq!(
            Field::Reg {
                lane: 2,
                reg: 0,
                bit: 0
            }
            .gpu_lane(),
            Some(2)
        );
        assert_eq!(Field::Moff { lane: 1 }.gpu_lane(), Some(1));
        assert_eq!(Field::C { lane: 0, bit: 0 }.gpu_lane(), Some(0));
    }

    #[test]
    fn the_pin_words_follow_the_pin_map_of_section_5() {
        let mut m = Mirror::new(ArrayScalar::default(), 0, Beam::default());
        assert_eq!(m.uo_out(), 0x88, "sync pins high, colour 0");
        m.colour = 0b10_0000; // R1
        assert_eq!(m.uo_out(), 0x89);
        m.colour = 0b01_0000; // R0
        assert_eq!(m.uo_out(), 0x98);
        m.colour = 0b00_1000; // G1
        assert_eq!(m.uo_out(), 0x8A);
        m.colour = 0b00_0100; // G0
        assert_eq!(m.uo_out(), 0xA8);
        m.colour = 0b00_0010; // B1
        assert_eq!(m.uo_out(), 0x8C);
        m.colour = 0b00_0001; // B0
        assert_eq!(m.uo_out(), 0xC8);
        m.colour = 0;
        m.hs = true;
        m.vs = true;
        assert_eq!(m.uo_out(), 0x00);
        m.grp = true;
        m.frm = true;
        m.beam.h = 0x0B;
        assert_eq!(m.uio_out(), 0x3B);
    }

    #[test]
    fn bit_reads_every_kind_of_field() {
        let mut m = Mirror::new(
            ArrayScalar::default(),
            0b1000_0001,
            Beam { h: 1, v: 2, f: 4 },
        );
        m.array.lanes[2].r[1] = 0x80;
        m.array.lanes[1].moff = true;
        m.array.lanes[0].c = 1;
        m.array.lanes[3].d = 0x20;
        m.array.done = true;
        m.colour = 4;
        m.hs = true;
        m.grp = true;
        m.hold_s = true;
        assert!(m.bit(Field::Reg {
            lane: 2,
            reg: 1,
            bit: 7
        }));
        assert!(!m.bit(Field::Reg {
            lane: 2,
            reg: 1,
            bit: 6
        }));
        assert!(m.bit(Field::Moff { lane: 1 }));
        assert!(m.bit(Field::C { lane: 0, bit: 0 }));
        assert!(m.bit(Field::D { lane: 3, bit: 5 }));
        assert!(m.bit(Field::Done));
        assert!(m.bit(Field::Ir(7)) && m.bit(Field::Ir(0)) && !m.bit(Field::Ir(1)));
        assert!(m.bit(Field::H(0)) && !m.bit(Field::H(1)));
        assert!(m.bit(Field::V(1)) && !m.bit(Field::V(0)));
        assert!(m.bit(Field::F(2)) && !m.bit(Field::F(0)));
        assert!(m.bit(Field::Colour(2)) && !m.bit(Field::Colour(0)));
        assert!(m.bit(Field::Hs) && !m.bit(Field::Vs));
        assert!(m.bit(Field::Grp) && !m.bit(Field::Frm));
        assert!(m.bit(Field::HoldS) && !m.bit(Field::HoldA));
    }

    #[test]
    fn first_array_difference_names_each_kind_of_field() {
        let base = ArrayScalar::default();
        assert!(first_array_difference(&base, &base).is_none());
        let mut a = base;
        a.lanes[2].r[3] = 7;
        assert_eq!(
            first_array_difference(&a, &base),
            Some(("lane2.r3".to_string(), Some(2), 7, 0))
        );
        let mut a = base;
        a.lanes[1].moff = true;
        assert_eq!(first_array_difference(&a, &base).unwrap().0, "lane1.moff");
        let mut a = base;
        a.lanes[0].c = 5;
        assert_eq!(first_array_difference(&a, &base).unwrap().0, "lane0.c");
        let mut a = base;
        a.lanes[3].d = 9;
        assert_eq!(first_array_difference(&a, &base).unwrap().0, "lane3.d");
        let mut a = base;
        a.done = true;
        assert_eq!(
            first_array_difference(&a, &base),
            Some(("done".to_string(), None, 1, 0))
        );
    }
}

//! # The first-divergence report
//!
//! When two sides of the lock-step disagree the harness stops at that clock and says exactly
//! where, so the next step is reading, not guessing. The report is the same shape for every
//! pair of sides:
//!
//! ```text
//!   DIVERGED at clock 412 (run), scenario 17 "S6 f=1 line 100 dirty", GPU lane 2:
//!     state  lane2.r1   expected 0x3c (model)   got 0x3e (netlist)
//!     beam   h=412 v=99 f=1  slot 12     (+3 other fields differ at this clock)
//! ```
//!
//! * **clock**: edges since the start state (clock 0 is the state the run was loaded with).
//! * **phase**: `reset` for the scramble-then-reset check, `run` for the clocked part.
//! * **kind**: `state` (a flip-flop), `pin` (an output pin word), or `colour` (a displayed
//!   colour against the closed form).
//! * **scenario / GPU lane**: which of the up to 64 simulator lanes, and (for per-lane state)
//!   which of the four GPU lanes.
//! * **sides**: who the harness trusted (`expected_side`) and who disagreed (`got_side`). The
//!   model is the reference for the netlist; the plain interpreter and the closed form are
//!   compared with the model when the reference is built.

use std::fmt;

use crate::beam::Beam;

/// One of the four implementations being compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// `ingotg1_isa::lane_step` on the concrete domain (the ISA model).
    Model,
    /// `ingotg1_isa::interp`, the plain `u8` interpreter.
    Plain,
    /// The hand-written closed form `C(x, y, f)`.
    ClosedForm,
    /// The netlist of `build_top` on the HNL simulator.
    Netlist,
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Side::Model => "model",
            Side::Plain => "plain interpreter",
            Side::ClosedForm => "closed form",
            Side::Netlist => "netlist",
        })
    }
}

/// What kind of observation differed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A flip-flop (or a model register) differed.
    State,
    /// An output pin word differed.
    Pin,
    /// A displayed colour differed from the closed form.
    Colour,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Kind::State => "state",
            Kind::Pin => "pin",
            Kind::Colour => "colour",
        })
    }
}

/// Which part of a run the divergence was found in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The dirty-then-reset check: every flop scrambled, then `rst_n` asserted.
    Reset,
    /// The clocked run.
    Run,
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Phase::Reset => "reset",
            Phase::Run => "run",
        })
    }
}

/// The first place two sides disagreed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Divergence {
    /// Edges since the start state.
    pub clock: u64,
    /// Reset check or clocked run.
    pub phase: Phase,
    /// State, pin or colour.
    pub kind: Kind,
    /// Index of the scenario (simulator lane).
    pub scenario: usize,
    /// Its name.
    pub scenario_name: String,
    /// The GPU lane, for per-lane state and colours.
    pub lane: Option<usize>,
    /// The field that differed (`lane2.r1`, `uo_out`, ...), whole value where it has several bits.
    pub field: String,
    /// The value on the trusted side.
    pub expected: u64,
    /// The value on the other side.
    pub got: u64,
    /// The trusted side.
    pub expected_side: Side,
    /// The side that disagreed.
    pub got_side: Side,
    /// Where the beam was (the mirror's, not the netlist's) at that clock.
    pub beam: Beam,
    /// The slot `t` of that clock.
    pub slot: u8,
    /// How many other fields of the same scenario differed at the same clock.
    pub also: usize,
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "DIVERGED at clock {} ({}), scenario {} {:?}",
            self.clock, self.phase, self.scenario, self.scenario_name
        )?;
        if let Some(k) = self.lane {
            write!(f, ", GPU lane {k}")?;
        }
        write!(
            f,
            ":\n  {:<6} {}   expected {:#x} ({})   got {:#x} ({})\n  beam   h={} v={} f={}  slot {}",
            self.kind.to_string(),
            self.field,
            self.expected,
            self.expected_side,
            self.got,
            self.got_side,
            self.beam.h,
            self.beam.v,
            self.beam.f,
            self.slot
        )?;
        if self.also > 0 {
            write!(f, "     (+{} other fields differ at this clock)", self.also)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Divergence {
        Divergence {
            clock: 412,
            phase: Phase::Run,
            kind: Kind::State,
            scenario: 17,
            scenario_name: "S6".into(),
            lane: Some(2),
            field: "lane2.r1".into(),
            expected: 0x3c,
            got: 0x3e,
            expected_side: Side::Model,
            got_side: Side::Netlist,
            beam: Beam {
                h: 412,
                v: 99,
                f: 1,
            },
            slot: 12,
            also: 3,
        }
    }

    #[test]
    fn the_report_names_clock_lane_sides_and_kind() {
        let text = sample().to_string();
        assert!(text.contains("clock 412 (run)"), "{text}");
        assert!(text.contains("scenario 17 \"S6\""), "{text}");
        assert!(text.contains("GPU lane 2"), "{text}");
        assert!(text.contains("state  lane2.r1"), "{text}");
        assert!(text.contains("expected 0x3c (model)"), "{text}");
        assert!(text.contains("got 0x3e (netlist)"), "{text}");
        assert!(text.contains("h=412 v=99 f=1  slot 12"), "{text}");
        assert!(text.contains("+3 other fields"), "{text}");
    }

    #[test]
    fn a_pin_divergence_without_a_lane_or_extras_is_shorter() {
        let mut d = sample();
        d.lane = None;
        d.also = 0;
        d.kind = Kind::Pin;
        d.phase = Phase::Reset;
        d.expected_side = Side::ClosedForm;
        d.got_side = Side::Plain;
        let text = d.to_string();
        assert!(!text.contains("GPU lane"), "{text}");
        assert!(!text.contains("other fields"), "{text}");
        assert!(text.contains("(reset)") && text.contains("pin"), "{text}");
        assert!(text.contains("(closed form)") && text.contains("(plain interpreter)"));
        assert_eq!(Kind::Colour.to_string(), "colour");
    }
}

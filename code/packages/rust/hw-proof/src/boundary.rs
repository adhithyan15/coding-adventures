//! # The physical boundary of a netlist: one clock, and where reset comes from
//!
//! Every proof in this crate reasons about a *cut* model of the circuit: the flip-flops are
//! ideal, they all see the same clock edge, and the asynchronous reset or set pins are
//! functions of the primary inputs alone (VER18 sections 3.5 and 9.3). Those are statements
//! about the **netlist**, and a netlist is data, so they can be checked instead of declared.
//! This module is that check. It has no chip names in it: a chip says which input port is
//! its clock and which is its reset, and every chip built on `hw-proof` inherits the check.
//!
//! ```text
//!   assumption id                                   what is checked here
//!   ---------------------------------------------   ----------------------------------------------
//!   gate.single-clock-domain                        check_single_clock
//!   gate.reset.async-controls-state-independent     check_async_controls
//! ```
//!
//! ## What "single clock domain" means, to the letter
//!
//! ```text
//!        clk (the named input port, one bit)
//!         |
//!         +---------+---------+---------+          every flop's CLK pin is this one net
//!         |         |         |         |
//!       [FF0]     [FF1]     [FF2]     [FF3]
//!
//!   refused:   clk --[AND]-- en        a gated clock      (the CLK pin is a cell output)
//!              clk2 --> [FF3]          a second clock     (the CLK pin is another input)
//!              FF0.Q --> [FF1].CLK     a ripple clock     (the CLK pin is a flop output)
//!              clk --> [AND] --> D     the clock as data  (a derived clock in the making)
//! ```
//!
//! HNLF flip-flops are rising-edge devices and the format has no other kind, so "rising edge
//! only" is a property of the format, not of this check.
//!
//! ## What "asynchronous controls are state independent" means, to the letter
//!
//! Every `R` and every `S` pin must be a function of the **reset input only**. We walk the
//! cone of each such pin. A leaf may be a constant or the reset input. A leaf that is a flop
//! output (`AsyncFromFlop`) or any other input, the clock and data inputs included
//! (`AsyncFromOtherInput`), is refused. This is stricter than the HNLF reader, which accepts a
//! reset that depends on any non-clock input: a data input that can pulse a flop's reset
//! asynchronously is a glitch hazard the cut model does not see.
//!
//! ```text
//!   ok:       rst ----------------> R           a direct connection
//!   ok:       rst --[NOT]--[BUF]--> R           combinational, reset input only
//!   refused:  FF.Q --[AND]-- rst -> R           a flop in the cone
//!   refused:  data_in ------------> R           a data input
//! ```
//!
//! ## Why this does not call `FlatNetlist::validate`
//!
//! The HNLF reader and validator already refuse some of these shapes (two clocks, the clock as
//! data, a state-dependent control), so a value that went through `read` can rarely violate
//! them. This module is deliberately a **second, independent** check that works on the
//! in-memory value, so the sabotage tests in `tests/boundary.rs` can build the violating
//! netlist directly and watch it be refused with a *reason*, and so a netlist assembled by a
//! generator (never read from a file) is covered as well. It checks only that every id it
//! reads is in range and that cells read earlier ids, then does its own walk. Both walks are
//! one linear pass: no recursion, no allocation proportional to anything but the netlist.
//!
//! ## What a pass is worth
//!
//! A pass says: *this netlist value* has the structure the cut model needs. It does not say the
//! silicon has one clock tree, that the board holds reset for the right time, or that the
//! reset input is synchronised to the clock (VER18 `gate.reset.single-clock`). Those are the
//! physical boundary and stay declared. The word for the rung is `checked`: a deterministic,
//! total decision over the whole netlist, which is the VER31 meaning of the word.

use hnl_flat::{escape_token, FlatNetlist};
use std::fmt;

/// The assumption id this module's [`check_single_clock`] discharges for a netlist.
pub const SINGLE_CLOCK_DOMAIN: &str = "gate.single-clock-domain";
/// The assumption id this module's [`check_async_controls`] discharges for a netlist.
pub const ASYNC_CONTROLS: &str = "gate.reset.async-controls-state-independent";

/// What a flop pin or a cone leaf was driven by, for a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The constant 0 or 1.
    Constant,
    /// An input bit, spelled `port` or `port[bit]`.
    Input(String),
    /// The output of flop number `k`.
    Flop(usize),
    /// The output of cell number `j`.
    Cell(usize),
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::Constant => write!(f, "a constant"),
            Source::Input(n) => write!(f, "input {n}"),
            Source::Flop(k) => write!(f, "the output of flop {k}"),
            Source::Cell(j) => write!(f, "the output of cell {j}"),
        }
    }
}

/// Which asynchronous pin of a flop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
    /// The asynchronous reset.
    R,
    /// The asynchronous set.
    S,
}

/// Why a netlist is refused. One variant per reason, so a test (or a human) can tell *which*
/// rule fired without parsing the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoundaryRefusal {
    /// The netlist is not well formed: an id past the end, or a cell that reads its own id or a
    /// later one. (Not a finding about the boundary; the walk cannot be trusted on it.)
    Malformed(&'static str),
    /// The netlist has flops but no input port of the given name.
    PortMissing { role: &'static str, name: String },
    /// The named port is not exactly one bit wide.
    PortNotOneBit { role: &'static str, name: String },
    /// A flop's `CLK` pin is not the clock input: a second clock, a gated or derived clock, a
    /// ripple clock or a constant.
    ClockNotTheInput { flop: usize, found: Source },
    /// The clock net is read by something other than a `CLK` pin (a cell, a flop's `D`, `R`
    /// or `S`, or an output): the first step of a derived clock.
    ClockUsedAsData { site: &'static str, index: usize },
    /// An asynchronous pin whose cone reaches a flop output.
    AsyncFromFlop {
        flop: usize,
        pin: Pin,
        source: Source,
    },
    /// An asynchronous pin whose cone reaches an input other than the reset input.
    AsyncFromOtherInput {
        flop: usize,
        pin: Pin,
        source: Source,
    },
}

impl fmt::Display for BoundaryRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pin = |p: &Pin| match p {
            Pin::R => "R",
            Pin::S => "S",
        };
        match self {
            BoundaryRefusal::Malformed(why) => write!(f, "malformed netlist: {why}"),
            BoundaryRefusal::PortMissing { role, name } => {
                write!(f, "no input port named {name} for the {role}")
            }
            BoundaryRefusal::PortNotOneBit { role, name } => {
                write!(f, "the {role} port {name} is not one bit wide")
            }
            BoundaryRefusal::ClockNotTheInput { flop, found } => write!(
                f,
                "the CLK pin of flop {flop} is {found}, not the clock input"
            ),
            BoundaryRefusal::ClockUsedAsData { site, index } => {
                write!(f, "the clock input is read by {site} {index}")
            }
            BoundaryRefusal::AsyncFromFlop {
                flop,
                pin: p,
                source,
            } => write!(
                f,
                "the {} pin of flop {flop} depends on {source}: a flop is in its cone",
                pin(p)
            ),
            BoundaryRefusal::AsyncFromOtherInput {
                flop,
                pin: p,
                source,
            } => write!(
                f,
                "the {} pin of flop {flop} depends on {source}, which is not the reset input",
                pin(p)
            ),
        }
    }
}

impl std::error::Error for BoundaryRefusal {}

/// What a passing check saw, so a receipt can say how much was covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoundaryReport {
    /// How many flops were checked. `0` means the netlist is combinational (or cut), and the
    /// pass is **vacuous**: there was nothing to be wrong about.
    pub flops: usize,
    /// How many asynchronous `R` and `S` pins were checked (`0` for [`check_single_clock`]).
    pub async_pins: usize,
}

impl BoundaryReport {
    /// A pass over no flops says nothing about a clock; callers print that.
    pub fn vacuous(&self) -> bool {
        self.flops == 0
    }
}

/// The ids of a netlist, computed once, with the in-range checks done.
struct Ids {
    /// `Q0`: the id of flop 0.
    q0: u32,
    /// `C0`: the id of cell 0.
    c0: u32,
    /// `T`: the number of ids.
    t: u32,
}

impl Ids {
    fn of(net: &FlatNetlist) -> Result<Ids, BoundaryRefusal> {
        let big = BoundaryRefusal::Malformed("more than 2^32 ids");
        let q0 = u32::try_from(net.first_flop_id()).map_err(|_| big.clone())?;
        let c0 = u32::try_from(net.first_cell_id()).map_err(|_| big.clone())?;
        let t = u32::try_from(net.id_count()).map_err(|_| big)?;
        let ids = Ids { q0, c0, t };
        // Every pin is in range, and a cell reads only ids below its own (so there is no loop
        // and the single forward pass of the cone walk is complete).
        let in_range = |id: u32| id < ids.t;
        for (j, cell) in net.cells.iter().enumerate() {
            let own = ids.c0 + j as u32;
            if cell.ins.iter().any(|&i| i >= own) {
                return Err(BoundaryRefusal::Malformed(
                    "a cell reads its own id or a later one",
                ));
            }
        }
        for fl in &net.flops {
            let pins = [Some(fl.d), Some(fl.clk), fl.r, fl.s];
            if pins.iter().flatten().any(|&p| !in_range(p)) {
                return Err(BoundaryRefusal::Malformed("a flop pin is past the last id"));
            }
        }
        if net
            .outputs
            .iter()
            .flat_map(|o| &o.bits)
            .any(|&b| !in_range(b))
        {
            return Err(BoundaryRefusal::Malformed(
                "an output bit is past the last id",
            ));
        }
        Ok(ids)
    }

    /// What drives `id` (which is in range).
    fn source(&self, net: &FlatNetlist, id: u32) -> Source {
        if id < 2 {
            Source::Constant
        } else if id < self.q0 {
            Source::Input(input_name(net, id))
        } else if id < self.c0 {
            Source::Flop((id - self.q0) as usize)
        } else {
            Source::Cell((id - self.c0) as usize)
        }
    }
}

/// The name of input bit `id` (`2 <= id < Q0`): `port` for a one-bit port, `port[bit]` else.
fn input_name(net: &FlatNetlist, id: u32) -> String {
    let mut next = 2u32;
    for p in &net.inputs {
        if id < next + p.width {
            let name = escape_token(p.name.as_bytes());
            return if p.width == 1 {
                name
            } else {
                format!("{name}[{}]", id - next)
            };
        }
        next += p.width;
    }
    // Unreachable for an id below Q0, but a total function costs nothing.
    "?".to_string()
}

/// The id of the one-bit input port `name`.
fn port_id(net: &FlatNetlist, role: &'static str, name: &str) -> Result<u32, BoundaryRefusal> {
    let mut next = 2u32;
    for p in &net.inputs {
        if p.name == name {
            return if p.width == 1 {
                Ok(next)
            } else {
                Err(BoundaryRefusal::PortNotOneBit {
                    role,
                    name: escape_token(name.as_bytes()),
                })
            };
        }
        next += p.width;
    }
    Err(BoundaryRefusal::PortMissing {
        role,
        name: escape_token(name.as_bytes()),
    })
}

/// Check `gate.single-clock-domain` on `net`, with `clock` the name of its clock input.
///
/// Passes when every flop's `CLK` pin is the id of the one-bit input port `clock`, and nothing
/// else reads that id. A netlist with no flops passes vacuously (and says so: see
/// [`BoundaryReport::vacuous`]) and then needs no port of that name.
pub fn check_single_clock(
    net: &FlatNetlist,
    clock: &str,
) -> Result<BoundaryReport, BoundaryRefusal> {
    let ids = Ids::of(net)?;
    if net.flops.is_empty() {
        return Ok(BoundaryReport {
            flops: 0,
            async_pins: 0,
        });
    }
    let clk = port_id(net, "clock", clock)?;
    for (k, fl) in net.flops.iter().enumerate() {
        if fl.clk != clk {
            return Err(BoundaryRefusal::ClockNotTheInput {
                flop: k,
                found: ids.source(net, fl.clk),
            });
        }
    }
    // The clock must stay a clock. Cells first (a gate on the clock), then the flop data and
    // asynchronous pins, then the outputs.
    if let Some(j) = net.cells.iter().position(|c| c.ins.contains(&clk)) {
        return Err(BoundaryRefusal::ClockUsedAsData {
            site: "cell",
            index: j,
        });
    }
    for (k, fl) in net.flops.iter().enumerate() {
        if [Some(fl.d), fl.r, fl.s].contains(&Some(clk)) {
            return Err(BoundaryRefusal::ClockUsedAsData {
                site: "a data or asynchronous pin of flop",
                index: k,
            });
        }
    }
    if let Some(o) = net.outputs.iter().position(|o| o.bits.contains(&clk)) {
        return Err(BoundaryRefusal::ClockUsedAsData {
            site: "output",
            index: o,
        });
    }
    Ok(BoundaryReport {
        flops: net.flops.len(),
        async_pins: 0,
    })
}

/// What a cone reaches, remembered per cell (cells are in topological order, so one forward
/// pass fills the table and no cone is ever walked twice).
#[derive(Clone, Copy, Default)]
struct Reach {
    /// The first flop output in the cone, if any.
    flop: Option<u32>,
    /// The first input other than the reset in the cone, if any.
    other: Option<u32>,
}

impl Reach {
    fn join(self, o: Reach) -> Reach {
        Reach {
            flop: self.flop.or(o.flop),
            other: self.other.or(o.other),
        }
    }
}

/// Check `gate.reset.async-controls-state-independent` on `net`: every `R` and `S` pin is a
/// combinational function of the input port `reset` (and constants) alone. The clock needs no
/// special case: it is an input that is not the reset, so a reset derived from the clock is
/// refused like any other.
///
/// A netlist with no asynchronous pin passes (with `async_pins == 0`) and needs no reset port.
pub fn check_async_controls(
    net: &FlatNetlist,
    reset: &str,
) -> Result<BoundaryReport, BoundaryRefusal> {
    let ids = Ids::of(net)?;
    let pins: Vec<(usize, Pin, u32)> = net
        .flops
        .iter()
        .enumerate()
        .flat_map(|(k, f)| {
            [(Pin::R, f.r), (Pin::S, f.s)]
                .into_iter()
                .filter_map(move |(p, id)| id.map(|id| (k, p, id)))
        })
        .collect();
    if pins.is_empty() {
        return Ok(BoundaryReport {
            flops: net.flops.len(),
            async_pins: 0,
        });
    }
    let rst = port_id(net, "reset", reset)?;
    // The leaf rule, shared by pins and cell inputs.
    let leaf = |id: u32, cells: &[Reach]| -> Reach {
        if id < 2 || id == rst {
            Reach::default()
        } else if id < ids.q0 {
            Reach {
                flop: None,
                other: Some(id),
            }
        } else if id < ids.c0 {
            Reach {
                flop: Some(id),
                other: None,
            }
        } else {
            cells[(id - ids.c0) as usize]
        }
    };
    let mut cells: Vec<Reach> = Vec::with_capacity(net.cells.len());
    for cell in &net.cells {
        let r = cell
            .ins
            .iter()
            .fold(Reach::default(), |acc, &i| acc.join(leaf(i, &cells)));
        cells.push(r);
    }
    for &(k, p, id) in &pins {
        let r = leaf(id, &cells);
        if let Some(q) = r.flop {
            return Err(BoundaryRefusal::AsyncFromFlop {
                flop: k,
                pin: p,
                source: ids.source(net, q),
            });
        }
        if let Some(i) = r.other {
            return Err(BoundaryRefusal::AsyncFromOtherInput {
                flop: k,
                pin: p,
                source: ids.source(net, i),
            });
        }
    }
    Ok(BoundaryReport {
        flops: net.flops.len(),
        async_pins: pins.len(),
    })
}

/// Both checks, for a chip whose clock input is `clock` and reset input is `reset`.
/// Returns the report of each, or the first refusal (the clock claim is tried first).
pub fn check_boundary(
    net: &FlatNetlist,
    clock: &str,
    reset: &str,
) -> Result<(BoundaryReport, BoundaryReport), BoundaryRefusal> {
    Ok((
        check_single_clock(net, clock)?,
        check_async_controls(net, reset)?,
    ))
}

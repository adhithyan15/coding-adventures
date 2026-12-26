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
//! Every `R` and every `S` pin must be **the reset input itself, a constant, or a chain of
//! single-input `BUF`/`NOT` cells that ends at the reset input** (or at a constant). Nothing
//! with two or more inputs is allowed on the path, even when all its inputs are the reset:
//! `AND(rst, NOT rst)` is a function of the reset input alone, yet it is a glitch generator
//! (a static hazard on the reset line) and not a reset. A chain is `Buf` or `Not` of a chain;
//! its polarity is the parity of its `Not` cells (not recorded in the report: the cut model
//! needs only that the pin is a pure, state-free image of the reset input).
//!
//! We classify every cell in one forward pass and refuse by reason. A leaf that is a flop
//! output (`AsyncFromFlop`) or any other input, the clock and data inputs included
//! (`AsyncFromOtherInput`), is refused, and so is a multi-input cell whose inputs are all the
//! reset input or constants (`AsyncNotAChain`). This is stricter than the HNLF reader, which
//! accepts a reset that depends on any non-clock input.
//!
//! ```text
//!   ok:       rst ----------------> R           a direct connection
//!   ok:       rst --[NOT]--[BUF]--> R           a BUF/NOT chain ending at the reset input
//!   ok:       1'b1 ---------------> S           a constant
//!   refused:  FF.Q --[AND]-- rst -> R           a flop in the cone
//!   refused:  data_in ------------> R           a data input
//!   refused:  rst --[AND]-- NOT rst -> R        a reconvergent function (not a chain)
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
//! physical boundary and stay declared.
//!
//! The rung word is *structural-checked*: a total, deterministic decision by our own
//! (uncertified) structural checker. There is no certificate and no independent checker, so
//! trust rests on this module and its sabotage tests (`tests/boundary.rs`). That residual
//! trust is the assumption `tcb.hw-proof.boundary-check-correct`.

use hnl_flat::{escape_token, CellKind, FlatNetlist};
use std::fmt;

/// The assumption id this module's [`check_single_clock`] checks, per netlist.
pub const SINGLE_CLOCK_DOMAIN: &str = "gate.single-clock-domain";
/// The assumption id this module's [`check_async_controls`] checks, per netlist.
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
    /// An asynchronous pin driven through a cell that is not a single-input `BUF`/`NOT`, with
    /// only the reset input and constants below it (a reconvergent function such as
    /// `AND(rst, NOT rst)`). `cell` is the first such cell on the path.
    AsyncNotAChain { flop: usize, pin: Pin, cell: usize },
    /// `check_boundary` was given the same name for the clock and the reset.
    ClockIsReset { name: String },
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
            BoundaryRefusal::AsyncNotAChain { flop, pin: p, cell } => write!(
                f,
                "the {} pin of flop {flop} goes through cell {cell}, which is not a \
                 single-input BUF or NOT: not the reset input, a constant or a BUF/NOT chain",
                pin(p)
            ),
            BoundaryRefusal::ClockIsReset { name } => {
                write!(f, "the clock and the reset are the same port {name}")
            }
        }
    }
}

impl std::error::Error for BoundaryRefusal {}

/// What a passing check saw, so a receipt can say how much was covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoundaryReport {
    /// How many flops were checked. `0` means the netlist is combinational (or cut), and the
    /// single-clock pass is **vacuous**: there was nothing to be wrong about.
    pub flops: usize,
    /// How many asynchronous `R` and `S` pins were checked (`0` for [`check_single_clock`]).
    pub async_pins: usize,
}

impl BoundaryReport {
    /// The single-clock claim is vacuous iff there were no flops: a pass over no flops says
    /// nothing about a clock. (Use this on the report of [`check_single_clock`].)
    pub fn single_clock_vacuous(&self) -> bool {
        self.flops == 0
    }

    /// The async-controls claim is vacuous iff there was no `R` or `S` pin to look at: a
    /// netlist of plain `DFF`s passes it with nothing checked. (Use this on the report of
    /// [`check_async_controls`].)
    pub fn async_vacuous(&self) -> bool {
        self.async_pins == 0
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
            if cell.ins.len() != cell.kind.arity() {
                return Err(BoundaryRefusal::Malformed(
                    "a cell has the wrong number of inputs for its kind",
                ));
            }
            let own = ids.c0 + j as u32;
            if cell.ins.iter().any(|&i| i >= own) {
                return Err(BoundaryRefusal::Malformed(
                    "a cell reads its own id or a later one",
                ));
            }
        }
        for fl in &net.flops {
            if fl.r.is_some() != fl.kind.has_r() || fl.s.is_some() != fl.kind.has_s() {
                return Err(BoundaryRefusal::Malformed(
                    "a flop's R or S pin does not match its kind",
                ));
            }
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

/// What an id is, as far as an asynchronous pin is concerned. Remembered per cell (cells are in
/// topological order, so one forward pass fills the table and no cone is walked twice).
///
/// When a cone mixes several, the worst wins: a flop output, then another input, then a
/// non-chain cell. That is the order the refusal reasons are reported in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// A constant, or a `BUF`/`NOT` chain of constants.
    Constant,
    /// The reset input, or a `BUF`/`NOT` chain ending at it. `inverted` is the polarity (an odd
    /// number of `NOT`s), kept because it is free; the report does not carry it.
    Reset { inverted: bool },
    /// A flop output is in the cone (the id of the first one).
    Flop(u32),
    /// An input other than the reset is in the cone (the id of the first one).
    Other(u32),
    /// A cell that is not a single-input `BUF`/`NOT` is on the path (the first such cell index).
    NotAChain(usize),
}

impl Class {
    /// Severity, for "the worst wins": larger is reported first.
    fn rank(self) -> u8 {
        match self {
            Class::Constant | Class::Reset { .. } => 0,
            Class::NotAChain(_) => 1,
            Class::Other(_) => 2,
            Class::Flop(_) => 3,
        }
    }
}

/// Check `gate.reset.async-controls-state-independent` on `net`: every `R` and `S` pin is the
/// input port `reset` itself, a constant, or a chain of single-input `BUF`/`NOT` cells ending
/// at one of those. Any other cell on the path is refused, even if only the reset and
/// constants feed it (`AND(rst, NOT rst)`).
///
/// The clock needs no special case: it is an input that is not the reset, so a reset derived
/// from the clock is refused like any other. This function does not know the clock's name; if
/// the caller passes the clock's own name as `reset`, the clock is simply "the reset input"
/// here. [`check_boundary`] refuses that call up front.
///
/// A netlist with no asynchronous pin passes (with `async_pins == 0`, which is
/// [`BoundaryReport::async_vacuous`]) and needs no reset port.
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
    // The class of an id, given the classes of the cells before it.
    let class_of = |id: u32, cells: &[Class]| -> Class {
        if id < 2 {
            Class::Constant
        } else if id == rst {
            Class::Reset { inverted: false }
        } else if id < ids.q0 {
            Class::Other(id)
        } else if id < ids.c0 {
            Class::Flop(id)
        } else {
            cells[(id - ids.c0) as usize]
        }
    };
    let mut cells: Vec<Class> = Vec::with_capacity(net.cells.len());
    for (j, cell) in net.cells.iter().enumerate() {
        let class = match (cell.kind, cell.ins.as_slice()) {
            // A chain link: BUF keeps the polarity, NOT flips it, anything bad passes through.
            (CellKind::Buf | CellKind::Not, &[input]) => {
                let flip = cell.kind == CellKind::Not;
                match class_of(input, &cells) {
                    Class::Reset { inverted } => Class::Reset {
                        inverted: inverted ^ flip,
                    },
                    other => other,
                }
            }
            // Anything else: worst input wins; if the inputs are all clean, the cell itself is
            // the offence.
            _ => {
                let worst = cell
                    .ins
                    .iter()
                    .map(|&i| class_of(i, &cells))
                    .max_by_key(|c| c.rank());
                match worst {
                    Some(c) if c.rank() > 0 => c,
                    _ => Class::NotAChain(j),
                }
            }
        };
        cells.push(class);
    }
    for &(k, p, id) in &pins {
        match class_of(id, &cells) {
            Class::Constant | Class::Reset { .. } => {}
            Class::Flop(q) => {
                return Err(BoundaryRefusal::AsyncFromFlop {
                    flop: k,
                    pin: p,
                    source: ids.source(net, q),
                })
            }
            Class::Other(i) => {
                return Err(BoundaryRefusal::AsyncFromOtherInput {
                    flop: k,
                    pin: p,
                    source: ids.source(net, i),
                })
            }
            Class::NotAChain(cell) => {
                return Err(BoundaryRefusal::AsyncNotAChain {
                    flop: k,
                    pin: p,
                    cell,
                })
            }
        }
    }
    Ok(BoundaryReport {
        flops: net.flops.len(),
        async_pins: pins.len(),
    })
}

/// Both checks, for a chip whose clock input is `clock` and reset input is `reset`.
/// Returns the report of each, or the first refusal (the clock claim is tried first). The
/// clock and the reset must be different ports: one port cannot be both, so the same name for
/// both is refused as [`BoundaryRefusal::ClockIsReset`] before anything else is looked at.
pub fn check_boundary(
    net: &FlatNetlist,
    clock: &str,
    reset: &str,
) -> Result<(BoundaryReport, BoundaryReport), BoundaryRefusal> {
    if clock == reset {
        return Err(BoundaryRefusal::ClockIsReset {
            name: escape_token(clock.as_bytes()),
        });
    }
    Ok((
        check_single_clock(net, clock)?,
        check_async_controls(net, reset)?,
    ))
}

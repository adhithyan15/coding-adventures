//! # Elaboration: reading the hierarchy a second time, on our own
//!
//! This module is half of the check.  It takes the **hierarchical** HNL source
//! ([`gate_netlist_format::Netlist`]) and works out, from the specification of the flat form
//! alone (HNLF section 5.1, HNL section "Naming scheme"), what the flattening of that source
//! must be.  It does **not** call `Netlist::flatten` and it does not call `from_netlist`.  It is a
//! second reading of the same specification, written differently:
//!
//! * `flatten` binds a child's port to the parent's bits as it walks, and produces a flat
//!   `Module` of renamed instances.  This module walks the same hierarchy by plain recursion and
//!   produces a **wire arena** plus a list of **leaves** (the primitive cells), with each leaf's
//!   pins pointing at wires.  No flat `Module` is built and no connection is re-spelled.
//! * `from_netlist` then numbers the result.  Here numbering is a separate step
//!   ([`crate::expected`]), done with a different data structure (an ordered set, not a heap).
//!
//! ```text
//!   top                                        wires (one per net bit)       leaves
//!   +-------------------------------+
//!   | a ---> u_x : half --+--> s    |          w0 = a[0]                    u_x_g1  AND2  A=w0 B=w1 Y=w3
//!   | b ---/   (a, b, s)  |         |          w1 = b[0]                    u_x_g2  XOR2  A=w0 B=w1 Y=w2
//!   +---------------------+---------+          w2 = s[0]   (u_x's s IS s)
//!                                              w3 = u_x_c   (fresh net)
//! ```
//!
//! A connected child port is the **same wire** as the parent's bit; an unconnected child port, and
//! every internal net of the child, is a fresh wire named `<prefix><name>`.  That sharing is how a
//! "crossed net" would show: two pins that should read one wire read two.
//!
//! ## Names
//!
//! The two name spaces of the specification are kept apart, as the specification keeps them:
//!
//! * **instance names**: a leaf inside instance `u_fa0` of the top is `u_fa0_<leaf>`; two levels
//!   deep, `u_h1_u_fa0_<leaf>`.  A top-level leaf keeps its name.
//! * **net names**: a fresh net is `<prefix><name>`.
//!
//! The joined name is not guaranteed unique (`a_b` + `c` against `a` + `b_c`), so on a clash a
//! numeric suffix `_1`, `_2`, ... is appended, in the order the hierarchy is visited (instances in
//! declaration order, depth first).  Instance names decide the order of flip-flops and the
//! tie-break between cells; net names are what the symbols of the flat file carry.
//!
//! ## What is refused here
//!
//! Anything that makes "the flattening of this source" undefined: an unknown cell type, a pin the
//! cell does not have, a width that does not match, a recursive hierarchy, a wire with two
//! drivers, a read of an undriven wire.  Those are [`SourceDefect`]s: the check says so and does
//! not guess.

use std::collections::{HashMap, HashSet};

use gate_netlist_format::{Direction, Instance, Module, Netlist};
use hnl_flat::{CellKind, FlopKind};

/// The deepest hierarchy the check will walk (the specification's own bound).
pub const MAX_DEPTH: usize = 64;
/// The most primitive instances the check will elaborate (the specification's own bound).
pub const MAX_LEAVES: usize = 100_000;
/// The most net bits the check will allocate (the specification's own bound).
pub const MAX_WIRES: usize = 1_000_000;

/// Why the hierarchical source has no well-defined flattening.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceDefect {
    /// The top module is not in the netlist.
    NoTop(String),
    /// An instance names a type that is neither a primitive nor a module of the netlist.
    UnknownType {
        /// The flat name of the instance.
        instance: String,
        /// The type it names.
        cell_type: String,
    },
    /// A module instantiates itself, directly or not.
    Recursive(String),
    /// The hierarchy is deeper than [`MAX_DEPTH`].
    TooDeep(String),
    /// More than [`MAX_LEAVES`] primitives or [`MAX_WIRES`] net bits.
    TooBig(&'static str),
    /// A connection names a net that is not declared, or a bit outside it.
    BadConnection {
        /// The flat name of the instance.
        instance: String,
        /// The pin.
        pin: String,
        /// What is wrong.
        why: String,
    },
    /// A pin the cell or module does not have.
    UnknownPin {
        /// The flat name of the instance.
        instance: String,
        /// The pin.
        pin: String,
    },
    /// A connection whose width differs from the pin's.
    WidthMismatch {
        /// The flat name of the instance.
        instance: String,
        /// The pin.
        pin: String,
        /// The pin's width.
        expected: u32,
        /// The connection's width.
        found: u32,
    },
    /// A cell kind HNLF v1 does not have: a latch, a tri-state, or an `inout` port.
    Unsupported(String),
    /// Two flat instances have the same name, so no order is defined.
    DuplicateName(String),
    /// A wire with two drivers.
    MultipleDrivers {
        /// The flat net name.
        net: String,
        /// The bit.
        bit: u32,
    },
    /// An input pin reads a wire nothing drives.
    Undriven {
        /// The flat name of the reading instance.
        instance: String,
        /// The pin.
        pin: String,
    },
    /// A primitive's required pin is not connected.
    Unconnected {
        /// The flat name of the instance.
        instance: String,
        /// The pin.
        pin: String,
    },
    /// An output port bit nothing drives.
    UndrivenOutput {
        /// The port.
        port: String,
        /// The bit.
        bit: u32,
    },
    /// The combinational cells contain a loop, so no order exists.
    Loop(String),
}

impl std::fmt::Display for SourceDefect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SourceDefect::NoTop(t) => write!(f, "top module `{t}` is not in the source"),
            SourceDefect::UnknownType {
                instance,
                cell_type,
            } => write!(f, "instance `{instance}` has unknown type `{cell_type}`"),
            SourceDefect::Recursive(m) => write!(f, "module `{m}` instantiates itself"),
            SourceDefect::TooDeep(i) => write!(
                f,
                "hierarchy deeper than {MAX_DEPTH} levels at instance `{i}`"
            ),
            SourceDefect::TooBig(what) => write!(f, "the source has too many {what} to check"),
            SourceDefect::BadConnection { instance, pin, why } => {
                write!(f, "pin {pin} of `{instance}`: {why}")
            }
            SourceDefect::UnknownPin { instance, pin } => {
                write!(
                    f,
                    "instance `{instance}` connects pin {pin}, which its type does not have"
                )
            }
            SourceDefect::WidthMismatch {
                instance,
                pin,
                expected,
                found,
            } => write!(
                f,
                "pin {pin} of `{instance}` is {expected} bits wide, its connection {found}"
            ),
            SourceDefect::Unsupported(what) => write!(f, "{what} has no HNLF form"),
            SourceDefect::DuplicateName(n) => write!(f, "two flat instances are named `{n}`"),
            SourceDefect::MultipleDrivers { net, bit } => {
                write!(f, "net bit {net}[{bit}] has more than one driver")
            }
            SourceDefect::Undriven { instance, pin } => {
                write!(
                    f,
                    "pin {pin} of `{instance}` reads a net bit nothing drives"
                )
            }
            SourceDefect::Unconnected { instance, pin } => {
                write!(f, "pin {pin} of `{instance}` is not connected")
            }
            SourceDefect::UndrivenOutput { port, bit } => {
                write!(f, "output port bit {port}[{bit}] is driven by nothing")
            }
            SourceDefect::Loop(i) => {
                write!(f, "cell `{i}` is part of, or reads, a combinational loop")
            }
        }
    }
}

/// An index into [`Elab::wires`]: one net bit of the flat design.
pub type Wire = usize;

/// What a primitive is, as far as HNLF is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// `CONST_0` or `CONST_1`: not a cell, its readers read id 0 or 1.
    Const(bool),
    /// A flip-flop.
    Flop(FlopKind),
    /// A combinational cell.
    Cell(CellKind),
}

/// One primitive instance of the flat design, found by walking the hierarchy.
#[derive(Clone, Debug)]
pub struct Leaf {
    /// The flat instance name (hierarchical path joined with `_`, clashes suffixed).
    pub name: String,
    /// The names of the module instances above it, outermost first (empty at the top).
    pub path: Vec<String>,
    /// Its own instance name inside its module.
    pub local: String,
    /// What it is.
    pub class: Class,
    /// The input pins in file order (`A B C D`, `A B S`, `D CLK R S`), with the wire each reads.
    pub pins: Vec<(&'static str, Wire)>,
    /// The wire its output (`Y`, or `Q` for a flop) drives, when connected.
    pub out: Option<Wire>,
}

/// One top-level port.
#[derive(Clone, Debug)]
pub struct TopPort {
    /// The name.
    pub name: String,
    /// The direction (never `Inout`).
    pub dir: Direction,
    /// One wire per bit, least significant first.
    pub wires: Vec<Wire>,
}

/// The result of reading the hierarchy: everything the numbering and the comparison need.
#[derive(Clone, Debug)]
pub struct Elab {
    /// The top module's name.
    pub top: String,
    /// The top ports in declaration order.
    pub ports: Vec<TopPort>,
    /// `(flat net name, bit)` of every wire.
    pub wires: Vec<(String, u32)>,
    /// The primitives, in the order the walk met them.
    pub leaves: Vec<Leaf>,
}

/// The input pins of a primitive, in the order of the file format (HNLF sections 1.1 and 1.2).
/// Written here from the specification, not taken from `hnl-flat`.
pub fn input_pins(class: Class) -> &'static [&'static str] {
    match class {
        Class::Const(_) => &[],
        Class::Flop(FlopKind::Dff) => &["D", "CLK"],
        Class::Flop(FlopKind::DffR) => &["D", "CLK", "R"],
        Class::Flop(FlopKind::DffS) => &["D", "CLK", "S"],
        Class::Flop(FlopKind::DffRs) => &["D", "CLK", "R", "S"],
        Class::Cell(CellKind::Buf | CellKind::Not) => &["A"],
        Class::Cell(
            CellKind::And2
            | CellKind::Or2
            | CellKind::Nand2
            | CellKind::Nor2
            | CellKind::Xor2
            | CellKind::Xnor2,
        ) => &["A", "B"],
        Class::Cell(
            CellKind::And3
            | CellKind::Or3
            | CellKind::Nand3
            | CellKind::Nor3
            | CellKind::Xor3
            | CellKind::Xnor3,
        ) => &["A", "B", "C"],
        Class::Cell(CellKind::And4 | CellKind::Or4 | CellKind::Nand4 | CellKind::Nor4) => {
            &["A", "B", "C", "D"]
        }
        Class::Cell(CellKind::Mux2) => &["A", "B", "S"],
    }
}

/// The output pin of a primitive.
fn output_pin(class: Class) -> &'static str {
    match class {
        Class::Flop(_) => "Q",
        _ => "Y",
    }
}

/// What a type name means: a primitive, a type HNLF refuses, or (by elimination) a module.
enum Kind {
    Leaf(Class),
    Refused(&'static str),
    Other,
}

fn classify(cell_type: &str) -> Kind {
    if let Some(k) = CellKind::from_name(cell_type.as_bytes()) {
        return Kind::Leaf(Class::Cell(k));
    }
    if let Some(k) = FlopKind::from_name(cell_type.as_bytes()) {
        return Kind::Leaf(Class::Flop(k));
    }
    match cell_type {
        "CONST_0" => Kind::Leaf(Class::Const(false)),
        "CONST_1" => Kind::Leaf(Class::Const(true)),
        "DLATCH" => Kind::Refused("a latch (DLATCH)"),
        "TBUF" => Kind::Refused("a tri-state buffer (TBUF)"),
        _ => Kind::Other,
    }
}

/// A set of used names that hands out `name`, then `name_1`, `name_2`, ...
struct Names {
    used: HashSet<String>,
    next: HashMap<String, u32>,
}

impl Names {
    fn new(initial: impl Iterator<Item = String>) -> Self {
        Names {
            used: initial.collect(),
            next: HashMap::new(),
        }
    }

    fn unique(&mut self, wanted: String) -> String {
        if self.used.insert(wanted.clone()) {
            return wanted;
        }
        let counter = self.next.entry(wanted.clone()).or_insert(1);
        loop {
            let candidate = format!("{wanted}_{counter}");
            *counter += 1;
            if self.used.insert(candidate.clone()) {
                return candidate;
            }
        }
    }
}

/// Local net or port name -> the wires of its bits.
type Scope = HashMap<String, Vec<Wire>>;

struct Walker<'a> {
    nl: &'a Netlist,
    wires: Vec<(String, u32)>,
    leaves: Vec<Leaf>,
    net_names: Names,
    inst_names: Names,
    stack: Vec<&'a str>,
    /// The instance names of the module instances being walked, outermost first.
    path: Vec<String>,
}

impl<'a> Walker<'a> {
    /// A new net of `width` bits named (uniquely) after `wanted`.
    fn fresh(&mut self, wanted: String, width: u32) -> Result<Vec<Wire>, SourceDefect> {
        if self.wires.len() + width as usize > MAX_WIRES {
            return Err(SourceDefect::TooBig("net bits"));
        }
        let name = self.net_names.unique(wanted);
        Ok(self.named(&name, width))
    }

    /// `width` wires of the net called `name`, without checking the name is new.
    fn named(&mut self, name: &str, width: u32) -> Vec<Wire> {
        (0..width)
            .map(|bit| {
                self.wires.push((name.to_string(), bit));
                self.wires.len() - 1
            })
            .collect()
    }

    /// The wires a connection names, bit by bit, or why it names none.
    fn resolve(
        scope: &Scope,
        flat: &str,
        pin: &str,
        net: &str,
        bits: &[u32],
    ) -> Result<Vec<Wire>, SourceDefect> {
        let bad = |why: String| SourceDefect::BadConnection {
            instance: flat.to_string(),
            pin: pin.to_string(),
            why,
        };
        let have = scope
            .get(net)
            .ok_or_else(|| bad(format!("net `{net}` is not declared")))?;
        bits.iter()
            .map(|&b| {
                have.get(b as usize).copied().ok_or_else(|| {
                    bad(format!(
                        "bit {b} is outside `{net}`, {} bits wide",
                        have.len()
                    ))
                })
            })
            .collect()
    }

    fn walk(
        &mut self,
        module: &'a Module,
        prefix: &str,
        scope: &Scope,
        depth: usize,
    ) -> Result<(), SourceDefect> {
        for inst in &module.instances {
            self.visit(inst, prefix, scope, depth)?;
        }
        Ok(())
    }

    fn flat_name(&mut self, prefix: &str, inst: &Instance) -> String {
        if prefix.is_empty() {
            inst.name.clone()
        } else {
            self.inst_names.unique(format!("{prefix}{}", inst.name))
        }
    }

    fn visit(
        &mut self,
        inst: &'a Instance,
        prefix: &str,
        scope: &Scope,
        depth: usize,
    ) -> Result<(), SourceDefect> {
        match classify(&inst.cell_type) {
            Kind::Leaf(class) => self.leaf(inst, class, prefix, scope),
            Kind::Refused(what) => Err(SourceDefect::Unsupported(what.to_string())),
            Kind::Other => {
                let Some(child) = self.nl.modules.get(&inst.cell_type) else {
                    return Err(SourceDefect::UnknownType {
                        instance: self.flat_name_peek(prefix, inst),
                        cell_type: inst.cell_type.clone(),
                    });
                };
                self.module_instance(inst, child, prefix, scope, depth)
            }
        }
    }

    /// The name an instance would have, for a message (no name is reserved).
    fn flat_name_peek(&self, prefix: &str, inst: &Instance) -> String {
        format!("{prefix}{}", inst.name)
    }

    fn leaf(
        &mut self,
        inst: &Instance,
        class: Class,
        prefix: &str,
        scope: &Scope,
    ) -> Result<(), SourceDefect> {
        if self.leaves.len() >= MAX_LEAVES {
            return Err(SourceDefect::TooBig("primitive instances"));
        }
        let name = self.flat_name(prefix, inst);
        let inputs = input_pins(class);
        let out_pin = output_pin(class);
        // Every connection must be a one-bit connection to a pin the primitive has.
        let mut pin_names: Vec<&String> = inst.connections.keys().collect();
        pin_names.sort();
        let mut by_pin: HashMap<&str, Wire> = HashMap::new();
        for pin in pin_names {
            let slice = &inst.connections[pin];
            if !inputs.contains(&pin.as_str()) && pin != out_pin {
                return Err(SourceDefect::UnknownPin {
                    instance: name,
                    pin: pin.clone(),
                });
            }
            if slice.bits.len() != 1 {
                return Err(SourceDefect::WidthMismatch {
                    instance: name,
                    pin: pin.clone(),
                    expected: 1,
                    found: slice.bits.len() as u32,
                });
            }
            let wires = Self::resolve(scope, &name, pin, &slice.net, &slice.bits)?;
            by_pin.insert(pin.as_str(), wires[0]);
        }
        let mut pins = Vec::with_capacity(inputs.len());
        for &pin in inputs {
            let Some(&w) = by_pin.get(pin) else {
                return Err(SourceDefect::Unconnected {
                    instance: name,
                    pin: pin.to_string(),
                });
            };
            pins.push((pin, w));
        }
        self.leaves.push(Leaf {
            name,
            path: self.path.clone(),
            local: inst.name.clone(),
            class,
            pins,
            out: by_pin.get(out_pin).copied(),
        });
        Ok(())
    }

    fn module_instance(
        &mut self,
        inst: &'a Instance,
        child: &'a Module,
        prefix: &str,
        scope: &Scope,
        depth: usize,
    ) -> Result<(), SourceDefect> {
        let flat = self.flat_name_peek(prefix, inst);
        if self.stack.contains(&inst.cell_type.as_str()) {
            return Err(SourceDefect::Recursive(inst.cell_type.clone()));
        }
        if depth + 1 >= MAX_DEPTH {
            return Err(SourceDefect::TooDeep(flat));
        }
        // What the parent binds to each pin of the child, checked against the child's port.
        let mut bound: HashMap<&str, Vec<Wire>> = HashMap::new();
        let mut pin_names: Vec<&String> = inst.connections.keys().collect();
        pin_names.sort();
        for pin in pin_names {
            let slice = &inst.connections[pin];
            let Some(port) = child.ports.iter().find(|p| &p.name == pin) else {
                return Err(SourceDefect::UnknownPin {
                    instance: flat,
                    pin: pin.clone(),
                });
            };
            if slice.bits.len() as u32 != port.width {
                return Err(SourceDefect::WidthMismatch {
                    instance: flat,
                    pin: pin.clone(),
                    expected: port.width,
                    found: slice.bits.len() as u32,
                });
            }
            let wires = Self::resolve(scope, &flat, pin, &slice.net, &slice.bits)?;
            bound.insert(pin.as_str(), wires);
        }
        let child_prefix = format!("{prefix}{}_", inst.name);
        let mut child_scope: Scope = HashMap::new();
        for port in &child.ports {
            if port.direction == Direction::Inout {
                return Err(SourceDefect::Unsupported(format!(
                    "inout port `{}` of module `{}`",
                    port.name, child.name
                )));
            }
            let wires = match bound.remove(port.name.as_str()) {
                Some(w) => w,
                None => self.fresh(format!("{child_prefix}{}", port.name), port.width)?,
            };
            child_scope.entry(port.name.clone()).or_insert(wires);
        }
        for net in &child.nets {
            if child_scope.contains_key(&net.name) {
                continue;
            }
            let wires = self.fresh(format!("{child_prefix}{}", net.name), net.width)?;
            child_scope.insert(net.name.clone(), wires);
        }
        self.stack.push(inst.cell_type.as_str());
        self.path.push(inst.name.clone());
        let done = self.walk(child, &child_prefix, &child_scope, depth + 1);
        self.path.pop();
        self.stack.pop();
        done
    }
}

/// Read the hierarchy below the top module of `nl` and return what its flattening must contain.
///
/// ```
/// use gate_netlist_format::{Direction, Instance, Module, NetSlice, Netlist, Port};
/// use hnl_flat_check::elaborate;
///
/// let mut m = Module::new("inv");
/// m.ports.push(Port::new("a", Direction::Input, 1));
/// m.ports.push(Port::new("y", Direction::Output, 1));
/// m.instances.push(
///     Instance::new("u0", "NOT")
///         .connect("A", NetSlice::single("a", 0))
///         .connect("Y", NetSlice::single("y", 0)),
/// );
/// let mut nl = Netlist::new("inv");
/// nl.modules.insert("inv".to_string(), m);
/// let e = elaborate(&nl).unwrap();
/// assert_eq!(e.leaves.len(), 1);
/// assert_eq!(e.leaves[0].name, "u0");
/// ```
pub fn elaborate(nl: &Netlist) -> Result<Elab, SourceDefect> {
    let top = nl
        .modules
        .get(&nl.top)
        .ok_or_else(|| SourceDefect::NoTop(nl.top.clone()))?;
    let mut w = Walker {
        nl,
        wires: Vec::new(),
        leaves: Vec::new(),
        net_names: Names::new(
            top.ports
                .iter()
                .map(|p| p.name.clone())
                .chain(top.nets.iter().map(|n| n.name.clone())),
        ),
        inst_names: Names::new(top.instances.iter().map(|i| i.name.clone())),
        stack: vec![nl.top.as_str()],
        path: Vec::new(),
    };
    // The top scope: ports first, then nets; on a repeated name the first declaration wins.
    let mut scope: Scope = HashMap::new();
    let mut ports = Vec::with_capacity(top.ports.len());
    let decls = top
        .ports
        .iter()
        .map(|p| (&p.name, p.width))
        .chain(top.nets.iter().map(|n| (&n.name, n.width)));
    for (name, width) in decls {
        if scope.contains_key(name) {
            continue;
        }
        if w.wires.len() + width as usize > MAX_WIRES {
            return Err(SourceDefect::TooBig("net bits"));
        }
        let wires = w.named(name, width);
        scope.insert(name.clone(), wires);
    }
    for p in &top.ports {
        if p.direction == Direction::Inout {
            return Err(SourceDefect::Unsupported(format!(
                "inout port `{}`",
                p.name
            )));
        }
        ports.push(TopPort {
            name: p.name.clone(),
            dir: p.direction,
            wires: scope.get(&p.name).cloned().unwrap_or_default(),
        });
    }
    w.walk(top, "", &scope, 0)?;
    Ok(Elab {
        top: nl.top.clone(),
        ports,
        wires: w.wires,
        leaves: w.leaves,
    })
}

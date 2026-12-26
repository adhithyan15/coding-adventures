//! # Elaboration: reading the hierarchy a second time, on our own
//!
//! This module is half of the check.  It takes the **hierarchical** HNL source
//! ([`gate_netlist_format::Netlist`]) and works out, from the specification of the flat form
//! (HNLF section 5.1, HNL section "Naming scheme"), what the flattening of that source must be.
//! It does not call `Netlist::flatten` and it does not call `from_netlist`.
//!
//! ## How this differs from `flatten`, and how it does not
//!
//! `flatten` walks the hierarchy once and **pushes** bindings down: each child is given a scope
//! that maps its port names to the parent's flat bits, and a counter-based name allocator hands
//! out names as the walk goes.  This module is built the other way round, in three passes:
//!
//! 1. **The instance tree.**  A plain recursion lists every module instance (a *node*, with its
//!    path of instance names) and every primitive (a *leaf*, hanging off a node).  No wire and no
//!    name exists yet.  The tree is also where recursion, depth, size and declaration defects are
//!    refused.
//! 2. **Names, from the paths.**  A leaf's wanted name is its path joined with `_`; a fresh net's
//!    wanted name is its node's path, `_`, and the net's name.  Where two wanted names are equal,
//!    the later one in visit order takes the smallest free `_1`, `_2`, ... against the **set** of
//!    names already taken.  There is no per-name counter and no scope: the rule is a property of
//!    the set.
//! 3. **Wires, resolved upward on demand.**  A leaf's pin names a net of its own module.  To find
//!    the wire, climb: if that net is a port the parent connected, the wire is what the parent's
//!    connection names, one level up; repeat.  The climb stops at the node that **owns** the net
//!    (an unconnected port, an internal net, or a top port), and the owner and the net are the
//!    wire's identity.  Nothing is bound in advance.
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
//! **What is shared with `flatten`, honestly.**  The *specification*: the joining with `_`, the
//! `_1`, `_2` suffix rule, "instances in declaration order, depth first", "top names are never
//! changed", "an unconnected child port becomes a fresh net named `<prefix><port>`", and that the
//! name spaces of instances and nets are separate and start from the top module's own names.
//! A misreading of those sentences would be made twice.  Also shared: the data model
//! (`Netlist`, `Module`, `Instance`) and the two functions `CellKind::from_name` and
//! `FlopKind::from_name` that say which type names are primitives.  Whether *those* map the names
//! correctly falls under `gate.primitives.correct`, not under this check.  What is **not** shared
//! is any code of the flattener: the traversal, the scope maps, the allocator and the binding.
//! `tests/random.rs` checks this reading against `flatten()` on seeded random hierarchies, and
//! `tests/independence.rs` checks that the sources never call the flattener or the converter.
//!
//! ## Names
//!
//! The two name spaces of the specification are kept apart:
//!
//! * **instance names**: a leaf inside instance `u_fa0` of the top is `u_fa0_<leaf>`; two levels
//!   deep, `u_h1_u_fa0_<leaf>`.  A top-level leaf keeps its name.  The set starts with every
//!   instance name of the top module, primitive or not.
//! * **net names**: a fresh net is `<prefix><name>`.  The set starts with the top module's ports
//!   and nets.
//!
//! Instance names decide the order of flip-flops and the tie-break between cells; net names are
//! what the symbols of the flat file carry.
//!
//! ## What is refused here
//!
//! Anything that makes "the flattening of this source" undefined: an unknown cell type, a pin the
//! cell does not have, a width that does not match, a recursive hierarchy, a hierarchy with more
//! than [`MAX_INSTANCES`] instances, a repeated declaration, a wire with two drivers, a read of an
//! undriven wire, a name the flat file could not carry.  Those are [`SourceDefect`]s: the check
//! says so and does not guess.
//!
//! **Not refused here:** the clock and reset rules of HNLF 5.1 step 8 (one clock, a top input,
//! never data; `R`/`S` state independent).  This module is not a validity oracle for the source.
//! They are enforced on the flat side instead: [`crate::check`] ends with `FlatNetlist::validate`,
//! and the flat file must equal the source's flattening, so a source that breaks the rules can
//! only be accepted together with a flat file that `validate` refuses, which is a refusal.

use std::collections::{HashMap, HashSet};

use gate_netlist_format::{Direction, Instance, Module, Netlist};
use hnl_flat::{CellKind, FlopKind};

/// The deepest hierarchy the check will walk (the specification's own bound).
pub const MAX_DEPTH: usize = 64;
/// The most primitive instances the check will elaborate (the specification's own bound).
pub const MAX_LEAVES: usize = 100_000;
/// The most net bits the check will allocate (the specification's own bound).
pub const MAX_WIRES: usize = 1_000_000;
/// The most instances of any kind (module instances and primitives) the walk will count, so that
/// a chain of modules that each instantiate the next twice cannot run for ever.
pub const MAX_INSTANCES: usize = 200_000;
/// The most candidate names tried while resolving clashes.
pub const MAX_PROBES: u64 = 2_000_000;
/// The longest name the flat file may carry (HNLF default limit).
pub const MAX_NAME_LEN: usize = 256;
/// The most elementary steps of the elaboration: connection bits checked, declarations read, and
/// bytes of generated names and paths built.  Instances alone do not bound the work (one instance
/// can connect thousands of bits, and every path is as long as its depth).
pub const MAX_ELAB_WORK: u64 = 8_000_000;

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
    /// More than [`MAX_LEAVES`] primitives, [`MAX_INSTANCES`] instances, [`MAX_WIRES`] net bits,
    /// [`MAX_PROBES`] name-clash probes or [`MAX_ELAB_WORK`] elementary steps.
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
    /// A module declares one name twice (two ports, a port and a net, two nets).  This includes
    /// a port declared as both an input and an output.
    DuplicateDeclaration {
        /// The module.
        module: String,
        /// The name.
        name: String,
    },
    /// A port or net declared with width 0 (HNLF has no such port, and a width-0 net would only
    /// cost a name).
    ZeroWidth {
        /// The module.
        module: String,
        /// The name.
        name: String,
    },
    /// A name that the flat file would carry, or an instance name, is outside the HNLF name
    /// grammar.
    BadName {
        /// Which name: `top`, `port` or `symbol`.
        what: &'static str,
        /// The name, escaped for display.
        name: String,
    },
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
            SourceDefect::DuplicateDeclaration { module, name } => {
                write!(f, "module `{module}` declares `{name}` more than once")
            }
            SourceDefect::ZeroWidth { module, name } => {
                write!(f, "`{name}` of module `{module}` is declared with width 0")
            }
            SourceDefect::BadName { what, name } => write!(
                f,
                "the {what} name {name} is outside the HNLF name grammar (or longer than {MAX_NAME_LEN} bytes)"
            ),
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

/// One module instance, found by the walk: a node of the instance tree.  Nodes do not carry their
/// path (that would cost nodes x depth x name length); a path is read off the parent chain when
/// it is needed.
struct Node<'a> {
    /// The key of the module in the netlist (what the instance's type names).
    key: &'a str,
    /// The instance's own name (empty at the top).
    local: &'a str,
    /// The node above and the instance in it that made this node (`None` at the top).
    up: Option<(usize, &'a Instance)>,
}

/// One primitive, found by the walk.
struct LeafSrc<'a> {
    node: usize,
    inst: &'a Instance,
    class: Class,
}

/// What a module declares: name -> (width, is a port).
type Decls<'a> = HashMap<&'a str, (u32, bool)>;

/// The identity of a wire: the node that owns the net, the net, the bit.
type Owner<'a> = (usize, &'a str, u32);

struct Tree<'a> {
    nl: &'a Netlist,
    nodes: Vec<Node<'a>>,
    leaves: Vec<LeafSrc<'a>>,
    decls: HashMap<&'a str, Decls<'a>>,
    stack: Vec<&'a str>,
    count: usize,
    work: u64,
}

/// Charge `n` elementary steps.
fn charge(work: &mut u64, n: u64) -> Result<(), SourceDefect> {
    *work = work.saturating_add(n);
    if *work > MAX_ELAB_WORK {
        return Err(SourceDefect::TooBig("elaboration steps"));
    }
    Ok(())
}

impl<'a> Tree<'a> {
    /// The instance names from the top down to `node`, outermost first (empty at the top).
    fn path(&self, mut node: usize) -> Vec<&'a str> {
        let mut out = Vec::new();
        while let Some((parent, _)) = self.nodes[node].up {
            out.push(self.nodes[node].local);
            node = parent;
        }
        out.reverse();
        out
    }

    /// The path joined, ready to prefix a local name (`""` at the top).
    fn prefix(&self, node: usize) -> String {
        let p = self.path(node);
        if p.is_empty() {
            String::new()
        } else {
            format!("{}_", p.join("_"))
        }
    }

    /// Record what `module` declares, once per module, refusing `inout` ports and repeats.
    fn declare(&mut self, key: &'a str, module: &'a Module, top: bool) -> Result<(), SourceDefect> {
        if self.decls.contains_key(key) {
            return Ok(());
        }
        let mut d: Decls<'a> = HashMap::new();
        charge(
            &mut self.work,
            (module.ports.len() + module.nets.len()) as u64,
        )?;
        for p in &module.ports {
            if p.direction == Direction::Inout {
                return Err(SourceDefect::Unsupported(if top {
                    format!("inout port `{}`", p.name)
                } else {
                    format!("inout port `{}` of module `{}`", p.name, module.name)
                }));
            }
        }
        let all = module
            .ports
            .iter()
            .map(|p| (p.name.as_str(), p.width, true))
            .chain(
                module
                    .nets
                    .iter()
                    .map(|n| (n.name.as_str(), n.width, false)),
            );
        for (name, width, is_port) in all {
            if width == 0 {
                return Err(SourceDefect::ZeroWidth {
                    module: module.name.clone(),
                    name: name.to_string(),
                });
            }
            if d.insert(name, (width, is_port)).is_some() {
                return Err(SourceDefect::DuplicateDeclaration {
                    module: module.name.clone(),
                    name: name.to_string(),
                });
            }
        }
        self.decls.insert(key, d);
        Ok(())
    }

    /// Is `net[bit]` declared in the module that node `node` is an instance of?
    fn check_bit(&self, node: usize, net: &str, bit: u32) -> Result<(), String> {
        let d = &self.decls[self.nodes[node].key];
        let Some(&(width, _)) = d.get(net) else {
            return Err(format!("net `{net}` is not declared"));
        };
        if bit >= width {
            return Err(format!("bit {bit} is outside `{net}`, {width} bits wide"));
        }
        Ok(())
    }

    /// Pass 1: list the module instances and the primitives below node `node`.
    fn grow(&mut self, node: usize, depth: usize) -> Result<(), SourceDefect> {
        let module = &self.nl.modules[self.nodes[node].key];
        let prefix = self.prefix(node);
        charge(&mut self.work, prefix.len() as u64)?;
        for inst in &module.instances {
            self.count += 1;
            if self.count > MAX_INSTANCES {
                return Err(SourceDefect::TooBig("instances"));
            }
            if !name_ok(&inst.name) {
                return Err(bad_name("instance", &inst.name));
            }
            match classify(&inst.cell_type) {
                Kind::Leaf(class) => {
                    if self.leaves.len() >= MAX_LEAVES {
                        return Err(SourceDefect::TooBig("primitive instances"));
                    }
                    self.leaves.push(LeafSrc { node, inst, class });
                }
                Kind::Refused(what) => return Err(SourceDefect::Unsupported(what.to_string())),
                Kind::Other => {
                    let peek = format!("{prefix}{}", inst.name);
                    let Some((key, child)) = self.nl.modules.get_key_value(&inst.cell_type) else {
                        return Err(SourceDefect::UnknownType {
                            instance: peek,
                            cell_type: inst.cell_type.clone(),
                        });
                    };
                    if self.stack.contains(&key.as_str()) {
                        return Err(SourceDefect::Recursive(inst.cell_type.clone()));
                    }
                    if depth + 1 >= MAX_DEPTH {
                        return Err(SourceDefect::TooDeep(peek));
                    }
                    self.declare(key.as_str(), child, false)?;
                    // Each connection must name a port of the child, of the child's width, and
                    // bits that exist in this module.
                    let mut pins: Vec<&String> = inst.connections.keys().collect();
                    pins.sort();
                    for pin in pins {
                        let slice = &inst.connections[pin];
                        let Some(port) = child.ports.iter().find(|p| &p.name == pin) else {
                            return Err(SourceDefect::UnknownPin {
                                instance: peek,
                                pin: pin.clone(),
                            });
                        };
                        if slice.bits.len() as u64 != u64::from(port.width) {
                            return Err(SourceDefect::WidthMismatch {
                                instance: peek,
                                pin: pin.clone(),
                                expected: port.width,
                                found: slice.bits.len() as u32,
                            });
                        }
                        charge(&mut self.work, slice.bits.len() as u64)?;
                        for &b in &slice.bits {
                            self.check_bit(node, &slice.net, b).map_err(|why| {
                                SourceDefect::BadConnection {
                                    instance: peek.clone(),
                                    pin: pin.clone(),
                                    why,
                                }
                            })?;
                        }
                    }
                    self.nodes.push(Node {
                        key: key.as_str(),
                        local: inst.name.as_str(),
                        up: Some((node, inst)),
                    });
                    let child_ix = self.nodes.len() - 1;
                    self.stack.push(key.as_str());
                    let done = self.grow(child_ix, depth + 1);
                    self.stack.pop();
                    done?;
                }
            }
        }
        Ok(())
    }

    /// Pass 3: climb from `net[bit]` of node `node` to the node that owns the wire.
    fn owner(&self, mut node: usize, mut net: &'a str, mut bit: u32) -> Owner<'a> {
        loop {
            let is_port = self.decls[self.nodes[node].key]
                .get(net)
                .is_some_and(|&(_, p)| p);
            match (is_port, self.nodes[node].up) {
                (true, Some((parent, inst))) => match inst.connections.get(net) {
                    Some(slice) => {
                        bit = slice.bits[bit as usize];
                        net = slice.net.as_str();
                        node = parent;
                    }
                    None => return (node, net, bit),
                },
                _ => return (node, net, bit),
            }
        }
    }
}

/// Take `wanted`, or the smallest `wanted_1`, `wanted_2`, ... that `taken` does not hold yet.
fn claim(
    taken: &mut HashSet<String>,
    wanted: String,
    probes: &mut u64,
    work: &mut u64,
) -> Result<String, SourceDefect> {
    charge(work, wanted.len() as u64 + 1)?;
    if taken.insert(wanted.clone()) {
        return Ok(wanted);
    }
    for k in 1u64.. {
        *probes += 1;
        if *probes > MAX_PROBES {
            return Err(SourceDefect::TooBig("name clashes"));
        }
        // Each probe builds and hashes a fresh `wanted_k`: charge its bytes too, so a source
        // built to clash cannot spend the probe bound copying long names for free.
        charge(work, wanted.len() as u64 + 8)?;
        let candidate = format!("{wanted}_{k}");
        if taken.insert(candidate.clone()) {
            return Ok(candidate);
        }
    }
    unreachable!("the loop above returns or errs")
}

/// A name the flat file may carry: HNLF's own grammar, restated.
fn name_ok(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() <= MAX_NAME_LEN
        && matches!(b.first(), Some(c) if c.is_ascii_alphabetic() || *c == b'_')
        && b[1..]
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'$'))
}

fn bad_name(what: &'static str, name: &str) -> SourceDefect {
    SourceDefect::BadName {
        what,
        name: format!("{name:?}"),
    }
}

/// Hands out wires: one per `(owner node, net, bit)`.
struct Arena<'a> {
    index: HashMap<Owner<'a>, Wire>,
    wires: Vec<(String, u32)>,
}

impl<'a> Arena<'a> {
    fn wire(
        &mut self,
        key: Owner<'a>,
        names: &HashMap<(usize, &'a str), String>,
    ) -> Result<Wire, SourceDefect> {
        if let Some(&w) = self.index.get(&key) {
            return Ok(w);
        }
        if self.wires.len() >= MAX_WIRES {
            return Err(SourceDefect::TooBig("net bits"));
        }
        let name = names[&(key.0, key.1)].clone();
        self.wires.push((name, key.2));
        self.index.insert(key, self.wires.len() - 1);
        Ok(self.wires.len() - 1)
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
    let (top_key, top) = nl
        .modules
        .get_key_value(&nl.top)
        .ok_or_else(|| SourceDefect::NoTop(nl.top.clone()))?;
    if !name_ok(&nl.top) {
        return Err(bad_name("top", &nl.top));
    }
    let mut tree = Tree {
        nl,
        nodes: vec![Node {
            key: top_key.as_str(),
            local: "",
            up: None,
        }],
        leaves: Vec::new(),
        decls: HashMap::new(),
        stack: vec![top_key.as_str()],
        count: 0,
        work: 0,
    };
    tree.declare(top_key.as_str(), top, true)?;
    tree.grow(0, 0)?;

    // ---- pass 2: names, from the paths ---------------------------------------------------------
    let mut probes = 0u64;
    let mut work = tree.work;
    let mut inst_taken: HashSet<String> = top.instances.iter().map(|i| i.name.clone()).collect();
    let mut leaf_names = Vec::with_capacity(tree.leaves.len());
    for l in &tree.leaves {
        let name = if l.node == 0 {
            l.inst.name.clone()
        } else {
            let wanted = format!("{}{}", tree.prefix(l.node), l.inst.name);
            claim(&mut inst_taken, wanted, &mut probes, &mut work)?
        };
        leaf_names.push(name);
    }
    let mut net_taken: HashSet<String> = top
        .ports
        .iter()
        .map(|p| p.name.clone())
        .chain(top.nets.iter().map(|n| n.name.clone()))
        .collect();
    // The flat name of every net some node owns.
    let mut net_names: HashMap<(usize, &str), String> = HashMap::new();
    let mut bits = 0usize;
    for p in &top.ports {
        net_names.insert((0, p.name.as_str()), p.name.clone());
    }
    for n in &top.nets {
        net_names.insert((0, n.name.as_str()), n.name.clone());
    }
    for (ix, node) in tree.nodes.iter().enumerate().skip(1) {
        let module = &nl.modules[node.key];
        let (_, inst) = node.up.expect("every node but the top has a parent");
        let prefix = tree.prefix(ix);
        let ports = module
            .ports
            .iter()
            .filter(|p| !inst.connections.contains_key(&p.name))
            .map(|p| (p.name.as_str(), p.width));
        let nets = module.nets.iter().map(|n| (n.name.as_str(), n.width));
        for (name, width) in ports.chain(nets) {
            bits = bits.saturating_add(width as usize);
            if bits > MAX_WIRES {
                return Err(SourceDefect::TooBig("net bits"));
            }
            let flat = claim(
                &mut net_taken,
                format!("{prefix}{name}"),
                &mut probes,
                &mut work,
            )?;
            net_names.insert((ix, name), flat);
        }
    }

    // ---- pass 3: wires, resolved upward on demand ------------------------------------------------
    let mut arena = Arena {
        index: HashMap::new(),
        wires: Vec::new(),
    };
    let mut ports = Vec::with_capacity(top.ports.len());
    for p in &top.ports {
        if !name_ok(&p.name) {
            return Err(bad_name("port", &p.name));
        }
        let mut wires = Vec::new();
        for bit in 0..p.width {
            wires.push(arena.wire((0, p.name.as_str(), bit), &net_names)?);
        }
        ports.push(TopPort {
            name: p.name.clone(),
            dir: p.direction,
            wires,
        });
    }
    let mut leaves = Vec::with_capacity(tree.leaves.len());
    for (l, name) in tree.leaves.iter().zip(leaf_names) {
        let inputs = input_pins(l.class);
        let out_pin = output_pin(l.class);
        let mut pin_names: Vec<&String> = l.inst.connections.keys().collect();
        pin_names.sort();
        let mut by_pin: HashMap<&str, Wire> = HashMap::new();
        for pin in pin_names {
            let slice = &l.inst.connections[pin];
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
            charge(&mut work, 1)?;
            tree.check_bit(l.node, &slice.net, slice.bits[0])
                .map_err(|why| SourceDefect::BadConnection {
                    instance: name.clone(),
                    pin: pin.clone(),
                    why,
                })?;
            let owner = tree.owner(l.node, slice.net.as_str(), slice.bits[0]);
            by_pin.insert(pin.as_str(), arena.wire(owner, &net_names)?);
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
        let out = by_pin.get(out_pin).copied();
        if let (Class::Flop(_), Some(q)) = (l.class, out) {
            if !name_ok(&arena.wires[q].0) {
                return Err(bad_name("symbol", &arena.wires[q].0));
            }
        }
        let path = tree.path(l.node);
        charge(&mut work, path.iter().map(|p| p.len() as u64 + 1).sum())?;
        leaves.push(Leaf {
            name,
            path: path.iter().map(|p| p.to_string()).collect(),
            local: l.inst.name.clone(),
            class: l.class,
            pins,
            out,
        });
    }
    Ok(Elab {
        top: nl.top.clone(),
        ports,
        wires: arena.wires,
        leaves,
    })
}

//! # SafeX-smith: a random generator of valid IR, with mutation
//!
//! In the spirit of Csmith: not random bytes, but random **valid** patterns,
//! so that the interesting code behind the validator gets exercised.
//!
//! The generator first builds an owned [`Tree`], because a tree is easy to
//! rewrite (the mutations and the metamorphic transforms all work on it), and
//! only then writes it into the crate's arena with [`Tree::pattern`].
//!
//! Where choices come from is injected through [`Choices`]: the tests pass a
//! seeded generator, the fuzz targets pass the fuzzer's bytes. This file
//! depends on nothing but `safex_vm`, so both can include it.
//!
//! ## Swarm testing
//!
//! If every run may use every feature, rare combinations stay rare: a tree
//! with no choice anywhere almost never appears. So [`Config::swarm`] switches
//! a random subset of features **off** for one pattern.

use safex_vm::ir::{LineFamily, NodeId, PositionKind};
use safex_vm::{Extent, Ir, Pattern};

/// A source of decisions.
pub trait Choices {
    /// A number in `0..n`, for `n >= 1`.
    fn below(&mut self, n: u64) -> u64;
}

/// Feature bits for [`Config::features`].
pub mod feature {
    pub const LITERAL: u32 = 1 << 0;
    pub const SET: u32 = 1 << 1;
    pub const SEQ: u32 = 1 << 2;
    pub const CHOICE: u32 = 1 << 3;
    pub const REPEAT: u32 = 1 << 4;
    pub const UNBOUNDED: u32 = 1 << 5;
    pub const CAPTURE: u32 = 1 << 6;
    pub const EMPTY: u32 = 1 << 7;
    pub const TEXT_ANCHORS: u32 = 1 << 8;
    pub const LINE_ANCHORS: u32 = 1 << 9;
    pub const BREAKS: u32 = 1 << 10;
    pub const UNICODE: u32 = 1 << 11;
    pub const SCAN: u32 = 1 << 12;
    /// Word boundaries, and a space for them to lie beside.
    pub const WORD: u32 = 1 << 13;
    /// `after` and `before` windows.
    pub const CONTEXT: u32 = 1 << 14;
    /// How many bits there are.
    pub const COUNT: u32 = 15;
    pub const ALL: u32 = (1 << COUNT) - 1;
    /// `the same text as`, and balanced delimiters. Opt-in: they are not in
    /// `ALL`, so that the suites seeded before they existed draw what they
    /// always drew.
    pub const EQUAL: u32 = 1 << 15;
    pub const NESTED: u32 = 1 << 16;
}

/// The knobs.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Maximum tree depth.
    pub depth: u32,
    /// Most children of a `Seq` or `Choice`.
    pub width: u64,
    /// Largest repetition minimum, and largest `max - min`.
    pub bound: u64,
    /// Most ranges in a set.
    pub set_size: u64,
    /// Which [`feature`]s may appear.
    pub features: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            depth: 4,
            width: 3,
            bound: 3,
            set_size: 3,
            features: feature::ALL,
        }
    }
}

impl Config {
    /// The same knobs with a random subset of features switched off.
    pub fn swarm(self, c: &mut dyn Choices) -> Self {
        let mut features = self.features;
        for bit in 0..feature::COUNT {
            if c.below(3) == 0 {
                features &= !(1 << bit);
            }
        }
        Self { features, ..self }
    }

    fn has(&self, bit: u32) -> bool {
        self.features & bit != 0
    }
}

/// An owned pattern tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Tree {
    Literal(String),
    Set(Vec<(u32, u32)>),
    Seq(Vec<Tree>),
    Choice(Vec<Tree>),
    Repeat(Box<Tree>, u32, Option<u32>),
    Capture(String, Box<Tree>),
    Position(PositionKind),
    /// `text up to` the stops, and whether it consumes one.
    Scan(Vec<String>, bool),
    /// A window: `(behind, negated, what is looked for)`.
    Context(bool, bool, Box<Tree>),
    /// `the same text as` one of the captures surely passed by now; the
    /// number picks which. With none, the empty string.
    Same(u32),
    /// `nested` to a depth, with the content set.
    Nested(u32, Vec<(u32, u32)>),
}

impl Tree {
    /// Write the tree into `ir`, children first. (Recursive: the generator's
    /// trees are shallow. The crate under test never recurses.)
    pub fn emit(&self, ir: &mut Ir) -> NodeId {
        self.emit_after(ir, &mut Vec::new())
    }

    /// [`Self::emit`], knowing which captures are surely passed: `passed`
    /// gains those this tree surely passes.
    fn emit_after(&self, ir: &mut Ir, passed: &mut Vec<String>) -> NodeId {
        match self {
            Self::Literal(text) => ir.literal(text),
            Self::Set(ranges) => ir.add(safex_vm::NodeKind::Set {
                ranges: ranges.clone(),
            }),
            Self::Seq(children) => {
                let ids: Vec<NodeId> = children.iter().map(|c| c.emit_after(ir, passed)).collect();
                ir.seq(&ids)
            }
            Self::Choice(children) => {
                // What one branch captures is not surely passed after it.
                let ids: Vec<NodeId> = children
                    .iter()
                    .map(|c| c.emit_after(ir, &mut passed.clone()))
                    .collect();
                ir.choice(&ids)
            }
            Self::Repeat(child, min, max) => {
                let id = child.emit_after(ir, &mut passed.clone());
                ir.repeat(id, *min, *max)
            }
            Self::Capture(name, child) => {
                let id = child.emit_after(ir, passed);
                passed.push(name.clone());
                ir.capture(name, id)
            }
            Self::Position(kind) => ir.position(*kind),
            Self::Scan(stops, include) => ir.add(safex_vm::NodeKind::ScanUpTo {
                stops: stops.clone(),
                include: *include,
            }),
            Self::Context(behind, negated, child) => {
                let id = child.emit_after(ir, &mut passed.clone());
                ir.context(*behind, *negated, id)
            }
            Self::Same(pick) => match passed.len() {
                0 => ir.seq(&[]),
                n => ir.same_text(&passed[*pick as usize % n]),
            },
            Self::Nested(depth, ranges) => {
                let content = ir.add(safex_vm::NodeKind::Set {
                    ranges: ranges.clone(),
                });
                ir.nested('(', ')', *depth, content)
            }
        }
    }

    pub fn pattern(&self, extent: Extent) -> Pattern {
        let mut ir = Ir::new();
        let root = self.emit(&mut ir);
        ir.finish(root, extent)
    }

    pub fn children(&self) -> Vec<&Tree> {
        match self {
            Self::Seq(c) | Self::Choice(c) => c.iter().collect(),
            Self::Repeat(c, ..) | Self::Capture(_, c) | Self::Context(_, _, c) => vec![c],
            _ => Vec::new(),
        }
    }

    pub fn children_mut(&mut self) -> Vec<&mut Tree> {
        match self {
            Self::Seq(c) | Self::Choice(c) => c.iter_mut().collect(),
            Self::Repeat(c, ..) | Self::Capture(_, c) | Self::Context(_, _, c) => vec![c],
            _ => Vec::new(),
        }
    }

    /// Number of nodes.
    pub fn count(&self) -> u64 {
        1 + self.children().iter().map(|c| c.count()).sum::<u64>()
    }

    /// The `n`th node in preorder.
    pub fn nth_mut(&mut self, n: u64) -> Option<&mut Tree> {
        if n == 0 {
            return Some(self);
        }
        let mut left = n - 1;
        for child in self.children_mut() {
            let size = child.count();
            if left < size {
                return child.nth_mut(left);
            }
            left -= size;
        }
        None
    }

    /// Make a window's content one a window may hold.
    fn windowed(&mut self) {
        match self {
            Tree::Capture(_, child) | Tree::Context(_, _, child) => {
                *self = std::mem::replace(&mut **child, Tree::Seq(Vec::new()));
                return self.windowed();
            }
            Tree::Scan(stops, _) => *self = Tree::Literal(stops[0].clone()),
            Tree::Same(_) | Tree::Nested(..) => *self = Tree::Seq(Vec::new()),
            Tree::Repeat(_, min, max @ None) => *max = Some(*min + 1),
            _ => {}
        }
        for child in self.children_mut() {
            child.windowed();
        }
    }

    /// Make a rewritten tree valid again: drop captures that ended up inside
    /// a repetition that can run twice, give every capture its own name, and
    /// take out of windows what they may not hold.
    pub fn sanitize(&mut self) {
        fn walk(t: &mut Tree, repeated: bool, next: &mut usize) {
            if let Tree::Capture(name, child) = t {
                if repeated {
                    let child = std::mem::replace(&mut **child, Tree::Seq(Vec::new()));
                    *t = child;
                    return walk(t, repeated, next);
                }
                *next += 1;
                *name = format!("c{next}");
            }
            if let Tree::Context(_, _, child) = t {
                child.windowed();
            }
            let repeated =
                repeated || matches!(t, Tree::Repeat(_, _, max) if max.is_none_or(|m| m > 1));
            for child in t.children_mut() {
                walk(child, repeated, next);
            }
        }
        walk(self, false, &mut 0);
    }
}

fn letter(c: &mut dyn Choices, config: &Config) -> char {
    if config.has(feature::NESTED) && c.below(3) == 0 {
        return if c.below(2) == 0 { '(' } else { ')' };
    }
    let pick = c.below(16);
    match pick {
        11 if config.has(feature::WORD) => ' ',
        12 | 13 if config.has(feature::BREAKS) => ['\n', '\r'][(pick - 12) as usize],
        14 if config.has(feature::UNICODE) => '\u{301}',
        15 if config.has(feature::UNICODE) => '\u{10FFFF}',
        0..=5 => 'a',
        6..=9 => 'b',
        _ => 'c',
    }
}

/// A short input over the letters the patterns are about.
pub fn text(c: &mut dyn Choices, config: &Config, longest: u64) -> String {
    let length = c.below(longest + 1);
    (0..length).map(|_| letter(c, config)).collect()
}

fn set(c: &mut dyn Choices, config: &Config) -> Tree {
    let mut picked: Vec<u32> = (0..1 + c.below(config.set_size.max(1)))
        .map(|_| u32::from(letter(c, config)))
        .collect();
    if config.has(feature::UNICODE) && c.below(8) == 0 {
        // Everything, split around the surrogates.
        return Tree::Set(vec![(0, 0xD7FF), (0xE000, 0x10_FFFF)]);
    }
    picked.sort_unstable();
    picked.dedup();
    // Canonical: sorted, apart and not touching, so join neighbours.
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for p in picked {
        match ranges.last_mut() {
            Some(last) if last.1 + 1 == p => last.1 = p,
            _ => ranges.push((p, p)),
        }
    }
    Tree::Set(ranges)
}

/// One or two stops of one to three letters, neither inside the other.
fn scan(c: &mut dyn Choices, config: &Config) -> Tree {
    let mut stops: Vec<String> = Vec::new();
    for _ in 0..1 + c.below(2) {
        let length = 1 + c.below(3);
        let stop: String = (0..length).map(|_| letter(c, config)).collect();
        if !stops
            .iter()
            .any(|s| s.contains(&stop) || stop.contains(s.as_str()))
        {
            stops.push(stop);
        }
    }
    Tree::Scan(stops, c.below(2) == 0)
}

/// Balanced `(` `)` to a small depth; the content may name a delimiter, which
/// must then never be content.
fn group(c: &mut dyn Choices, config: &Config) -> Tree {
    let content = match c.below(3) {
        0 => vec![(0, 0xD7FF), (0xE000, 0x10_FFFF)],
        1 => vec![(u32::from('a'), u32::from('b'))],
        _ => vec![(u32::from('('), u32::from(')'))],
    };
    let depth = 1 + c.below(config.bound.max(1)) as u32;
    Tree::Nested(depth.min(8), content)
}

fn leaf(c: &mut dyn Choices, config: &Config) -> Tree {
    // Asked first, and only when switched on: nothing is drawn otherwise.
    if config.features & (feature::EQUAL | feature::NESTED) != 0 {
        match c.below(8) {
            0 | 1 if config.has(feature::EQUAL) => return Tree::Same(c.below(4) as u32),
            2 if config.has(feature::NESTED) => return group(c, config),
            _ => {}
        }
    }
    for _ in 0..8 {
        match c.below(12) {
            10 if config.has(feature::WORD) => {
                return Tree::Position(if c.below(3) == 0 {
                    PositionKind::NotWordBoundary
                } else {
                    PositionKind::WordBoundary
                });
            }
            11 if config.has(feature::CONTEXT) => {
                let inside = Config {
                    depth: 2,
                    bound: config.bound.min(3),
                    features: config.features
                        & !(feature::CAPTURE
                            | feature::SCAN
                            | feature::CONTEXT
                            | feature::UNBOUNDED),
                    ..*config
                };
                let child = node(c, &inside, inside.depth);
                return Tree::Context(c.below(2) == 0, c.below(2) == 0, Box::new(child));
            }
            8 if config.has(feature::SCAN) => return scan(c, config),
            // Mostly followed by its stop, as `text up to X` is in SafeX.
            9 if config.has(feature::SCAN) => {
                let Tree::Scan(stops, _) = scan(c, config) else {
                    continue;
                };
                let stop = Tree::Literal(stops[0].clone());
                return Tree::Seq(vec![Tree::Scan(stops, false), stop]);
            }
            0..=2 if config.has(feature::LITERAL) => {
                let length = 1 + c.below(3) / 2;
                return Tree::Literal((0..length).map(|_| letter(c, config)).collect());
            }
            3..=4 if config.has(feature::SET) => return set(c, config),
            5 if config.has(feature::EMPTY) => return Tree::Seq(Vec::new()),
            6 if config.has(feature::TEXT_ANCHORS) => {
                return Tree::Position(if c.below(2) == 0 {
                    PositionKind::StartOfText
                } else {
                    PositionKind::EndOfText
                });
            }
            7 if config.has(feature::LINE_ANCHORS) => {
                return Tree::Position(if c.below(2) == 0 {
                    PositionKind::StartOfLine(LineFamily::Safex)
                } else {
                    PositionKind::EndOfLine(LineFamily::Safex)
                });
            }
            _ => {}
        }
    }
    Tree::Literal("a".into())
}

fn node(c: &mut dyn Choices, config: &Config, depth: u32) -> Tree {
    if depth <= 1 {
        return leaf(c, config);
    }
    let many = |c: &mut dyn Choices, least: u64| -> Vec<Tree> {
        let n = least + c.below(config.width.max(least) - least + 1);
        (0..n).map(|_| node(c, config, depth - 1)).collect()
    };
    match c.below(12) {
        0..=2 => leaf(c, config),
        3..=4 if config.has(feature::SEQ) => Tree::Seq(many(c, 2)),
        5..=6 if config.has(feature::CHOICE) => Tree::Choice(many(c, 1)),
        7..=9 if config.has(feature::REPEAT) => {
            let min = c.below(config.bound) as u32;
            let max = if config.has(feature::UNBOUNDED) && c.below(3) == 0 {
                None
            } else {
                Some(min + c.below(config.bound) as u32)
            };
            Tree::Repeat(Box::new(node(c, config, depth - 1)), min, max)
        }
        10..=11 if config.has(feature::CAPTURE) => {
            Tree::Capture(String::new(), Box::new(node(c, config, depth - 1)))
        }
        _ => leaf(c, config),
    }
}

/// A random valid tree.
pub fn tree(c: &mut dyn Choices, config: &Config) -> Tree {
    let mut t = node(c, config, config.depth);
    t.sanitize();
    t
}

/// One of the four extents.
pub fn extent(c: &mut dyn Choices) -> Extent {
    match c.below(6) {
        0 => Extent::WholeText,
        1 => Extent::AtStart,
        2 => Extent::EachLine(LineFamily::Safex),
        _ => Extent::Search,
    }
}

/// The tree mutations of the hostile suite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mutation {
    /// Exchange two subtrees.
    Swap,
    /// Move a repetition bound by one.
    Bound,
    /// Put `optional empty` next to some node.
    OptionalEmpty,
    /// Repeat a branch of a choice (making one, if there is none).
    DuplicateBranch,
}

pub const MUTATIONS: [Mutation; 4] = [
    Mutation::Swap,
    Mutation::Bound,
    Mutation::OptionalEmpty,
    Mutation::DuplicateBranch,
];

/// Apply one mutation somewhere. The result is valid IR again.
pub fn mutate(c: &mut dyn Choices, t: &mut Tree, mutation: Mutation) {
    let count = t.count();
    let start = c.below(count);
    // The first node from a random start that the mutation applies to.
    let at = (0..count)
        .map(|i| (start + i) % count)
        .find(|&i| {
            let node = t.nth_mut(i).expect("in range");
            match mutation {
                Mutation::Bound => matches!(node, Tree::Repeat(..)),
                Mutation::DuplicateBranch => matches!(node, Tree::Choice(_)),
                Mutation::Swap | Mutation::OptionalEmpty => true,
            }
        })
        .unwrap_or(start);
    match mutation {
        Mutation::Swap => {
            // Copies, so that swapping a node with its own subtree is fine.
            let other = c.below(count);
            let a = t.nth_mut(at).expect("in range").clone();
            let b = t.nth_mut(other).expect("in range").clone();
            let (low, high, low_new, high_new) = if at < other {
                (at, other, b, a)
            } else {
                (other, at, a, b)
            };
            // Write the later one first: preorder numbers before it hold.
            if let Some(node) = t.nth_mut(high) {
                *node = high_new;
            }
            if low != high {
                if let Some(node) = t.nth_mut(low) {
                    *node = low_new;
                }
            }
        }
        Mutation::Bound => {
            if let Some(Tree::Repeat(_, min, max)) = t.nth_mut(at) {
                match (c.below(4), max) {
                    (0, _) => *min = min.saturating_sub(1),
                    (1, max) => {
                        *min += 1;
                        if let Some(max) = max {
                            *max = (*max).max(*min);
                        }
                    }
                    (2, Some(max)) => *max = max.saturating_sub(1).max(*min),
                    (_, Some(max)) => *max += 1,
                    (_, max @ None) => *max = Some(*min + 1),
                }
            }
        }
        Mutation::OptionalEmpty => {
            let node = t.nth_mut(at).expect("in range");
            let old = std::mem::replace(node, Tree::Seq(Vec::new()));
            let empty = Tree::Repeat(Box::new(Tree::Seq(Vec::new())), 0, Some(1));
            *node = Tree::Seq(if c.below(2) == 0 {
                vec![empty, old]
            } else {
                vec![old, empty]
            });
        }
        Mutation::DuplicateBranch => {
            let node = t.nth_mut(at).expect("in range");
            if let Tree::Choice(branches) = node {
                let copy = branches[c.below(branches.len() as u64) as usize].clone();
                branches.push(copy);
            } else {
                let old = std::mem::replace(node, Tree::Seq(Vec::new()));
                *node = Tree::Choice(vec![old.clone(), old]);
            }
        }
    }
    t.sanitize();
}

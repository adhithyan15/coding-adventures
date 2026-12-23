//! # The ambiguity check against an SMT solver
//!
//! A second opinion that shares nothing with the checker but the definition.
//! For small capture-free patterns over `{a, b}`, "some text has two readings
//! with different results" means "some choice has two branches that match the
//! same span of a text the whole pattern matches". That is written here as
//! booleans over the spans of a text of `n` letters and given to the `z3`
//! program, which looks for the letters.
//!
//! ```text
//! m(node, i, j)    node matches text[i..j]
//! ctx(node, i, j)  some reading of the whole text uses node over text[i..j]
//! ambiguous        ctx(choice, i, j) and m(b1, i, j) and m(b2, i, j)
//! ```
//!
//! **Bounded:** texts of at most [`LONGEST`] letters. Not covered: captures,
//! positions, windows, scans, comparisons, and unbounded repetition of
//! something that can match nothing.
//!
//! Ignored by default because it needs `z3` on the `PATH`:
//!
//! ```text
//! cargo test --release -p safex-vm --test z3_crosscheck -- --ignored --nocapture
//! ```

#![allow(clippy::needless_range_loop)] // spans are indexed by both ends

use safex_vm::ir::AmbiguityPolicy;
use safex_vm::{AmbiguityAnalysis, CheckedPattern, Extent, Ir, Limits, NodeId};
use std::fmt::Write as _;
use std::process::Command;

const LONGEST: usize = 5;
const PATTERNS: usize = 2_000;

enum Tree {
    Literal(Vec<bool>),
    /// Does it hold `a`, and `b`?
    Set(bool, bool),
    Seq(Vec<Tree>),
    Choice(Vec<Tree>),
    Repeat(Box<Tree>, u32, Option<u32>),
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

fn nullable(tree: &Tree) -> bool {
    match tree {
        Tree::Literal(_) | Tree::Set(..) => false,
        Tree::Seq(c) => c.iter().all(nullable),
        Tree::Choice(c) => c.iter().any(nullable),
        Tree::Repeat(c, min, _) => *min == 0 || nullable(c),
    }
}

fn tree(random: &mut Random, depth: u32) -> Tree {
    let kind = if depth == 0 {
        random.below(2)
    } else {
        random.below(6)
    };
    match kind {
        0 => Tree::Literal(
            (0..=random.below(2))
                .map(|_| random.below(2) == 1)
                .collect(),
        ),
        1 => match random.below(3) {
            0 => Tree::Set(true, false),
            1 => Tree::Set(false, true),
            _ => Tree::Set(true, true),
        },
        2 => Tree::Seq((0..2).map(|_| tree(random, depth - 1)).collect()),
        3 | 4 => Tree::Choice(
            (0..2 + random.below(2))
                .map(|_| tree(random, depth - 1))
                .collect(),
        ),
        _ => {
            let child = tree(random, depth - 1);
            let (min, max) = match random.below(5) {
                0 => (0, Some(1)),
                1 => (2, Some(2)),
                2 => (1, Some(2)),
                3 => (0, None),
                _ => (1, None),
            };
            // An unbounded loop over the empty text is left out.
            let max = max.or_else(|| nullable(&child).then_some(2));
            Tree::Repeat(Box::new(child), min, max)
        }
    }
}

fn build(ir: &mut Ir, tree: &Tree) -> NodeId {
    match tree {
        Tree::Literal(letters) => {
            let text: String = letters.iter().map(|&b| if b { 'b' } else { 'a' }).collect();
            ir.literal(&text)
        }
        Tree::Set(a, b) => ir.set(&[(if *a { 'a' } else { 'b' }, if *b { 'b' } else { 'a' })]),
        Tree::Seq(c) => {
            let c: Vec<_> = c.iter().map(|t| build(ir, t)).collect();
            ir.seq(&c)
        }
        Tree::Choice(c) => {
            let c: Vec<_> = c.iter().map(|t| build(ir, t)).collect();
            ir.choice(&c)
        }
        Tree::Repeat(child, min, max) => {
            let child = build(ir, child);
            ir.repeat(child, *min, *max)
        }
    }
}

/// One formula for texts of exactly `n` letters. `c_i` true means `b`.
struct Smt {
    n: usize,
    text: String,
    names: usize,
    /// `ctx` variables are asserted last, each the "or" of its ways in.
    ambiguities: Vec<String>,
}

/// A boolean for every span `i <= j <= n`, as names or constants.
type Spans = Vec<Vec<String>>;

impl Smt {
    fn spans(&self) -> Spans {
        vec![vec!["false".to_owned(); self.n + 1]; self.n + 1]
    }

    fn define(&mut self, value: String) -> String {
        self.names += 1;
        let name = format!("v{}", self.names);
        writeln!(self.text, "(define-fun {name} () Bool {value})").unwrap();
        name
    }

    fn any(parts: &[String]) -> String {
        match parts.len() {
            0 => "false".to_owned(),
            1 => parts[0].clone(),
            _ => format!("(or {})", parts.join(" ")),
        }
    }

    fn all(parts: &[&str]) -> String {
        format!("(and true {})", parts.join(" "))
    }

    fn each(&mut self, mut f: impl FnMut(&mut Self, usize, usize) -> String) -> Spans {
        let mut out = self.spans();
        for i in 0..=self.n {
            for j in i..=self.n {
                let value = f(self, i, j);
                out[i][j] = self.define(value);
            }
        }
        out
    }

    fn empty(&mut self) -> Spans {
        self.each(|_, i, j| (i == j).to_string())
    }

    /// `left` then `right`.
    fn then(&mut self, left: &Spans, right: &Spans) -> Spans {
        self.each(|_, i, j| {
            let ways: Vec<_> = (i..=j)
                .map(|h| Self::all(&[&left[i][h], &right[h][j]]))
                .collect();
            Self::any(&ways)
        })
    }

    /// Where `tree` matches, and, given where it is used (`ctx`), where its
    /// parts are used. The matches of a tree do not depend on `ctx`, so it is
    /// passed as a function of them.
    fn node(&mut self, tree: &Tree) -> Node {
        match tree {
            Tree::Literal(letters) => {
                let matches = self.each(|smt, i, j| {
                    if j - i != letters.len() || j > smt.n {
                        return "false".to_owned();
                    }
                    let parts: Vec<String> = letters
                        .iter()
                        .enumerate()
                        .map(|(k, &b)| letter(i + k, b))
                        .collect();
                    Self::all(&parts.iter().map(String::as_str).collect::<Vec<_>>())
                });
                Node::new(matches, Kind::Leaf)
            }
            &Tree::Set(a, b) => {
                let matches = self.each(|_, i, j| match (j == i + 1, a, b) {
                    (false, ..) => "false".to_owned(),
                    (true, true, true) => "true".to_owned(),
                    (true, true, false) => letter(i, false),
                    (true, false, _) => letter(i, true),
                });
                Node::new(matches, Kind::Leaf)
            }
            Tree::Seq(c) => {
                let children: Vec<Node> = c.iter().map(|t| self.node(t)).collect();
                let mut prefix = vec![self.empty()];
                for child in &children {
                    let next = self.then(prefix.last().unwrap(), &child.matches);
                    prefix.push(next);
                }
                let matches = prefix.last().unwrap().clone();
                Node::new(matches, Kind::Seq(children, prefix))
            }
            Tree::Choice(c) => {
                let children: Vec<Node> = c.iter().map(|t| self.node(t)).collect();
                let matches = self.each(|_, i, j| {
                    let ways: Vec<_> = children.iter().map(|c| c.matches[i][j].clone()).collect();
                    Self::any(&ways)
                });
                Node::new(matches, Kind::Choice(children))
            }
            Tree::Repeat(c, min, max) => {
                let child = self.node(c);
                let (min, max) = (*min as usize, max.map(|m| m as usize));
                // With no bound, the child matches something every time.
                let most = max.unwrap_or(min + self.n);
                let mut copies = vec![self.empty()];
                for k in 0..most {
                    let next = self.then(&copies[k], &child.matches);
                    copies.push(next);
                }
                let matches = self.each(|_, i, j| {
                    let ways: Vec<_> = (min..=most).map(|k| copies[k][i][j].clone()).collect();
                    Self::any(&ways)
                });
                Node::new(matches, Kind::Repeat(Box::new(child), min, copies))
            }
        }
    }

    /// `node` is used over the spans of `used`: find where its parts are, and
    /// note every place two branches of a choice both fit.
    fn used(&mut self, node: &Node, used: &Spans) {
        let n = self.n;
        match &node.kind {
            Kind::Leaf => {}
            Kind::Choice(children) => {
                for (b, child) in children.iter().enumerate() {
                    let inner =
                        self.each(|_, i, j| Self::all(&[&used[i][j], &child.matches[i][j]]));
                    self.used(child, &inner);
                    for other in &children[b + 1..] {
                        for i in 0..=n {
                            for j in i..=n {
                                self.ambiguities.push(Self::all(&[
                                    &used[i][j],
                                    &child.matches[i][j],
                                    &other.matches[i][j],
                                ]));
                            }
                        }
                    }
                }
            }
            Kind::Seq(children, prefix) => {
                let mut suffix = vec![self.empty()];
                for child in children.iter().rev() {
                    let next = self.then(&child.matches, suffix.last().unwrap());
                    suffix.push(next);
                }
                suffix.reverse();
                for (t, child) in children.iter().enumerate() {
                    let inner = self.each(|_, h, k| {
                        let mut ways = Vec::new();
                        for i in 0..=h {
                            for j in k..=n {
                                ways.push(Self::all(&[
                                    &used[i][j],
                                    &prefix[t][i][h],
                                    &child.matches[h][k],
                                    &suffix[t + 1][k][j],
                                ]));
                            }
                        }
                        Self::any(&ways)
                    });
                    self.used(child, &inner);
                }
            }
            Kind::Repeat(child, min, copies) => {
                let inner = self.each(|_, h, k| {
                    let mut ways = Vec::new();
                    for total in *min..copies.len() {
                        for before in 0..total {
                            for i in 0..=h {
                                for j in k..=n {
                                    ways.push(Self::all(&[
                                        &used[i][j],
                                        &copies[before][i][h],
                                        &child.matches[h][k],
                                        &copies[total - before - 1][k][j],
                                    ]));
                                }
                            }
                        }
                    }
                    Self::any(&ways)
                });
                self.used(child, &inner);
            }
        }
    }
}

struct Node {
    matches: Spans,
    kind: Kind,
}

enum Kind {
    Leaf,
    Seq(Vec<Node>, Vec<Spans>),
    Choice(Vec<Node>),
    Repeat(Box<Node>, usize, Vec<Spans>),
}

impl Node {
    fn new(matches: Spans, kind: Kind) -> Self {
        Self { matches, kind }
    }
}

fn letter(at: usize, b: bool) -> String {
    if b {
        format!("c{at}")
    } else {
        format!("(not c{at})")
    }
}

/// The script asking: is there an ambiguous text of exactly `n` letters?
fn question(tree: &Tree, n: usize) -> String {
    let mut smt = Smt {
        n,
        text: String::new(),
        names: 0,
        ambiguities: Vec::new(),
    };
    for at in 0..n {
        writeln!(smt.text, "(declare-const c{at} Bool)").unwrap();
    }
    let root = smt.node(tree);
    let mut used = smt.spans();
    used[0][n] = root.matches[0][n].clone();
    smt.used(&root, &used);
    let asked = Smt::any(&smt.ambiguities);
    format!("(push)\n{}(assert {asked})\n(check-sat)\n(pop)\n", smt.text)
}

#[test]
#[ignore = "needs the z3 program"]
fn the_ambiguity_check_agrees_with_z3() {
    let mut random = Random(0x5AFE_2100_0012);
    let mut script = String::new();
    let mut verdicts = Vec::new();
    while verdicts.len() < PATTERNS {
        let shape = tree(&mut random, 3);
        let mut ir = Ir::new();
        let root = build(&mut ir, &shape);
        let mut pattern = ir.finish(root, Extent::WholeText);
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
        let checked = CheckedPattern::compile(&pattern, Limits::default()).expect("small");
        // The length of the checker's shortest witness, if it found one.
        let theirs = match checked.ambiguity_analysis() {
            AmbiguityAnalysis::Unambiguous => None,
            AmbiguityAnalysis::Ambiguous(found) => Some(found.witness.len()),
            other => panic!("not decided: {other:?}"),
        };
        verdicts.push((theirs, format!("{:?}", pattern.nodes)));
        for n in 0..=LONGEST {
            script.push_str(&question(&shape, n));
        }
    }

    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("ambiguity.smt2");
    std::fs::write(&file, &script).unwrap();
    let output = Command::new("z3").arg(&file).output().expect("z3 runs");
    let answers = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{}",
        &answers[..answers.len().min(2_000)]
    );
    let answers: Vec<&str> = answers.lines().collect();
    assert_eq!(answers.len(), PATTERNS * (LONGEST + 1), "an answer each");

    let (mut ambiguous, mut unambiguous, mut longer, mut wrong) = (0, 0, 0, Vec::new());
    for ((theirs, shown), mine) in verdicts.iter().zip(answers.chunks(LONGEST + 1)) {
        assert!(
            mine.iter().all(|a| matches!(*a, "sat" | "unsat")),
            "{mine:?}"
        );
        let solver = mine.iter().position(|a| *a == "sat");
        let expected = theirs.filter(|&length| length <= LONGEST);
        match *theirs {
            Some(length) if length > LONGEST => longer += 1,
            Some(_) => ambiguous += 1,
            None => unambiguous += 1,
        }
        if solver != expected {
            wrong.push(format!("checker {theirs:?}, z3 {solver:?}: {shown}"));
        }
    }
    println!(
        "{PATTERNS} patterns: {ambiguous} ambiguous, {unambiguous} unambiguous, \
         {longer} with a witness over {LONGEST} letters; {} disagreements",
        wrong.len()
    );
    assert!(wrong.is_empty(), "{:#?}", &wrong[..wrong.len().min(5)]);
    // Both verdicts must be well represented, or agreement means little.
    assert!(ambiguous > PATTERNS / 10 && unambiguous > PATTERNS / 10);
}

//! SFX-C2 and SAFEX23 §11.1: a program with snippets and modules means what
//! the same program written out by hand means.
//!
//! The inliner here shares nothing with the linker. It works on the
//! generator's own little tree, writes a single pattern with no snippet in
//! it, and the two sources are compiled separately:
//!
//! ```text
//!  generated program ──print──▶ file + modules ──lower──▶ IR ─┐
//!         │                                                   ├─ equal, spans aside
//!         └──inline───▶ one flat pattern ──────lower──▶ IR ───┘
//! ```
//!
//! A hand-written name cannot hold a dot, so the inliner spells the capture
//! `day.year` as `day_x_year`; the comparison spells the linked path the same.
//! A negative control runs broken inliners and requires each to be caught.

use safex_lang::{
    compile, compile_with, lower_ir, CompiledPattern, MemoryLoader, Modules, Options, Parameters,
};
use safex_vm::ir::{NodeId, NodeKind, Pattern};
use std::collections::BTreeSet;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
}

#[derive(Clone, Debug)]
enum G {
    Atom(&'static str),
    Optional(Box<G>),
    Count(&'static str, Box<G>),
    /// Each branch is written in parentheses: the list inside them.
    Either(Vec<Vec<G>>),
    Group(Vec<G>),
    /// `X, except "zz"`: no capture may be in X, hidden or not.
    Except(Box<G>),
    /// `optionally wrapped in "<" and ">": X`: likewise.
    Wrapped(Box<G>),
    Capture(String, Box<G>),
    Use(usize, Vec<G>),
    Formal(usize),
}

struct Snippet {
    /// 0 is the file being compiled; `n` is module `m{n}`.
    module: usize,
    formals: usize,
    body: Vec<G>,
    captures: bool,
}

struct Program {
    snippets: Vec<Snippet>,
    pattern: Vec<G>,
    prefixed: bool,
}

const ATOMS: [&str; 9] = [
    "\"a\"",
    "\"b\"",
    "\"-\"",
    "digit",
    "ascii letter",
    "spaces",
    "digits",
    "\"x\" or digit",
    "one of \"p\", \"qq\"",
];

struct Maker {
    rng: Rng,
    captures: usize,
    used: usize,
}

impl Maker {
    /// A step that may use any snippet from `first` on. `plain` forbids
    /// captures: under a repetition they are refused by both sides.
    fn step(
        &mut self,
        snippets: &[Option<Snippet>],
        first: usize,
        formals: usize,
        depth: usize,
        plain: bool,
    ) -> G {
        // Windows are kept rare: a program with one is often refused, and
        // refused programs compare little.
        if depth < 3 && self.rng.below(40) == 0 {
            let inner = Box::new(self.step(snippets, first, formals, depth + 1, plain));
            return if self.rng.below(3) == 0 {
                G::Except(inner)
            } else {
                G::Wrapped(inner)
            };
        }
        let top = if depth >= 3 { 3 } else { 12 };
        match self.rng.below(top) {
            3 => G::Optional(Box::new(self.step(
                snippets,
                first,
                formals,
                depth + 1,
                true,
            ))),
            4 => G::Count(
                ["exactly 2 of ", "between 1 and 2 of ", "at least 2 of "][self.rng.below(3)],
                Box::new(self.step(snippets, first, formals, depth + 1, true)),
            ),
            5 => G::Either(
                (0..2)
                    .map(|_| vec![self.step(snippets, first, formals, depth + 1, true)])
                    .collect(),
            ),
            6 => G::Group(
                (0..1 + self.rng.below(2))
                    .map(|_| self.step(snippets, first, formals, depth + 1, plain))
                    .collect(),
            ),
            7 if !plain => {
                self.captures += 1;
                let name = format!("c{}", self.captures);
                let body = self.step(snippets, first, formals, depth + 1, plain);
                G::Capture(name, Box::new(body))
            }
            8..=11 => {
                let choices: Vec<usize> = (first..snippets.len())
                    .filter(|&i| snippets[i].as_ref().is_some_and(|s| !plain || !s.captures))
                    .collect();
                if choices.is_empty() || self.used > 12 {
                    return G::Atom(ATOMS[self.rng.below(ATOMS.len())]);
                }
                self.used += 1;
                let target = choices[self.rng.below(choices.len())];
                let n = snippets[target].as_ref().map_or(0, |s| s.formals);
                let args = (0..n)
                    .map(|_| self.step(snippets, first, formals, depth + 1, true))
                    .collect();
                let used = G::Use(target, args);
                // Half the uses are captured, which is where names nest.
                if !plain && self.rng.below(2) == 0 {
                    self.captures += 1;
                    G::Capture(format!("c{}", self.captures), Box::new(used))
                } else {
                    used
                }
            }
            _ if formals > 0 && self.rng.below(2) == 0 => G::Formal(self.rng.below(formals)),
            _ => G::Atom(ATOMS[self.rng.below(ATOMS.len())]),
        }
    }

    fn program(&mut self) -> Program {
        let count = 1 + self.rng.below(5);
        let mut modules: Vec<usize> = (0..count).map(|_| self.rng.below(4)).collect();
        modules.sort_unstable();
        let mut snippets: Vec<Option<Snippet>> = (0..count).map(|_| None).collect();
        // A snippet uses only later ones, so there are no cycles, and no
        // module imports an earlier one.
        for i in (0..count).rev() {
            let formals = if self.rng.below(3) == 0 {
                1 + self.rng.below(2)
            } else {
                0
            };
            let before = self.captures;
            let mut body: Vec<G> = (0..1 + self.rng.below(3))
                .map(|_| self.step(&snippets, i + 1, formals, 1, false))
                .collect();
            for f in 0..formals {
                if !body.iter().any(|g| mentions(g, f)) {
                    body.push(G::Formal(f));
                }
            }
            let captures = self.captures > before || body.iter().any(|g| captures(g, &snippets));
            snippets[i] = Some(Snippet {
                module: modules[i],
                formals,
                body,
                captures,
            });
        }
        let pattern = (0..1 + self.rng.below(3))
            .map(|_| self.step(&snippets, 0, 0, 0, false))
            .collect();
        Program {
            snippets: snippets.into_iter().flatten().collect(),
            pattern,
            prefixed: self.rng.below(2) == 0,
        }
    }
}

fn children(g: &G) -> Vec<&G> {
    match g {
        G::Atom(_) | G::Formal(_) => Vec::new(),
        G::Optional(x) | G::Count(_, x) | G::Capture(_, x) | G::Except(x) | G::Wrapped(x) => {
            vec![x]
        }
        G::Either(b) => b.iter().flatten().collect(),
        G::Group(b) | G::Use(_, b) => b.iter().collect(),
    }
}

fn mentions(g: &G, formal: usize) -> bool {
    matches!(g, G::Formal(f) if *f == formal) || children(g).iter().any(|c| mentions(c, formal))
}

fn captures(g: &G, snippets: &[Option<Snippet>]) -> bool {
    let own = match g {
        G::Capture(..) => true,
        G::Use(t, _) => snippets[*t].as_ref().is_some_and(|s| s.captures),
        _ => false,
    };
    own || children(g).iter().any(|c| captures(c, snippets))
}

// ------------------------------------------------------- printing modules

impl Program {
    fn reference(&self, from: usize, target: usize) -> String {
        let home = self.snippets[target].module;
        if home != from && self.prefixed {
            format!("q{home}.sn{target}")
        } else {
            format!("sn{target}")
        }
    }

    /// `grouped` puts parentheses round an item that begins with a prefix of
    /// its own, which changes nothing but how the step was written.
    fn print_as(&self, g: &G, from: usize, sequence: bool, grouped: bool) -> String {
        let item = |x: &G| {
            let text = self.print_as(x, from, false, grouped);
            let prefixed = matches!(x, G::Optional(_) | G::Count(..) | G::Wrapped(_))
                || matches!(x, G::Atom(a) if !a.starts_with('"') && a.contains(' '));
            if grouped && prefixed {
                format!("({text})")
            } else {
                text
            }
        };
        let list = |b: &[G]| {
            b.iter()
                .map(|x| self.print_as(x, from, true, grouped))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match g {
            G::Atom(a) if a.starts_with("one of") => format!("({a})"),
            G::Atom(a) => (*a).to_owned(),
            G::Optional(x) => format!("optional {}", item(x)),
            G::Count(c, x) => format!("{c}{}", item(x)),
            G::Except(x) => {
                let text = format!("({}), except \"zz\"", item(x));
                if sequence {
                    text
                } else {
                    format!("({text})")
                }
            }
            G::Wrapped(x) => format!("optionally wrapped in \"<\" and \">\": {}", item(x)),
            G::Either(b) => {
                let text = format!("either ({}) or ({})", list(&b[0]), list(&b[1]));
                if sequence {
                    text
                } else {
                    format!("({text})")
                }
            }
            G::Group(b) => format!("({})", list(b)),
            G::Capture(n, x) => format!("capture {n}: {}", item(x)),
            G::Use(t, args) => {
                let name = self.reference(from, *t);
                if args.is_empty() {
                    name
                } else {
                    format!("{name} ({})", list(args))
                }
            }
            G::Formal(f) => format!("x{f}"),
        }
    }

    fn print(&self, g: &G, from: usize, sequence: bool) -> String {
        self.print_as(g, from, sequence, false)
    }

    fn imports(&self, from: usize) -> String {
        let mut wanted = BTreeSet::new();
        fn walk(g: &G, wanted: &mut BTreeSet<usize>) {
            if let G::Use(t, _) = g {
                wanted.insert(*t);
            }
            children(g).into_iter().for_each(|c| walk(c, wanted));
        }
        let mine = self.snippets.iter().filter(|s| s.module == from);
        for g in mine
            .flat_map(|s| &s.body)
            .chain(self.pattern.iter().filter(|_| from == 0))
        {
            walk(g, &mut wanted);
        }
        let mut out = String::new();
        let mut prefixes = BTreeSet::new();
        for t in wanted {
            let home = self.snippets[t].module;
            if home == from {
                continue;
            }
            if self.prefixed {
                if prefixes.insert(home) {
                    out.push_str(&format!("use \"m{home}\" as q{home}\n"));
                }
            } else {
                out.push_str(&format!("use sn{t} from \"m{home}\"\n"));
            }
        }
        out
    }

    fn file(&self, module: usize) -> String {
        let mut out = self.imports(module);
        for (i, s) in self.snippets.iter().enumerate() {
            if s.module != module {
                continue;
            }
            let formals: Vec<String> = (0..s.formals).map(|f| format!("x{f}")).collect();
            let formals = if formals.is_empty() {
                String::new()
            } else {
                format!(" ({})", formals.join(", "))
            };
            out.push_str(&format!("snippet sn{i}{formals}:\n"));
            for g in &s.body {
                out.push_str(&format!("    {}\n", self.print(g, module, true)));
            }
        }
        if module == 0 {
            out.push_str("pattern p:\n    anywhere in the text\n");
            for g in &self.pattern {
                out.push_str(&format!("    {}\n", self.print(g, 0, true)));
            }
        }
        out
    }

    fn loader(&self) -> MemoryLoader {
        let mut out = MemoryLoader::new();
        for m in 1..4 {
            let source = self.file(m);
            if !source.is_empty() {
                out.insert(&format!("m{m}"), source.into_bytes())
                    .expect("name");
            }
        }
        out
    }
}

// --------------------------------------------------- the other inliner

#[derive(Clone, Copy, PartialEq, Debug)]
enum Broken {
    No,
    /// An uncaptured use returns the snippet's captures.
    KeepsHidden,
    /// A captured use does not qualify them.
    Unqualified,
    /// Arguments are handed over in the wrong order.
    Swapped,
    /// A use drops the last step of the body.
    Short,
}

/// How captures written here are named: `None` drops them.
type Naming = Option<String>;

struct Env<'a> {
    naming: Naming,
    /// Each argument, already written out in its caller's terms.
    arguments: &'a [Vec<G>],
}

fn one(mut steps: Vec<G>) -> G {
    if steps.len() == 1 {
        steps.remove(0)
    } else {
        G::Group(steps)
    }
}

impl Program {
    /// The steps `g` stands for.
    fn inline(&self, g: &G, env: &Env<'_>, broken: Broken) -> Vec<G> {
        let item = |x: &G| Box::new(one(self.inline(x, env, broken)));
        let out = match g {
            G::Atom(a) => G::Atom(a),
            G::Optional(x) => G::Optional(item(x)),
            G::Count(c, x) => G::Count(c, item(x)),
            G::Except(x) => G::Except(item(x)),
            G::Wrapped(x) => G::Wrapped(item(x)),
            G::Either(b) => G::Either(
                b.iter()
                    .map(|branch| {
                        branch
                            .iter()
                            .flat_map(|x| self.inline(x, env, broken))
                            .collect()
                    })
                    .collect(),
            ),
            G::Group(b) => G::Group(b.iter().flat_map(|x| self.inline(x, env, broken)).collect()),
            G::Formal(f) => return env.arguments[*f].clone(),
            G::Use(t, args) => return self.expand(*t, args, env, None, broken),
            G::Capture(name, x) => {
                let full = env.naming.as_ref().map(|p| format!("{p}{name}"));
                let body = match &**x {
                    G::Use(t, args) => one(self.expand(*t, args, env, full.as_deref(), broken)),
                    other => *item(other),
                };
                match full {
                    Some(full) => G::Capture(full, Box::new(body)),
                    // Not returned: only the body is left.
                    None => body,
                }
            }
        };
        vec![out]
    }

    fn expand(
        &self,
        target: usize,
        args: &[G],
        env: &Env<'_>,
        captured: Option<&str>,
        broken: Broken,
    ) -> Vec<G> {
        let mut arguments: Vec<Vec<G>> = args.iter().map(|a| self.inline(a, env, broken)).collect();
        if broken == Broken::Swapped {
            arguments.reverse();
        }
        let naming = match captured {
            Some(_) if broken == Broken::Unqualified => Some(String::new()),
            Some(full) => Some(format!("{full}_x_")),
            None if broken == Broken::KeepsHidden => Some(String::from("h_x_")),
            None => None,
        };
        let inner = Env {
            naming,
            arguments: &arguments,
        };
        let body = &self.snippets[target].body;
        let keep = if broken == Broken::Short && body.len() > 1 {
            body.len() - 1
        } else {
            body.len()
        };
        body[..keep]
            .iter()
            .flat_map(|g| self.inline(g, &inner, broken))
            .collect()
    }

    fn by_hand(&self, broken: Broken) -> String {
        self.written_out(broken, false)
    }

    fn written_out(&self, broken: Broken, grouped: bool) -> String {
        let env = Env {
            naming: Some(String::new()),
            arguments: &[],
        };
        let mut out = String::from("pattern p:\n    anywhere in the text\n");
        for g in &self.pattern {
            for step in self.inline(g, &env, broken) {
                out.push_str(&format!("    {}\n", self.print_as(&step, 0, true, grouped)));
            }
        }
        out
    }
}

impl Program {
    /// Does writing the pattern out, hidden captures and all, put a capture
    /// under `except` or `wrapped`? Then it must be refused, though the
    /// by-hand form without the hidden capture would not be.
    fn captures_in_a_window(&self) -> bool {
        fn holds(g: &G) -> bool {
            matches!(g, G::Capture(..)) || children(g).into_iter().any(holds)
        }
        fn walk(g: &G) -> bool {
            matches!(g, G::Except(x) | G::Wrapped(x) if holds(x))
                || children(g).into_iter().any(walk)
        }
        let env = Env {
            naming: Some(String::new()),
            arguments: &[],
        };
        self.pattern
            .iter()
            .flat_map(|g| self.inline(g, &env, Broken::KeepsHidden))
            .any(|g| walk(&g))
    }
}

// ----------------------------------------------------------- comparison

/// The tree below `id`, written out, spans left behind.
///
/// One normalisation: a sequence of one step is that step. By hand, `either`
/// under `optional` needs parentheses, and parentheses are a sequence node;
/// a use of a snippet whose body is that `either` needs none.
fn shape(ir: &Pattern, id: NodeId, out: &mut String) {
    let mut kind = ir.nodes[id.0].kind.clone();
    if let NodeKind::Seq(c) = &kind {
        if c.len() == 1 {
            return shape(ir, c[0], out);
        }
    }
    if let NodeKind::Capture { name, .. } = &mut kind {
        *name = vec![name.join("_x_")];
    }
    let below: Vec<NodeId> = match &mut kind {
        NodeKind::Seq(c) | NodeKind::Choice(c) => std::mem::take(c),
        NodeKind::Repeat { child, .. }
        | NodeKind::Capture { child, .. }
        | NodeKind::Context { child, .. } => vec![std::mem::replace(child, NodeId(0))],
        _ => Vec::new(),
    };
    out.push_str(&format!("{kind:?}["));
    for child in below {
        shape(ir, child, out);
    }
    out.push(']');
}

fn normal(ir: &Pattern) -> String {
    let mut out = format!("{:?} {:?} ", ir.extent, ir.policies);
    shape(ir, ir.root, &mut out);
    out
}

/// The kinds of warning. The three ambiguity codes count as one: which of
/// them is given depends on where the VM saw the split, and a snippet's
/// hidden capture can move that without changing whether there is one.
fn warned(pattern: &CompiledPattern) -> BTreeSet<&'static str> {
    pattern
        .warnings
        .iter()
        .map(|d| match d.code.as_str() {
            "SFX-AMBIG-001-W" | "SFX-AMBIG-003-W" | "SFX-AMBIG-004-W" => "SFX-AMBIG",
            other => other,
        })
        .collect()
}

#[derive(Default)]
struct Tally {
    equal: usize,
    both_refused: usize,
    ran: usize,
    used_modules: usize,
    captured: usize,
    /// Refused for a capture under `except` or `wrapped`.
    windowed: usize,
    /// Compiled with a warning, the same both ways.
    warned: usize,
}

fn check(seed: u64, broken: Broken, tally: &mut Tally) -> Result<(), String> {
    let program = Maker {
        rng: Rng(seed),
        captures: 0,
        used: 0,
    }
    .program();
    let source = program.file(0);
    let held = program.loader();
    let modules = Modules::from_loader(&held);
    let flat = program.by_hand(broken);
    let options = Options::default();
    let none = Parameters::new();
    let linked = lower_ir(&source, None, &none, &options, &modules);
    let written = lower_ir(&flat, None, &none, &options, &Modules::none());
    let window = broken == Broken::No && program.captures_in_a_window();
    let context = || {
        let files: Vec<String> = (1..4)
            .map(|m| format!("--- m{m}\n{}", program.file(m)))
            .collect();
        format!("seed {seed}\n{source}{}--- by hand\n{flat}", files.concat())
    };
    if window {
        return match linked {
            Ok(_) => Err(format!("a capture was accepted in a window\n{}", context())),
            Err(_) => {
                tally.windowed += 1;
                Ok(())
            }
        };
    }
    match (linked, written) {
        (Ok(a), Ok(b)) => {
            let (a, b) = (normal(&a), normal(&b));
            if a != b {
                return Err(format!("different IR\n{}", context()));
            }
            tally.equal += 1;
            tally.used_modules += usize::from(source.contains("use "));
            tally.captured += usize::from(flat.contains("_x_"));
            let one = compile_with(&source, None, &none, &options, &modules);
            let other = compile(&flat, None, &none, &options);
            match (one, other) {
                (Ok(one), Ok(other)) => {
                    let (mine, theirs) = (warned(&one), warned(&other));
                    if mine != theirs {
                        return Err(format!(
                            "warnings {mine:?}, by hand {theirs:?}\n{}",
                            context()
                        ));
                    }
                    tally.warned += usize::from(!mine.is_empty());
                    // A warning must not hang on parentheses that change
                    // nothing: `optional optional x` has the two ways that
                    // `optional (optional x)` has.
                    let grouped = program.written_out(broken, true);
                    let grouped_form = compile(&grouped, None, &none, &options)
                        .map_err(|e| format!("{e}\n{grouped}{}", context()))?;
                    let parenthesized = warned(&grouped_form);
                    if mine != parenthesized {
                        return Err(format!(
                            "warnings {mine:?}, parenthesized {parenthesized:?}\n{grouped}{}",
                            context()
                        ));
                    }
                    for input in ["", "a", "ab-1 x", "pqq a-b 12", "zz  aa--99x"] {
                        let text = input.repeat(2);
                        assert_eq!(
                            one.find_all(&text),
                            other.find_all(&text),
                            "{text:?}\n{}",
                            context()
                        );
                    }
                    tally.ran += 1;
                }
                (Err(x), Err(y)) => assert_eq!(x.codes().is_empty(), y.codes().is_empty()),
                _ => return Err(format!("one compiles, one does not\n{}", context())),
            }
        }
        (Err(_), Err(_)) => tally.both_refused += 1,
        (a, b) => {
            return Err(format!(
                "linked: {:?}\nby hand: {:?}\n{}",
                a.err().map(|e| e.to_string()),
                b.err().map(|e| e.to_string()),
                context()
            ))
        }
    }
    Ok(())
}

const CASES: u64 = 9000;

#[test]
fn linking_is_inlining_by_hand() {
    let mut tally = Tally::default();
    for seed in 0..CASES {
        if let Err(why) = check(seed, Broken::No, &mut tally) {
            panic!("{why}");
        }
    }
    println!("{} refused for a capture in a window", tally.windowed);
    println!(
        "{CASES} programs: {} equal IR ({} with imports, {} with qualified captures, {} run), {} refused by both",
        tally.equal, tally.used_modules, tally.captured, tally.ran, tally.both_refused
    );
    // A law over programs that are all refused would prove nothing.
    assert!(tally.equal > 5000, "{}", tally.equal);
    assert!(tally.windowed > 100, "{}", tally.windowed);
    assert!(tally.used_modules > 1000, "{}", tally.used_modules);
    assert!(tally.captured > 500, "{}", tally.captured);
    assert!(tally.ran > 2000, "{}", tally.ran);
    println!("{} compiled with warnings", tally.warned);
    assert!(tally.warned > 200, "{}", tally.warned);
}

#[test]
fn the_law_catches_a_wrong_inliner() {
    for broken in [
        Broken::KeepsHidden,
        Broken::Unqualified,
        Broken::Swapped,
        Broken::Short,
    ] {
        let mut tally = Tally::default();
        let caught = (0..600)
            .filter(|&seed| check(seed, broken, &mut tally).is_err())
            .count();
        println!("{broken:?}: caught {caught} of 600");
        assert!(caught > 0, "{broken:?} was never caught");
    }
}

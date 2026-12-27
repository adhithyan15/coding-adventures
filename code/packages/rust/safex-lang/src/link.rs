//! # Linking: imports, then names, then substitution (SAFEX23)
//!
//! ```text
//!  file ──▶ load every import, once each      budgets, lock       SFX-MOD-*
//!       ──▶ reject import cycles              a loop, no recursion
//!       ──▶ resolve every name in every file  collisions, arity   SFX-NAME/MOD/COMP
//!       ──▶ reject snippet cycles             before substituting SFX-COMP-001
//!       ──▶ compute each pattern's size       before building it  SFX-COMP-004
//!       ──▶ substitute ──▶ an ordinary pattern, then every SAFEX20 check
//! ```
//!
//! **A use means exactly the steps written there** (SFX-C2). The linker writes
//! them out; nothing below it knows that snippets exist.
//!
//! ## Capture names (§4)
//!
//! Each use is its own instance. Where the use is the whole body of
//! `capture day: …`, the snippet's captures become `day.year`. Anywhere else
//! they are **hidden**: they are named `#7.year`, which no source can write,
//! every check sees them, and [`strip_hidden`] removes them before lowering.
//!
//! ## Where a diagnostic is
//!
//! Every instance gets its own range of byte offsets:
//! `instance × STRIDE + offset in its module`. The checks and the VM carry
//! spans without knowing this; [`Linked::localize`] turns them back into a
//! module, a place and the chain of uses that led there.

use crate::ast::*;
use crate::compiler::Options;
use crate::diag::{escape, quoted, Code, Diagnostic, Diagnostics, Origin};
use crate::front::{self, SourceLimits, MAX_SOURCE_CEILING};
use crate::loader::{LoadError, Lock, ModuleId, Modules, STD_VERSION};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// The offsets one instance owns. More than any source is long.
const STRIDE: usize = 2 * MAX_SOURCE_CEILING;
/// A hard ceiling on the chain of uses: substitution recurses along it.
const MAX_USE_DEPTH: usize = 32;
/// Recursion of the substitution itself, which arguments can deepen.
const MAX_EXPAND_DEPTH: usize = 128;
/// How deep a linked pattern may be: the checks and the lowering recurse.
const MAX_LINKED_DEPTH: usize = 64;
/// The most parameters of one snippet.
const MAX_FORMALS: usize = 8;

/// One file of the set. The first is the file being compiled.
struct Module {
    id: Option<ModuleId>,
    source: String,
    file: File,
    /// Byte offset of each line.
    lines: Vec<usize>,
    hash: [u8; 32],
    /// Indexes of the modules it imports, one per import line.
    imports: Vec<usize>,
    /// Names usable here → snippet.
    names: BTreeMap<String, usize>,
    /// `use "m" as p` → module.
    prefixes: BTreeMap<String, usize>,
}

struct Snippet {
    module: usize,
    index: usize,
    size: Size,
    depth: usize,
}

/// The size of a body, as a linear function of its arguments (§6.2).
#[derive(Clone, Default)]
struct Size {
    steps: u64,
    bytes: u64,
    /// How often each formal occurs.
    formals: Vec<u64>,
}

impl Size {
    fn add(&mut self, other: &Size, times: u64) {
        self.steps = self.steps.saturating_add(other.steps.saturating_mul(times));
        self.bytes = self.bytes.saturating_add(other.bytes.saturating_mul(times));
        for (mine, theirs) in self.formals.iter_mut().zip(&other.formals) {
            *mine = mine.saturating_add(theirs.saturating_mul(times));
        }
    }
}

/// Where the steps of one instance came from. A chain of parents rather than
/// a copied path: one use site can be instantiated thousands of times, and its
/// names must not be copied each time.
struct Instance<'a> {
    module: usize,
    parent: usize,
    /// The capture whose whole body the use is.
    capture: Option<&'a str>,
    name: &'a str,
}

/// A loaded, resolved set of files.
pub(crate) struct Library {
    modules: Vec<Module>,
    snippets: Vec<Snippet>,
    options: Options,
    /// Whether a lock was checked.
    pinned: bool,
}

/// One pattern with every use written out.
pub(crate) struct Linked<'a> {
    pub pattern: PatternDecl,
    instances: Vec<Instance<'a>>,
}

fn line_starts(source: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(source.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

impl Module {
    /// Line, column and escaped excerpt of a byte offset.
    fn place(&self, at: usize) -> (usize, usize, String) {
        let mut at = at.min(self.source.len());
        while !self.source.is_char_boundary(at) {
            at -= 1;
        }
        let line = self.lines.partition_point(|&start| start <= at).max(1);
        let start = self.lines.get(line - 1).copied().unwrap_or(0);
        let column = self.source[start..at].chars().count() + 1;
        let excerpt: String = self.source[start..]
            .chars()
            .take_while(|&c| c != '\n')
            .skip(column.saturating_sub(40))
            .take(120)
            .collect();
        (line, column, escape(excerpt.trim_end_matches('\r')))
    }

    fn name(&self) -> Option<String> {
        self.id.as_ref().map(ToString::to_string)
    }

    /// Say that `found` is about this module.
    fn locate(&self, found: Vec<Diagnostic>) -> Diagnostics {
        let found = found
            .into_iter()
            .map(|mut d| {
                if self.id.is_some() {
                    let (line, column, excerpt) = self.place(d.span.start);
                    d.origin = Some(Box::new(Origin {
                        module: self.name(),
                        path: Vec::new(),
                        place: Some((line, column, excerpt)),
                        notes: Vec::new(),
                    }));
                }
                d
            })
            .collect();
        Diagnostics(found)
    }

    fn error(&self, code: Code, span: Span, message: String) -> Diagnostics {
        self.locate(vec![Diagnostic::new(code, span, message)])
    }
}

/// Every use in `steps`, however deep, arguments included.
fn uses(steps: &[Step]) -> impl Iterator<Item = (&Name, &[Step], Span)> {
    every_step(steps).into_iter().filter_map(|s| match &s.kind {
        StepKind::Use { target, args } => Some((target, args.as_slice(), s.span)),
        _ => None,
    })
}

/// A walk of a directed graph with an explicit stack: the nodes in the order
/// they finish (children first), or a cycle.
fn finish_order(children: &[Vec<usize>]) -> Result<Vec<usize>, Vec<usize>> {
    let mut state = vec![0_u8; children.len()];
    let mut order = Vec::with_capacity(children.len());
    for root in 0..children.len() {
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        let mut stack = vec![(root, 0_usize)];
        while let Some((node, next)) = stack.pop() {
            let Some(&child) = children[node].get(next) else {
                state[node] = 2;
                order.push(node);
                continue;
            };
            stack.push((node, next + 1));
            match state[child] {
                0 => {
                    state[child] = 1;
                    stack.push((child, 0));
                }
                1 => {
                    let from = stack.iter().position(|&(n, _)| n == child).unwrap_or(0);
                    let mut cycle: Vec<usize> = stack[from..].iter().map(|&(n, _)| n).collect();
                    cycle.push(child);
                    return Err(cycle);
                }
                _ => {}
            }
        }
    }
    Ok(order)
}

/// A cycle for a message, cut in the middle if it is very long.
fn cycle_text(names: Vec<String>) -> String {
    const SHOWN: usize = 12;
    if names.len() <= SHOWN {
        return names.join(" -> ");
    }
    format!(
        "{} -> … ({} more) -> {}",
        names[..SHOWN - 2].join(" -> "),
        names.len() - SHOWN,
        names[names.len() - 2..].join(" -> ")
    )
}

/// Parse one buffer, charging its tokens to the shared budget.
fn parse_within(
    source: &str,
    options: &Options,
    tokens_left: &mut usize,
) -> Result<File, Diagnostics> {
    let limits = SourceLimits {
        max_tokens: (*tokens_left).min(options.source.max_tokens),
        ..options.source
    };
    let (file, tokens) = front::parse_counted(source, &limits)?;
    *tokens_left = tokens_left.saturating_sub(tokens);
    Ok(file)
}

impl Library {
    /// Parse `source`, load what it imports, and resolve every name.
    pub(crate) fn load(
        source: &str,
        modules: &Modules<'_>,
        options: &Options,
    ) -> Result<Library, Diagnostics> {
        let limits = options.modules;
        // The total includes the root. Check before parsing, line indexing or
        // copying it; saturating subtraction later cannot admit this source.
        if source.len() > limits.max_total_source_bytes {
            return Err(Diagnostic::new(
                Code::ModuleLimit,
                Span::default(),
                format!(
                    "the root source exceeds {} total source bytes",
                    limits.max_total_source_bytes
                ),
            )
            .into());
        }
        let mut tokens_left = options.source.max_tokens;
        let file = parse_within(source, options, &mut tokens_left)?;
        let mut library = Library {
            modules: vec![Module {
                id: None,
                source: source.to_owned(),
                lines: line_starts(source),
                file,
                hash: [0; 32],
                imports: Vec::new(),
                names: BTreeMap::new(),
                prefixes: BTreeMap::new(),
            }],
            snippets: Vec::new(),
            options: *options,
            pinned: modules.lock.is_some(),
        };
        library.load_imports(modules, tokens_left)?;
        library.check_import_graph(limits.max_import_depth)?;
        library.declare()?;
        library.bind_imports()?;
        library.check_bodies()?;
        library.check_snippet_graph()?;
        Ok(library)
    }

    /// The root file.
    pub(crate) fn root(&self) -> &File {
        &self.modules[0].file
    }

    /// Breadth first; each name is asked for once, however often imported.
    fn load_imports(
        &mut self,
        modules: &Modules<'_>,
        mut tokens_left: usize,
    ) -> Result<(), Diagnostics> {
        let options = self.options;
        let limits = options.modules;
        let mut seen: BTreeMap<ModuleId, usize> = BTreeMap::new();
        let mut bytes_left = limits
            .max_total_source_bytes
            .saturating_sub(self.modules[0].source.len());
        let mut next = 0;
        while next < self.modules.len() {
            let imports: Vec<(String, Span)> = self.modules[next]
                .file
                .imports
                .iter()
                .map(|i| (i.module.clone(), i.span))
                .collect();
            for (written, span) in imports {
                let here = &self.modules[next];
                let id = ModuleId::parse(&written).map_err(|why| {
                    here.error(
                        Code::ModuleName,
                        span,
                        format!("{} is not a module name: {why}", quoted(&written)),
                    )
                })?;
                if id.is_standard() {
                    return Err(here.error(
                        Code::ModuleName,
                        span,
                        format!("there is no standard module {}", quoted(&written)),
                    ));
                }
                if let Some(&index) = seen.get(&id) {
                    self.modules[next].imports.push(index);
                    continue;
                }
                if seen.len() >= limits.max_modules {
                    return Err(here.error(
                        Code::ModuleLimit,
                        span,
                        format!("more than {} modules", limits.max_modules),
                    ));
                }
                let module =
                    self.load_one(next, &id, span, modules, bytes_left, &mut tokens_left)?;
                bytes_left = bytes_left.saturating_sub(module.source.len());
                let index = self.modules.len();
                seen.insert(id, index);
                self.modules[next].imports.push(index);
                self.modules.push(module);
            }
            next += 1;
        }
        Ok(())
    }

    fn load_one(
        &self,
        from: usize,
        id: &ModuleId,
        span: Span,
        modules: &Modules<'_>,
        bytes_left: usize,
        tokens_left: &mut usize,
    ) -> Result<Module, Diagnostics> {
        let here = &self.modules[from];
        let fail = |code, why: String| Err(here.error(code, span, format!("module {id}: {why}")));
        if let Some(lock) = modules.lock {
            if let Some(why) = lock_is_for_another(lock) {
                return fail(Code::LockMismatch, why);
            }
            if !lock.modules.contains_key(id) {
                return fail(Code::LockMismatch, "it is not in the lock".to_owned());
            }
        }
        let Some(loader) = modules.loader else {
            return fail(Code::Loader, "no module loader was given".to_owned());
        };
        let max = bytes_left.min(self.options.source.max_source_bytes.min(MAX_SOURCE_CEILING));
        let bytes = match loader.load(id, max) {
            Ok(bytes) if bytes.len() <= max => bytes,
            Ok(_) | Err(LoadError::TooLarge) => {
                return fail(Code::Loader, format!("it holds more than {max} bytes"))
            }
            Err(LoadError::NotFound) => return fail(Code::Loader, "not found".to_owned()),
            Err(LoadError::HardLinked) => {
                return fail(
                    Code::Loader,
                    "it is a hard link: the file has another name".to_owned(),
                )
            }
            Err(LoadError::Refused(why)) => {
                let short: String = why.chars().take(120).collect();
                return fail(Code::Loader, escape(&short));
            }
        };
        // The hash is of the buffer that will be parsed, and it is compared
        // before anything in it is parsed or echoed.
        let hash = coding_adventures_sha256::sha256(&bytes);
        if modules
            .lock
            .is_some_and(|lock| lock.modules.get(id) != Some(&hash))
        {
            return fail(
                Code::LockMismatch,
                "its bytes are not the ones locked".to_owned(),
            );
        }
        let Ok(source) = String::from_utf8(bytes) else {
            return fail(Code::LexCharacter, "it is not UTF-8".to_owned());
        };
        let mut module = Module {
            id: Some(id.clone()),
            lines: line_starts(&source),
            source,
            file: File::default(),
            hash,
            imports: Vec::new(),
            names: BTreeMap::new(),
            prefixes: BTreeMap::new(),
        };
        module.file = parse_within(&module.source, &self.options, tokens_left)
            .map_err(|e| module.locate(e.0))?;
        Ok(module)
    }

    fn check_import_graph(&self, max_depth: usize) -> Result<(), Diagnostics> {
        let children: Vec<Vec<usize>> = self.modules.iter().map(|m| m.imports.clone()).collect();
        let name = |m: usize| self.modules[m].name().unwrap_or_else(|| "this file".into());
        let order = finish_order(&children).map_err(|cycle| {
            let at = &self.modules[cycle[0]];
            at.error(
                Code::ImportCycle,
                at.file.imports.first().map_or(Span::default(), |i| i.span),
                format!(
                    "the imports form a cycle: {}",
                    cycle_text(cycle.iter().map(|&m| name(m)).collect())
                ),
            )
        })?;
        let mut depth = vec![0_usize; self.modules.len()];
        for m in order {
            depth[m] = children[m].iter().map(|&c| depth[c] + 1).max().unwrap_or(0);
        }
        if depth[0] > max_depth {
            let root = &self.modules[0];
            return Err(root.error(
                Code::ModuleLimit,
                root.file
                    .imports
                    .first()
                    .map_or(Span::default(), |i| i.span),
                format!("a chain of imports is longer than {max_depth}"),
            ));
        }
        Ok(())
    }

    /// Every file's own snippets.
    fn declare(&mut self) -> Result<(), Diagnostics> {
        for m in 0..self.modules.len() {
            let module = &mut self.modules[m];
            if module.id.is_some() {
                if let Some(p) = module.file.parameters.first() {
                    return Err(module.error(
                        Code::UnknownName,
                        p.span,
                        "only the file being compiled can declare parameters".to_owned(),
                    ));
                }
            }
            for (index, snippet) in module.file.snippets.iter().enumerate() {
                if module
                    .names
                    .insert(snippet.name.text.clone(), self.snippets.len())
                    .is_some()
                {
                    return Err(module.error(
                        Code::DuplicateName,
                        snippet.name.span,
                        format!("two snippets are named {}", quoted(&snippet.name.text)),
                    ));
                }
                self.snippets.push(Snippet {
                    module: m,
                    index,
                    size: Size::default(),
                    depth: 0,
                });
            }
        }
        Ok(())
    }

    fn decl(&self, snippet: usize) -> &SnippetDecl {
        let s = &self.snippets[snippet];
        &self.modules[s.module].file.snippets[s.index]
    }

    fn bind_imports(&mut self) -> Result<(), Diagnostics> {
        for m in 0..self.modules.len() {
            let mut found: Vec<(Name, Option<usize>, Option<usize>)> = Vec::new();
            for (line, &target) in self.modules[m]
                .file
                .imports
                .iter()
                .zip(&self.modules[m].imports)
            {
                if let Some(prefix) = &line.prefix {
                    found.push((prefix.clone(), None, Some(target)));
                }
                for (name, alias) in &line.names {
                    // Only the target's own snippets, never what it imported.
                    // A lookup, not a scan: both lists can be long.
                    let id = self.modules[target]
                        .names
                        .get(&name.text)
                        .copied()
                        .filter(|&id| self.snippets[id].module == target);
                    let why = match id {
                        None => Some("has no snippet"),
                        Some(id) if self.decl(id).private => Some("keeps private the snippet"),
                        Some(_) => None,
                    };
                    if let Some(why) = why {
                        return Err(self.modules[m].error(
                            Code::UnknownName,
                            name.span,
                            format!(
                                "module {} {why} {}",
                                self.modules[target].name().unwrap_or_default(),
                                quoted(&name.text)
                            ),
                        ));
                    }
                    found.push((alias.clone().unwrap_or_else(|| name.clone()), id, None));
                }
            }
            let module = &mut self.modules[m];
            for (name, snippet, prefix) in found {
                if module.names.contains_key(&name.text) || module.prefixes.contains_key(&name.text)
                {
                    return Err(module.error(
                        Code::NameCollision,
                        name.span,
                        format!(
                            "{} already names something here; use `as` to rename",
                            quoted(&name.text)
                        ),
                    ));
                }
                if let Some(id) = snippet {
                    module.names.insert(name.text, id);
                } else if let Some(target) = prefix {
                    module.prefixes.insert(name.text, target);
                }
            }
        }
        Ok(())
    }

    /// The snippet `name` means in module `m`, if it is one.
    fn resolve(&self, m: usize, name: &str) -> Option<usize> {
        let module = &self.modules[m];
        match name.split_once('.') {
            None => module.names.get(name).copied(),
            Some((prefix, rest)) => {
                let target = *module.prefixes.get(prefix)?;
                let id = *self.modules[target].names.get(rest)?;
                // Its own, public snippet: not one it imported itself.
                (self.snippets[id].module == target && !self.decl(id).private).then_some(id)
            }
        }
    }

    /// Every use in every body must name something and fit it.
    fn check_bodies(&self) -> Result<(), Diagnostics> {
        for (m, module) in self.modules.iter().enumerate() {
            let bodies = module
                .file
                .patterns
                .iter()
                .map(|p| (&p.steps, &[][..]))
                .chain(
                    module
                        .file
                        .snippets
                        .iter()
                        .map(|s| (&s.steps, s.formals.as_slice())),
                );
            for (steps, formals) in bodies {
                let mut declared = BTreeSet::new();
                if formals.len() > MAX_FORMALS {
                    return Err(module.error(
                        Code::SnippetArguments,
                        formals[MAX_FORMALS].span,
                        format!("a snippet takes at most {MAX_FORMALS} arguments"),
                    ));
                }
                for f in formals {
                    if !declared.insert(f.text.as_str()) {
                        return Err(module.error(
                            Code::DuplicateName,
                            f.span,
                            format!("two arguments are named {}", quoted(&f.text)),
                        ));
                    }
                    if module.names.contains_key(&f.text) || module.prefixes.contains_key(&f.text) {
                        return Err(module.error(
                            Code::NameCollision,
                            f.span,
                            format!("{} already names something here", quoted(&f.text)),
                        ));
                    }
                }
                let mut used = BTreeSet::new();
                for (target, args, span) in uses(steps) {
                    if declared.contains(target.text.as_str()) {
                        used.insert(target.text.as_str());
                        if !args.is_empty() {
                            return Err(module.error(
                                Code::FormalApplied,
                                span,
                                format!("the argument {} takes no arguments", quoted(&target.text)),
                            ));
                        }
                        continue;
                    }
                    let Some(id) = self.resolve(m, &target.text) else {
                        return Err(module.error(
                            Code::UnknownName,
                            target.span,
                            format!("no snippet is named {}", quoted(&target.text)),
                        ));
                    };
                    let wanted = self.decl(id).formals.len();
                    if args.len() != wanted {
                        return Err(module.error(
                            Code::SnippetArguments,
                            span,
                            format!(
                                "{} takes {wanted} arguments and was given {}",
                                quoted(&target.text),
                                args.len()
                            ),
                        ));
                    }
                }
                // An argument nothing uses would never be checked.
                if let Some(f) = formals.iter().find(|f| !used.contains(f.text.as_str())) {
                    return Err(module.error(
                        Code::SnippetArguments,
                        f.span,
                        format!("the argument {} is never used", quoted(&f.text)),
                    ));
                }
                if module.id.is_some() {
                    if let Some(param) = every_step(steps).into_iter().find_map(|s| match &s.kind {
                        StepKind::Param(name) => Some(name),
                        _ => None,
                    }) {
                        return Err(module.error(
                            Code::UnknownName,
                            param.span,
                            "a module cannot use a parameter; take it as an argument".to_owned(),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// The snippets `steps`, written in module `m`, use.
    fn edges(&self, m: usize, steps: &[Step], formals: &[Name]) -> Vec<usize> {
        uses(steps)
            .filter(|(t, ..)| !formals.iter().any(|f| f.text == t.text))
            .filter_map(|(t, ..)| self.resolve(m, &t.text))
            .collect()
    }

    /// No cycle, no chain too long; then each snippet's size, children first.
    fn check_snippet_graph(&mut self) -> Result<(), Diagnostics> {
        let children: Vec<Vec<usize>> = (0..self.snippets.len())
            .map(|i| {
                let decl = self.decl(i);
                self.edges(self.snippets[i].module, &decl.steps, &decl.formals)
            })
            .collect();
        let order = finish_order(&children).map_err(|cycle| {
            let names = cycle
                .iter()
                .map(|&i| self.decl(i).name.text.clone())
                .collect();
            self.modules[self.snippets[cycle[0]].module].error(
                Code::SnippetCycle,
                self.decl(cycle[0]).name.span,
                format!(
                    "the snippets use each other in a cycle: {}",
                    cycle_text(names)
                ),
            )
        })?;
        let max = self.options.modules.max_use_depth.min(MAX_USE_DEPTH);
        for i in order {
            let depth = 1 + children[i]
                .iter()
                .map(|&c| self.snippets[c].depth)
                .max()
                .unwrap_or(0);
            if depth > max {
                return Err(self.modules[self.snippets[i].module].error(
                    Code::CompileLimit,
                    self.decl(i).name.span,
                    format!("a chain of snippet uses is longer than {max}"),
                ));
            }
            let decl = self.decl(i);
            let mut size = Size {
                formals: vec![0; decl.formals.len()],
                ..Size::default()
            };
            for step in &decl.steps {
                size.add(&self.size(self.snippets[i].module, step, &decl.formals), 1);
            }
            self.snippets[i].size = size;
            self.snippets[i].depth = depth;
        }
        Ok(())
    }

    /// The size `step` has once written out. No argument is ever copied: a
    /// use adds its snippet's size, plus each argument's times its count.
    fn size(&self, m: usize, step: &Step, formals: &[Name]) -> Size {
        crate::work::tick(1 + formals.len());
        let mut total = Size {
            steps: 1,
            bytes: payload(step),
            formals: vec![0; formals.len()],
        };
        let StepKind::Use { target, args } = &step.kind else {
            for child in step.children() {
                total.add(&self.size(m, child, formals), 1);
            }
            return total;
        };
        if let Some(i) = formals.iter().position(|f| f.text == target.text) {
            total.steps = 0;
            total.formals[i] = 1;
            return total;
        }
        let Some(id) = self.resolve(m, &target.text) else {
            return total;
        };
        let snippet = &self.snippets[id].size;
        total.steps = total.steps.saturating_add(snippet.steps);
        total.bytes = total.bytes.saturating_add(snippet.bytes);
        for (arg, &times) in args.iter().zip(&snippet.formals) {
            total.add(&self.size(m, arg, formals), times);
        }
        total
    }

    /// Write every use out. The size is checked first, so nothing is built for
    /// a pattern over budget.
    pub(crate) fn link<'a>(&'a self, pattern: &'a PatternDecl) -> Result<Linked<'a>, Diagnostics> {
        let limits = self.options.modules;
        let root = &self.modules[0];
        if uses(&pattern.steps).next().is_none() {
            return Ok(Linked {
                pattern: pattern.clone(),
                instances: Vec::new(),
            });
        }
        let mut size = Size::default();
        for step in &pattern.steps {
            size.add(&self.size(0, step, &[]), 1);
        }
        if size.steps > limits.max_inline_expansion || size.bytes > limits.max_inline_bytes {
            return Err(root.error(
                Code::ExpansionLimit,
                pattern.name.span,
                format!(
                    "written out, the pattern has {} steps and {} bytes; the limits are {} and {}",
                    size.steps, size.bytes, limits.max_inline_expansion, limits.max_inline_bytes
                ),
            ));
        }
        let mut expander = Expander {
            library: self,
            instances: vec![Instance {
                module: 0,
                parent: 0,
                capture: None,
                name: &pattern.name.text,
            }],
            bytes: 0,
            depth: 0,
            tree: 0,
        };
        let top = Rc::new(Context {
            module: 0,
            instance: 0,
            prefix: String::new(),
            arguments: Vec::new(),
        });
        let steps = match expander.sequence(&pattern.steps, &top) {
            Ok(steps) => steps,
            Err(d) => {
                let linked = Linked {
                    pattern: pattern.clone(),
                    instances: expander.instances,
                };
                return Err(Diagnostics(linked.localize(self, vec![d])));
            }
        };
        Ok(Linked {
            pattern: PatternDecl {
                name: pattern.name.clone(),
                scope: pattern.scope,
                steps,
            },
            instances: expander.instances,
        })
    }

    /// The modules loaded: name, hash and what was taken, for `explain`.
    pub(crate) fn resolved(&self) -> Vec<(String, [u8; 32], Vec<String>)> {
        let mut found: Vec<_> = self
            .modules
            .iter()
            .enumerate()
            .skip(1)
            .map(|(m, module)| {
                let mut taken = BTreeSet::new();
                for from in &self.modules {
                    for (line, &target) in from.file.imports.iter().zip(&from.imports) {
                        if target != m {
                            continue;
                        }
                        taken.extend(line.names.iter().map(|(n, _)| n.text.clone()));
                        if let Some(p) = &line.prefix {
                            taken.insert(format!("everything as {}", p.text));
                        }
                    }
                }
                (
                    module.name().unwrap_or_default(),
                    module.hash,
                    taken.into_iter().collect(),
                )
            })
            .collect();
        found.sort();
        found
    }

    pub(crate) fn pinned(&self) -> bool {
        self.pinned
    }
}

fn lock_is_for_another(lock: &Lock) -> Option<String> {
    if lock.core_version != env!("CARGO_PKG_VERSION") {
        return Some("the lock is for another core version".to_owned());
    }
    (lock.std_version != STD_VERSION)
        .then(|| "the lock is for another standard library version".to_owned())
}

/// The bytes of text and names a step itself holds.
fn payload(step: &Step) -> u64 {
    let set = |s: &SetExpr| -> usize {
        std::iter::once(&s.first)
            .chain(s.rest.iter().map(|(_, a)| a))
            .map(|a| match &a.kind {
                AtomKind::Named(_) => 8,
                AtomKind::Char(c, _) => c.len() + 8,
                AtomKind::OneOf(l) => l.iter().map(|s| s.len() + 8).sum(),
                AtomKind::Range(a, b) => a.len() + b.len() + 8,
            })
            .sum()
    };
    let bytes = match &step.kind {
        StepKind::Text(t, _) => t.len(),
        StepKind::Set(s) => set(s),
        StepKind::WholeWord { word, .. } => word.as_ref().map_or(0, set),
        StepKind::UpTo { stops, .. } => match stops {
            Stops::One(s) | Stops::LineStartingWith(s) => s.len(),
            Stops::OneOf(l) => l.iter().map(|s| s.len() + 8).sum(),
        },
        StepKind::Nested { open, close, .. } | StepKind::Wrapped { open, close, .. } => {
            open.len() + close.len()
        }
        StepKind::Param(n)
        | StepKind::SameName(n)
        | StepKind::SameText(n)
        | StepKind::SameCount { name: n, .. }
        | StepKind::Capture { name: n, .. } => n.text.len(),
        _ => 0,
    };
    bytes as u64
}

/// Where the substitution is.
struct Context<'a> {
    module: usize,
    instance: usize,
    /// Put before every capture name written here.
    prefix: String,
    /// Each formal, the step given for it, and where that step was written.
    arguments: Vec<(&'a str, &'a Step, Rc<Context<'a>>)>,
}

struct Expander<'a> {
    library: &'a Library,
    instances: Vec<Instance<'a>>,
    /// Levels of the tree being written.
    tree: usize,
    /// Bytes written so far, names with their prefixes included.
    bytes: u64,
    depth: usize,
}

type Expanded<T> = Result<T, Diagnostic>;

impl<'a> Expander<'a> {
    fn span(&self, span: Span, context: &Context<'_>) -> Expanded<Span> {
        let base = context.instance.checked_mul(STRIDE);
        let moved = base.and_then(|b| Some((b.checked_add(span.start)?, b.checked_add(span.end)?)));
        match moved {
            Some((start, end)) => Ok(Span { start, end }),
            None => Err(Diagnostic::new(
                Code::ExpansionLimit,
                span,
                "too many snippet uses",
            )),
        }
    }

    fn sequence(&mut self, steps: &'a [Step], context: &Rc<Context<'a>>) -> Expanded<Vec<Step>> {
        crate::work::tick(steps.len());
        let mut out = Vec::with_capacity(steps.len());
        for step in steps {
            match &step.kind {
                // In a sequence, a use is its steps, as if typed there.
                StepKind::Use { .. } => out.extend(self.used(step, context, None)?),
                _ => out.push(self.step(step, context)?),
            }
        }
        Ok(out)
    }

    /// The steps a use stands for. `captured` is the full name of the capture
    /// whose whole body it is.
    fn used(
        &mut self,
        step: &'a Step,
        context: &Rc<Context<'a>>,
        captured: Option<(&str, &'a str)>,
    ) -> Expanded<Vec<Step>> {
        let StepKind::Use { target, args } = &step.kind else {
            return Ok(vec![self.step(step, context)?]);
        };
        self.depth += 1;
        if self.depth > MAX_EXPAND_DEPTH {
            return Err(Diagnostic::new(
                Code::CompileLimit,
                self.span(step.span, context)?,
                "snippets and arguments nest too deeply",
            ));
        }
        let library = self.library;
        let out = if let Some((_, argument, written)) = context
            .arguments
            .iter()
            .find(|(formal, ..)| *formal == target.text)
        {
            // The argument means what it meant where it was written.
            self.used(argument, written, captured)
        } else if let Some(id) = library.resolve(context.module, &target.text) {
            let snippet = &library.snippets[id];
            let decl = library.decl(id);
            let instance = self.instances.len();
            self.instances.push(Instance {
                module: snippet.module,
                parent: context.instance,
                capture: captured.map(|(_, local)| local),
                name: &target.text,
            });
            let inner = Rc::new(Context {
                module: snippet.module,
                instance,
                prefix: match captured {
                    Some((full, _)) => format!("{full}."),
                    None => format!("#{instance}."),
                },
                arguments: decl
                    .formals
                    .iter()
                    .zip(args)
                    .map(|(f, a)| (f.text.as_str(), a, Rc::clone(context)))
                    .collect(),
            });
            self.sequence(&decl.steps, &inner)
        } else {
            Err(Diagnostic::new(
                Code::Internal,
                self.span(step.span, context)?,
                "a use that names nothing",
            ))
        };
        self.depth -= 1;
        out
    }

    /// One step where exactly one is needed.
    fn one(
        &mut self,
        step: &'a Step,
        context: &Rc<Context<'a>>,
        captured: Option<(&str, &'a str)>,
    ) -> Expanded<Step> {
        if !matches!(step.kind, StepKind::Use { .. }) {
            return self.step(step, context);
        }
        // The group a longer body becomes is a level too.
        self.enter(step, context)?;
        let mut steps = self.used(step, context, captured);
        self.tree -= 1;
        let steps = steps.as_mut().map_err(|e| e.clone())?;
        match steps.len() {
            1 => Ok(steps.remove(0)),
            _ => Ok(Step {
                span: self.span(step.span, context)?,
                kind: StepKind::Group(std::mem::take(steps)),
            }),
        }
    }

    /// The checks and the lowering recurse over what is written, so its depth
    /// is bounded **while** it is written, which bounds this recursion too.
    fn enter(&mut self, step: &Step, context: &Context<'_>) -> Expanded<()> {
        self.tree += 1;
        if self.tree > MAX_LINKED_DEPTH {
            return Err(Diagnostic::new(
                Code::CompileLimit,
                self.span(step.span, context)?,
                format!("written out, the pattern nests more than {MAX_LINKED_DEPTH} deep"),
            ));
        }
        Ok(())
    }

    fn boxed(&mut self, step: &'a Step, context: &Rc<Context<'a>>) -> Expanded<Box<Step>> {
        Ok(Box::new(self.one(step, context, None)?))
    }

    fn list(&mut self, steps: &'a [Step], context: &Rc<Context<'a>>) -> Expanded<Vec<Step>> {
        steps.iter().map(|s| self.one(s, context, None)).collect()
    }

    fn name(&mut self, name: &Name, context: &Context<'_>) -> Expanded<Name> {
        let text = format!("{}{}", context.prefix, name.text);
        self.charge(text.len() as u64, name.span, context)?;
        Ok(Name {
            text,
            span: self.span(name.span, context)?,
        })
    }

    /// The meter behind the computed size: names grow with their prefixes.
    fn charge(&mut self, bytes: u64, span: Span, context: &Context<'_>) -> Expanded<()> {
        self.bytes = self.bytes.saturating_add(bytes);
        if self.bytes > self.library.options.modules.max_inline_bytes {
            return Err(Diagnostic::new(
                Code::ExpansionLimit,
                self.span(span, context)?,
                "written out, the pattern holds too many bytes",
            ));
        }
        Ok(())
    }

    fn set(&self, set: &SetExpr, context: &Context<'_>) -> Expanded<SetExpr> {
        let mut set = set.clone();
        set.first.span = self.span(set.first.span, context)?;
        for (_, atom) in &mut set.rest {
            atom.span = self.span(atom.span, context)?;
        }
        Ok(set)
    }

    /// Copy one step that is not a use. Every variant is named.
    fn step(&mut self, step: &'a Step, context: &Rc<Context<'a>>) -> Expanded<Step> {
        crate::work::tick(1);
        if matches!(step.kind, StepKind::Use { .. }) {
            return self.one(step, context, None);
        }
        // An error ends the whole expansion, so the count need not unwind.
        self.enter(step, context)?;
        let written = self.copy(step, context);
        self.tree -= 1;
        written
    }

    fn copy(&mut self, step: &'a Step, context: &Rc<Context<'a>>) -> Expanded<Step> {
        self.charge(payload(step), step.span, context)?;
        let span = self.span(step.span, context)?;
        let kind = match &step.kind {
            StepKind::Use { .. } => return self.one(step, context, None),
            StepKind::Text(t, c) => StepKind::Text(t.clone(), *c),
            StepKind::Param(n) => StepKind::Param(Name {
                text: n.text.clone(),
                span: self.span(n.span, context)?,
            }),
            StepKind::Set(s) => StepKind::Set(self.set(s, context)?),
            StepKind::Plural(p) => StepKind::Plural(*p),
            StepKind::Optional(x) => StepKind::Optional(self.boxed(x, context)?),
            StepKind::Repeat {
                count,
                item,
                separator,
            } => StepKind::Repeat {
                count: *count,
                item: self.boxed(item, context)?,
                separator: match separator {
                    Some(s) => Some(self.boxed(s, context)?),
                    None => None,
                },
            },
            StepKind::Separated { item, separator } => StepKind::Separated {
                item: self.boxed(item, context)?,
                separator: self.boxed(separator, context)?,
            },
            StepKind::InlineEither(b) => StepKind::InlineEither(self.list(b, context)?),
            StepKind::BlockEither(branches) => {
                let mut out = Vec::with_capacity(branches.len());
                for b in branches {
                    out.push(self.sequence(b, context)?);
                }
                StepKind::BlockEither(out)
            }
            StepKind::AllOf(b) => StepKind::AllOf(self.list(b, context)?),
            StepKind::Group(steps) => StepKind::Group(self.sequence(steps, context)?),
            StepKind::Capture {
                name,
                count,
                body,
                trimmed,
            } => {
                let full = self.name(name, context)?;
                let captured = (!*count).then_some((full.text.as_str(), name.text.as_str()));
                let body = Box::new(self.one(body, context, captured)?);
                StepKind::Capture {
                    name: full,
                    count: *count,
                    body,
                    trimmed: *trimmed,
                }
            }
            StepKind::Context {
                behind,
                negated,
                child,
            } => StepKind::Context {
                behind: *behind,
                negated: *negated,
                child: self.boxed(child, context)?,
            },
            StepKind::RestOfLine => StepKind::RestOfLine,
            StepKind::RestOfText => StepKind::RestOfText,
            StepKind::LineBreak { unicode } => StepKind::LineBreak { unicode: *unicode },
            StepKind::Position(a) => StepKind::Position(*a),
            StepKind::UpTo { include, stops } => StepKind::UpTo {
                include: *include,
                stops: stops.clone(),
            },
            StepKind::WholeWord { item, word } => StepKind::WholeWord {
                item: self.boxed(item, context)?,
                word: match word {
                    Some(w) => Some(self.set(w, context)?),
                    None => None,
                },
            },
            StepKind::Except { item, except } => StepKind::Except {
                item: self.boxed(item, context)?,
                except: self.boxed(except, context)?,
            },
            StepKind::SameName(n) => StepKind::SameName(self.name(n, context)?),
            StepKind::SameText(n) => StepKind::SameText(self.name(n, context)?),
            StepKind::SameCount {
                counted,
                name,
                at_least,
            } => StepKind::SameCount {
                counted: self.boxed(counted, context)?,
                name: self.name(name, context)?,
                at_least: *at_least,
            },
            StepKind::RunSame(n) => StepKind::RunSame(*n),
            StepKind::Nested {
                open,
                close,
                depth,
                inner,
            } => StepKind::Nested {
                open: open.clone(),
                close: close.clone(),
                depth: *depth,
                inner: self.boxed(inner, context)?,
            },
            StepKind::Wrapped { open, close, item } => StepKind::Wrapped {
                open: open.clone(),
                close: close.clone(),
                item: self.boxed(item, context)?,
            },
        };
        Ok(Step { span, kind })
    }
}

impl Linked<'_> {
    /// The pattern, then the captures and snippets down to instance `k`. Long
    /// names are cut: a path is for reading.
    fn path(&self, mut k: usize) -> Vec<String> {
        let cut = |s: &str| -> String {
            match s.char_indices().nth(48) {
                Some((end, _)) => format!("{}…", &s[..end]),
                None => s.to_owned(),
            }
        };
        let mut path = Vec::new();
        while let Some(instance) = self.instances.get(k) {
            path.push(cut(instance.name));
            path.extend(instance.capture.map(cut));
            if k == 0 {
                break;
            }
            k = instance.parent;
        }
        path.reverse();
        path
    }

    /// Turn linked offsets back into places, with the chain of uses. The same
    /// finding in many instances of one snippet is reported once.
    pub(crate) fn localize(&self, library: &Library, found: Vec<Diagnostic>) -> Vec<Diagnostic> {
        if self.instances.is_empty() {
            return found;
        }
        let local = |span: Span| {
            let k = (span.start / STRIDE).min(self.instances.len() - 1);
            let base = k * STRIDE;
            let at = Span {
                start: span.start.saturating_sub(base),
                end: span.end.saturating_sub(base),
            };
            (k, at)
        };
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for mut d in found {
            let (k, span) = local(d.span);
            let instance = &self.instances[k];
            if !seen.insert((d.code, instance.module, span.start, span.end)) {
                continue;
            }
            let module = &library.modules[instance.module];
            d.span = span;
            let mut origin = Origin {
                module: module.name(),
                path: self.path(k),
                place: module.id.is_some().then(|| module.place(span.start)),
                notes: Vec::new(),
            };
            let related = std::mem::take(&mut d.related);
            for (span, label) in related {
                let (j, span) = local(span);
                let other = &self.instances[j];
                let module = &library.modules[other.module];
                let (line, column, _) = module.place(span.start);
                origin.notes.push(format!(
                    "see {}{line}:{column} via {}: {label}",
                    module.name().map(|m| format!("{m} ")).unwrap_or_default(),
                    self.path(j).join(" › ")
                ));
            }
            if origin.path.len() > 1 || module.id.is_some() || !origin.notes.is_empty() {
                d.origin = Some(Box::new(origin));
            }
            out.push(d);
        }
        out
    }
}

/// Is the capture name one no source wrote?
pub(crate) fn hidden(name: &str) -> bool {
    name.starts_with('#')
}

/// A capture name as its author knows it, without the instance number.
pub(crate) fn shown(name: &str) -> &str {
    match name.strip_prefix('#') {
        Some(rest) => rest.split_once('.').map_or(rest, |(_, n)| n),
        None => name,
    }
}

/// Remove the hidden captures no comparison refers to: they only named text
/// that is not returned.
pub(crate) fn strip_hidden(steps: &mut [Step]) {
    let referenced: BTreeSet<String> = every_step(steps)
        .iter()
        .filter_map(|s| match &s.kind {
            StepKind::SameName(n) | StepKind::SameText(n) | StepKind::SameCount { name: n, .. } => {
                Some(n.text.clone())
            }
            _ => None,
        })
        .collect();
    let mut stack: Vec<&mut Step> = steps.iter_mut().collect();
    while let Some(step) = stack.pop() {
        while let StepKind::Capture {
            name, count, body, ..
        } = &mut step.kind
        {
            // A count capture changes what is matched; it stays.
            if !hidden(&name.text) || *count || referenced.contains(&name.text) {
                break;
            }
            let body = std::mem::replace(&mut **body, StepKind::RestOfText.into());
            *step = body;
        }
        stack.extend(step.children_mut());
    }
}

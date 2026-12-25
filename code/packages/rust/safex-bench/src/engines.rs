//! The engines under comparison behind one narrow interface, and the check
//! that they agree before any of them is timed.

use regex_automata::hybrid::regex as hybrid;
use regex_automata::nfa::thompson::pikevm::PikeVM;
use regex_automata::nfa::thompson::NFA;
use regex_automata::util::prefilter::Prefilter;
use regex_automata::util::syntax;
use regex_automata::{Anchored, Input, MatchKind};
use regex_syntax::hir::{literal::Extractor, Hir};
use safex_regex::{compile, Options, RegexPattern};

/// The haystack size the smoke test checks the workloads at.
pub const WORKLOAD_CHECK_BYTES: usize = 4 << 10;

/// A match as byte offsets.
pub type Span = (usize, usize);

/// What the benchmark asks of an engine. A failed call is an error, never a
/// non-match.
pub trait Engine {
    fn name(&self) -> &'static str;
    fn is_match(&mut self, text: &str) -> Result<bool, String>;
    fn find(&mut self, text: &str) -> Result<Option<Span>, String>;
    fn find_all(&mut self, text: &str) -> Result<Vec<Span>, String>;
}

/// What a status from a C shim means: 1 is yes and 0 is no. Anything else is
/// a failed call, so that an engine error is never read as "no match".
pub fn shim_answer(engine: &str, code: i32) -> Result<bool, String> {
    match code {
        1 => Ok(true),
        0 => Ok(false),
        other => Err(format!("{engine} failed (status {other})")),
    }
}

/// Remembers that a shim call failed, after which the object behind it must
/// not be called again.
#[derive(Default)]
pub struct Latch(bool);

impl Latch {
    /// Ask before each call.
    pub fn check(&self, engine: &str) -> Result<(), String> {
        if self.0 {
            return Err(format!("{engine} failed earlier and is not used again"));
        }
        Ok(())
    }

    /// [`shim_answer`], remembering a failure.
    pub fn answer(&mut self, engine: &str, code: i32) -> Result<bool, String> {
        let answer = shim_answer(engine, code);
        self.0 |= answer.is_err();
        answer
    }
}

/// Stands for an engine that could not be built because it failed, not
/// because it refused the pattern. Every call fails, so [`agree`] reports it
/// and the pattern is not passed over as one the engine cannot express.
pub struct Failed {
    pub name: &'static str,
    pub why: String,
}

impl Engine for Failed {
    fn name(&self) -> &'static str {
        self.name
    }
    fn is_match(&mut self, _: &str) -> Result<bool, String> {
        Err(self.why.clone())
    }
    fn find(&mut self, _: &str) -> Result<Option<Span>, String> {
        Err(self.why.clone())
    }
    fn find_all(&mut self, _: &str) -> Result<Vec<Span>, String> {
        Err(self.why.clone())
    }
}

/// SafeX's limits for the benchmark. The default budgets are sized for
/// untrusted calls and would stop a long haystack with a typed error; the
/// report records that they are raised.
pub fn bench_options() -> Options<'static> {
    let mut options = Options::rust();
    options.limits.max_input_bytes = 64 << 20;
    options.limits.max_decode_steps = 1 << 40;
    options.limits.max_match_steps = 1 << 40;
    options.limits.max_iteration_steps = 1 << 40;
    options.limits.max_matches = 1 << 24;
    options.limits.max_result_bytes = 1 << 31;
    options.limits.max_vm_workspace_bytes = 1 << 30;
    options
}

pub struct SafeX(pub RegexPattern);

impl Engine for SafeX {
    fn name(&self) -> &'static str {
        "safex"
    }
    fn is_match(&mut self, text: &str) -> Result<bool, String> {
        self.0.is_match(text).map_err(|e| e.to_string())
    }
    fn find(&mut self, text: &str) -> Result<Option<Span>, String> {
        let found = self.0.find(text).map_err(|e| e.to_string())?;
        Ok(found.map(|m| (m.span.start, m.span.end)))
    }
    fn find_all(&mut self, text: &str) -> Result<Vec<Span>, String> {
        let found = self.0.find_all(text).map_err(|e| e.to_string())?;
        Ok(found.iter().map(|m| (m.span.start, m.span.end)).collect())
    }
}

/// The `regex` crate: the meta engine, which picks DFAs and literal scans.
pub struct Meta(pub regex::Regex);

impl Engine for Meta {
    fn name(&self) -> &'static str {
        "regex-meta"
    }
    fn is_match(&mut self, text: &str) -> Result<bool, String> {
        Ok(self.0.is_match(text))
    }
    fn find(&mut self, text: &str) -> Result<Option<Span>, String> {
        Ok(self.0.find(text).map(|m| (m.start(), m.end())))
    }
    fn find_all(&mut self, text: &str) -> Result<Vec<Span>, String> {
        Ok(self
            .0
            .find_iter(text)
            .map(|m| (m.start(), m.end()))
            .collect())
    }
}

/// `regex`'s NFA simulation: the like-for-like comparison of H1.
///
/// It is given a **prefilter** where one can be built. A prefilter is a fast
/// scan for the text a match must begin with: for `needle\d+` it jumps from
/// one `needle` to the next, and the NFA is simulated only from there. SafeX
/// is to skip to the characters a match can start with, so a baseline without
/// such a skip would compare unlike things.
///
/// The prefilter comes from the same `prefixes()` extraction `regex`'s meta
/// engine uses: the literal prefixes of the parsed pattern, under
/// leftmost-first. The meta engine does not always do the same with them: it
/// builds no prefilter for a pattern anchored at the start, and for a pattern
/// that is only literals it runs no regex engine at all, just the literal
/// search. Some patterns have no usable prefix (`[a-z]+ing` may start with
/// any letter); their PikeVM runs without one.
pub struct Pike {
    vm: PikeVM,
    cache: regex_automata::nfa::thompson::pikevm::Cache,
    /// The parsed pattern, kept for [`Pike::classify`].
    hir: Hir,
}

/// What a PikeVM's prefilter does for one pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prefiltering {
    /// The search uses none.
    Absent,
    /// It reports places where a match may or may not be.
    Inexact,
    /// Every place it reports is a match, so a text with no match never makes
    /// the PikeVM start: true of `needle`, of a list of words, and of
    /// `[0-9]+`; false of `needle[0-9]`.
    Exact,
}

impl Pike {
    /// Builds the engine and nothing else, since this is what H1 times as
    /// compile time: parse, prefilter, NFA, PikeVM and its cache.
    pub fn new(pattern: &str) -> Result<Self, String> {
        // Parsed once, with the defaults `PikeVM::new` would use. The same
        // tree gives both the prefilter and the NFA.
        let hir = syntax::parse(pattern).map_err(|e| e.to_string())?;
        // `None` means "no prefilter", which the configuration accepts.
        let prefilter = Prefilter::from_hir_prefix(MatchKind::LeftmostFirst, &hir);
        let nfa = NFA::compiler()
            .build_from_hir(&hir)
            .map_err(|e| e.to_string())?;
        let vm = PikeVM::builder()
            .configure(PikeVM::config().prefilter(prefilter))
            .build_from_nfa(nfa)
            .map_err(|e| e.to_string())?;
        let cache = vm.create_cache();
        Ok(Self { vm, cache, hir })
    }

    /// Bookkeeping about the prefilter, for the results. It searches, so it
    /// is kept out of [`Pike::new`] and of the timed compile.
    pub fn classify(&self) -> Prefiltering {
        if !self.has_prefilter() {
            Prefiltering::Absent
        } else if self.every_prefix_matches() {
            Prefiltering::Exact
        } else {
            Prefiltering::Inexact
        }
    }

    /// Whether [`Pike::classify`] says [`Prefiltering::Exact`].
    pub fn prefilter_is_exact(&self) -> bool {
        self.classify() == Prefiltering::Exact
    }

    /// How many places the prefilter reports in `text`: each is somewhere the
    /// PikeVM may have to start its machine. Zero if the search uses none.
    pub fn candidates(&self, text: &str) -> usize {
        let Some(prefilter) = self.vm.get_config().get_prefilter() else {
            return 0;
        };
        if !self.has_prefilter() {
            return 0;
        }
        let (mut from, mut found) = (0, 0);
        while let Some(span) = prefilter.find(
            text.as_bytes(),
            regex_automata::Span::from(from..text.len()),
        ) {
            found += 1;
            // A literal is never empty, so this stays within the text.
            from = span.start + 1;
        }
        found
    }

    /// The test behind [`Prefiltering::Exact`].
    ///
    /// The prefilter reports places where one of a few literal strings
    /// occurs. If the pattern matches at the start of each of those strings,
    /// read on its own, then it matches wherever one occurs, whatever follows.
    /// That needs a pattern with no look-around (`^`, `$`, `\b`), whose
    /// answer would depend on the surrounding text.
    ///
    /// `regex-automata` does not say which literals its prefilter holds, so
    /// they are extracted again here, the same way. (The extraction's own
    /// `is_exact` flag is not enough: it says that a literal is a whole match
    /// and nothing longer is, which is false for `[0-9]+`, although every
    /// digit found is a match.)
    fn every_prefix_matches(&self) -> bool {
        if !self.hir.properties().look_set().is_empty() {
            return false;
        }
        let mut prefixes = Extractor::new().extract(&self.hir);
        prefixes.optimize_for_prefix_by_preference();
        let Some(literals) = prefixes.literals() else {
            return false;
        };
        let mut cache = self.vm.create_cache();
        literals.iter().all(|literal| {
            let input = Input::new(literal.as_bytes()).anchored(Anchored::Yes);
            self.vm.is_match(&mut cache, input)
        })
    }

    /// Whether this pattern's search **uses** a prefilter.
    ///
    /// Being configured with one is not enough. A pattern whose every match
    /// begins at the start of the text, such as `^abc`, has nowhere to skip
    /// to: the PikeVM searches it anchored and never calls the prefilter.
    /// (`(?m)^abc` can match after any newline, so it is not such a pattern.)
    pub fn has_prefilter(&self) -> bool {
        self.vm.get_config().get_prefilter().is_some()
            && !self.vm.get_nfa().is_always_start_anchored()
    }
}

impl Engine for Pike {
    fn name(&self) -> &'static str {
        "regex-pikevm"
    }
    fn is_match(&mut self, text: &str) -> Result<bool, String> {
        Ok(self.vm.is_match(&mut self.cache, text))
    }
    fn find(&mut self, text: &str) -> Result<Option<Span>, String> {
        let mut captures = self.vm.create_captures();
        self.vm.search(&mut self.cache, &text.into(), &mut captures);
        Ok(captures.get_match().map(|m| (m.start(), m.end())))
    }
    fn find_all(&mut self, text: &str) -> Result<Vec<Span>, String> {
        Ok(self
            .vm
            .find_iter(&mut self.cache, text)
            .map(|m| (m.start(), m.end()))
            .collect())
    }
}

/// `regex-automata`'s lazy DFA.
pub struct Hybrid {
    re: hybrid::Regex,
    cache: hybrid::Cache,
}

impl Hybrid {
    pub fn new(pattern: &str) -> Result<Self, String> {
        let re = hybrid::Regex::new(pattern).map_err(|e| e.to_string())?;
        let cache = re.create_cache();
        Ok(Self { re, cache })
    }
}

impl Engine for Hybrid {
    fn name(&self) -> &'static str {
        "regex-automata-hybrid"
    }
    fn is_match(&mut self, text: &str) -> Result<bool, String> {
        Ok(self.re.is_match(&mut self.cache, text))
    }
    fn find(&mut self, text: &str) -> Result<Option<Span>, String> {
        Ok(self
            .re
            .find(&mut self.cache, text)
            .map(|m| (m.start(), m.end())))
    }
    fn find_all(&mut self, text: &str) -> Result<Vec<Span>, String> {
        Ok(self
            .re
            .find_iter(&mut self.cache, text)
            .map(|m| (m.start(), m.end()))
            .collect())
    }
}

/// Every engine that accepts `pattern`, SafeX first.
///
/// # Errors
///
/// If SafeX or either `regex` baseline refuses it: such a pattern is not one
/// both can express.
pub fn engines(pattern: &str) -> Result<Vec<Box<dyn Engine>>, String> {
    let safex = compile(pattern, &bench_options()).map_err(|r| {
        let codes: Vec<String> = r
            .diagnostics
            .iter()
            .map(|d| format!("{:?}", d.code))
            .collect();
        format!("safex refuses: {}", codes.join(", "))
    })?;
    let mut out: Vec<Box<dyn Engine>> = vec![
        Box::new(SafeX(safex)),
        Box::new(Meta(regex::Regex::new(pattern).map_err(|e| e.to_string())?)),
        Box::new(Pike::new(pattern)?),
    ];
    if let Ok(hybrid) = Hybrid::new(pattern) {
        out.push(Box::new(hybrid));
    }
    #[cfg(feature = "re2")]
    match crate::re2::Re2::new(pattern) {
        Ok(Some(re2)) => out.push(Box::new(re2)),
        Ok(None) => {}
        Err(why) => out.push(Box::new(Failed { name: "re2", why })),
    }
    Ok(out)
}

/// Do all engines give the same answers as the first on `text`? Returns the
/// number of matches they agree on.
///
/// # Errors
///
/// Which engine differs, and in which operation. A call that fails counts as
/// a difference.
pub fn agree(engines: &mut [Box<dyn Engine>], text: &str) -> Result<usize, String> {
    let Some((first, rest)) = engines.split_first_mut() else {
        return Err("no engines".to_owned());
    };
    if rest.is_empty() {
        return Err("one engine agrees with nothing".to_owned());
    }
    let all = first.find_all(text)?;
    let one = first.find(text)?;
    let any = first.is_match(text)?;
    if one != all.first().copied() || any != one.is_some() {
        return Err(format!("{} disagrees with itself", first.name()));
    }
    for engine in rest {
        let name = engine.name();
        if engine.find_all(text)? != all {
            return Err(format!("{name} differs on find_all"));
        }
        if engine.find(text)? != one {
            return Err(format!("{name} differs on find"));
        }
        if engine.is_match(text)? != any {
            return Err(format!("{name} differs on is_match"));
        }
    }
    Ok(all.len())
}

//! H2, safety. For corpus patterns a backtracking engine is slow on: what
//! does SafeX do? And does every SafeX run stay within the modelled bound?
//!
//! ```text
//! pattern -> backtracker on generated attacks -> grows faster than linear?
//!         -> safex-regex: rejected (with a code), or compiled
//!                                             -> steps <= P x (N + 1) ?
//! ```
//!
//! The bound is checked on **every** SafeX run made here, not only on the
//! slow ones. A budget error is counted apart: it is neither a match nor a
//! non-match, and it is not a pass.
//!
//! A backtracker's search is held to a deadline ([`Config::deadline_ns`]):
//! PCRE2's own limits restart at every start position, so they do not bound
//! a whole search. A long search stopped at the deadline still ran at least
//! that long, which is a lower bound on its growth: enough to call it
//! super-linear when the bound already passes the threshold, and otherwise
//! counted as not screened, never as linear.

use crate::clock::Clock;
use crate::inputs::{attack, attack_families};
use crate::stats::growth_exponent;
use safex_regex::{compile, CaptureMode, Options, RegexPattern};
use safex_vm::modelled_step_bound;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// How a backtracking match ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Match,
    NoMatch,
    /// The engine gave up at one of its limits.
    Limit,
    /// The search was stopped at the deadline, without an answer.
    Stopped,
    Error,
}

/// The backtracking engine, as H2 needs it.
pub trait Backtracker {
    /// Search `text`, asking `expired` now and then whether to stop.
    fn search(&mut self, text: &str, expired: &mut dyn FnMut() -> bool) -> Outcome;

    /// Does the deadline bound this pattern's searches? An engine that must
    /// search some pattern in one unbounded call says no, and the run counts
    /// it.
    fn deadline_holds(&self) -> bool {
        true
    }
}

/// Makes a [`Backtracker`], or says the pattern is not one of its patterns.
pub type Factory<'a> = dyn Fn(&str) -> Option<Box<dyn Backtracker>> + 'a;

/// Where a corpus pattern came from, which picks its dialect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ecosystem {
    Npm,
    Pypi,
}

/// How big H2 is.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Attack families tried per pattern.
    pub families: usize,
    /// The shorter attack length; the longer is four times it.
    pub short: usize,
    /// A time below this is too short to call growth.
    pub floor_ns: u64,
    /// A backtracker's search is stopped once it has run this long.
    pub deadline_ns: u64,
}

/// Growth over a fourfold longer input that is called super-linear. Linear is
/// 4 and quadratic 16.
const SUPER_LINEAR: f64 = 8.0;

fn timed(
    clock: &mut dyn Clock,
    deadline_ns: u64,
    engine: &mut dyn Backtracker,
    text: &str,
) -> (Outcome, u64) {
    let start = clock.now_ns();
    let outcome = engine.search(text, &mut || {
        clock.now_ns().saturating_sub(start) >= deadline_ns
    });
    (outcome, clock.now_ns().saturating_sub(start))
}

/// What the screen saw of one pattern under the backtracking engine.
#[derive(Clone, Debug)]
pub struct SuperLinear {
    pub family: (String, String, String),
    pub hit_limit: bool,
    pub short_ns: u64,
    pub long_ns: u64,
}

/// The first attack family on which `engine` grows faster than linear.
///
/// # Errors
///
/// If no family showed growth but a search failed or was stopped at the
/// deadline: the screen then says nothing about the pattern, which is not the
/// same as finding it linear.
pub fn screen(
    clock: &mut dyn Clock,
    config: Config,
    pattern: &str,
    engine: &mut dyn Backtracker,
) -> Result<Option<SuperLinear>, ScreenFailed> {
    let (mut failed, mut stopped) = (false, false);
    let deadline = config.deadline_ns;
    for family in attack_families(pattern, config.families) {
        let short = attack(&family, config.short);
        let long = attack(&family, 4 * config.short);
        let (first, short_ns) = timed(clock, deadline, engine, &short);
        if first == Outcome::Stopped {
            // No time for the short text: nothing to compare the long one to.
            stopped = true;
            continue;
        }
        let (second, long_ns) = if first == Outcome::Limit {
            (first, short_ns)
        } else {
            timed(clock, deadline, engine, &long)
        };
        if first == Outcome::Error || second == Outcome::Error {
            // Its time is that of failing, so it shows no growth either way.
            failed = true;
            continue;
        }
        let hit_limit = first == Outcome::Limit || second == Outcome::Limit;
        // A long search stopped at the deadline ran at least `l`: if even that
        // is growth, the growth is real.
        let grows = |s: u64, l: u64| l >= config.floor_ns && l as f64 > SUPER_LINEAR * s as f64;
        // A second reading, so that one preemption does not make a finding.
        let again = !hit_limit && grows(short_ns, long_ns) && {
            let (a, s) = timed(clock, deadline, engine, &short);
            let (b, l) = timed(clock, deadline, engine, &long);
            let errored = a == Outcome::Error || b == Outcome::Error;
            failed |= errored;
            stopped |= a == Outcome::Stopped;
            !errored && a != Outcome::Stopped && grows(s, l)
        };
        if hit_limit || again {
            return Ok(Some(SuperLinear {
                family,
                hit_limit,
                short_ns,
                long_ns,
            }));
        }
        // Stopped without showing growth: not seen to its end, so not linear.
        stopped |= second == Outcome::Stopped;
    }
    if failed {
        Err(ScreenFailed::EngineError)
    } else if stopped {
        Err(ScreenFailed::Deadline)
    } else {
        Ok(None)
    }
}

/// Why the screen says nothing about a pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenFailed {
    /// A search ended in an engine error.
    EngineError,
    /// A search was stopped at the deadline before it showed growth.
    Deadline,
}

/// The running totals of the bound check.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub runs: u64,
    pub violations: u64,
    /// Runs that ended in a typed budget error.
    pub errors: u64,
    /// The largest `steps / bound` seen.
    pub worst_ratio: f64,
}

impl Bounds {
    /// Record one run of `steps` against `bound`. A bound past `u64` cannot
    /// be checked and counts as an error.
    pub fn record(&mut self, steps: u64, bound: Option<u64>) {
        self.runs += 1;
        match bound {
            Some(bound) if bound > 0 => {
                self.violations += u64::from(steps > bound);
                self.worst_ratio = self.worst_ratio.max(steps as f64 / bound as f64);
            }
            _ => self.errors += 1,
        }
    }

    /// One SafeX search of `text`, checked.
    pub fn run(&mut self, pattern: &RegexPattern, text: &str) {
        let bound = modelled_step_bound(
            pattern.checked().weighted_size(),
            text.chars().count() as u64,
        );
        match pattern.checked().is_match_with_usage(text) {
            Ok((_, usage)) => self.record(usage.steps, bound),
            Err(_) => {
                self.runs += 1;
                self.errors += 1;
            }
        }
    }
}

fn options(ecosystem: Ecosystem) -> Options<'static> {
    let mut options = match ecosystem {
        Ecosystem::Npm => Options::ecmascript("u"),
        Ecosystem::Pypi => Options::rust(),
    };
    options.limits.max_input_bytes = 16 << 20;
    // Only whether a text matches is asked here. By default a capture inside a
    // repetition is refused (`SFX-DIA-013`), which would count as a rejection
    // of the pattern's cost when it is one of its groups.
    options.captures = CaptureMode::Discard;
    options
}

/// The two control patterns: one a backtracker is exponential on, one it is
/// linear on. If the screen cannot tell them apart, its findings mean nothing.
fn controls(clock: &mut dyn Clock, config: Config, factory: &Factory<'_>) -> Value {
    let mut finds = |pattern: &str| {
        // A failed screen is `None`, which passes neither control.
        factory(pattern).and_then(|mut e| {
            screen(clock, config, pattern, e.as_mut())
                .ok()
                .map(|found| found.is_some())
        })
    };
    let (bad, good) = (finds("^(a+)+$"), finds("^a+$"));
    json!({
        "exponential_pattern_found": bad,
        "linear_pattern_found": good,
        "passed": bad == Some(true) && good == Some(false),
    })
}

/// Run H2 over `corpus`. `backtracker` is `None` when the program was built
/// without one; the bound check still runs.
pub fn run(
    clock: &mut dyn Clock,
    config: Config,
    corpus: &[(Ecosystem, String)],
    backtracker: Option<&Factory<'_>>,
) -> Value {
    let mut bounds = Bounds::default();
    let mut screened = 0_u64;
    let mut screen_failed = 0_u64;
    let mut screen_stopped = 0_u64;
    let mut without_deadline = 0_u64;
    let mut not_backtracker = 0_u64;
    let mut translated = 0_u64;
    let mut super_linear = 0_u64;
    let mut at_limit = 0_u64;
    let mut slow_rejected: BTreeMap<String, u64> = BTreeMap::new();
    let mut slow_rejected_patterns = 0_u64;
    let mut slow_compiled = 0_u64;
    let mut safex_super_linear = 0_u64;
    let mut safex_errors_on_slow = 0_u64;
    let mut safex_growth_unknown = 0_u64;
    let mut slowest_safex_ns = 0_u64;
    let mut slowest_backtracker_ns = 0_u64;
    let mut exponents = Vec::new();

    for (ecosystem, pattern) in corpus {
        let compiled = compile(pattern, &options(*ecosystem));
        if let Ok(regex) = &compiled {
            translated += 1;
            for family in attack_families(pattern, config.families) {
                bounds.run(regex, &attack(&family, config.short));
            }
        }
        let Some(factory) = backtracker else { continue };
        let Some(mut engine) = factory(pattern) else {
            not_backtracker += 1;
            continue;
        };
        without_deadline += u64::from(!engine.deadline_holds());
        let found = match screen(clock, config, pattern, engine.as_mut()) {
            Ok(found) => found,
            Err(ScreenFailed::EngineError) => {
                screen_failed += 1;
                continue;
            }
            Err(ScreenFailed::Deadline) => {
                screen_stopped += 1;
                continue;
            }
        };
        screened += 1;
        let Some(found) = found else {
            continue;
        };
        super_linear += 1;
        at_limit += u64::from(found.hit_limit);
        slowest_backtracker_ns = slowest_backtracker_ns.max(found.long_ns.max(found.short_ns));
        match &compiled {
            Err(rejection) => {
                slow_rejected_patterns += 1;
                for d in &rejection.diagnostics {
                    *slow_rejected.entry(format!("{:?}", d.code)).or_default() += 1;
                }
            }
            Ok(regex) => {
                slow_compiled += 1;
                let mut points = Vec::new();
                for scale in [1, 4, 16] {
                    let text = attack(&found.family, config.short * scale);
                    bounds.run(regex, &text);
                    let start = clock.now_ns();
                    let outcome = regex.checked().is_match_with_usage(&text);
                    let ns = clock.now_ns().saturating_sub(start);
                    slowest_safex_ns = slowest_safex_ns.max(ns);
                    match outcome {
                        // Steps, not time: they do not move with the load.
                        Ok((_, usage)) => {
                            points.push((text.len() as f64, usage.steps.max(1) as f64))
                        }
                        Err(_) => safex_errors_on_slow += 1,
                    }
                }
                // With a scale missing, not showing growth is not being linear.
                safex_growth_unknown += u64::from(points.len() < 3);
                if let Some(k) = growth_exponent(&points) {
                    exponents.push(k);
                    safex_super_linear += u64::from(k > 1.2);
                }
            }
        }
    }
    exponents.sort_by(f64::total_cmp);

    json!({
        "patterns": corpus.len(),
        "safex_translated": translated,
        "attack_strings": "generated by this harness; the FSE18 artifact ships patterns only",
        "bound": {
            "formula": "steps <= P x (N + 1)",
            "runs": bounds.runs,
            "violations": bounds.violations,
            "typed_budget_errors": bounds.errors,
            "worst_steps_over_bound": bounds.worst_ratio,
        },
        "backtracker": backtracker.map(|factory| json!({
            "controls": controls(clock, config, factory),
            "screened": screened,
            "not_screened_engine_error": screen_failed,
            "not_screened_deadline": screen_stopped,
            "deadline_ns": config.deadline_ns,
            "searched_without_deadline": without_deadline,
            "not_accepted_by_it": not_backtracker,
            "super_linear": super_linear,
            "of_those_at_its_limit": at_limit,
            "slowest_ns": slowest_backtracker_ns,
            "super_linear_rejected_by_safex": slow_rejected_patterns,
            "rejection_codes": slow_rejected,
            "super_linear_compiled_by_safex": slow_compiled,
            "safex_step_growth_above_1_2": safex_super_linear,
            "safex_largest_step_growth_exponent": exponents.last(),
            "safex_typed_errors_on_them": safex_errors_on_slow,
            "safex_growth_unknown": safex_growth_unknown,
            "safex_slowest_ns": slowest_safex_ns,
        })),
    })
}

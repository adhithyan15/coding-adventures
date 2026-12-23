//! # What the host says about a pattern
//!
//! The same characters mean different things in different dialects, and even
//! one dialect's answer depends on the API call: `test`, sticky `exec` and a
//! full match differ only in anchoring (SAFEX21 §7.3). So the caller states
//! all of it; nothing is guessed from the pattern.

use safex_vm::{Extent, Limits};

/// Which regex language the pattern is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// The syntax of the Rust `regex` crate.
    RustRegex,
    /// ECMAScript `RegExp` in Unicode (`u`) mode.
    EcmaScript,
}

/// Which host call the pattern is used with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiMode {
    /// Find anywhere: `Regex::is_match`, `find`; `test`, `exec`.
    Search,
    /// Anchored at offset 0: ECMAScript's sticky behaviour at `lastIndex` 0.
    AtStart,
    /// The whole input.
    FullMatch,
}

impl ApiMode {
    pub(crate) fn extent(self) -> Extent {
        match self {
            ApiMode::Search => Extent::Search,
            ApiMode::AtStart => Extent::AtStart,
            ApiMode::FullMatch => Extent::WholeText,
        }
    }
}

/// Whether capturing groups record what they matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    /// As the dialect does. A capture inside a repetition is then refused.
    Keep,
    /// Every group is non-capturing. The overall match is unchanged.
    Discard,
}

/// The front end's own budgets (SAFEX21 §7.5). The core's [`Limits`] apply
/// after them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrontLimits {
    /// UTF-8 bytes of the pattern.
    pub max_pattern_bytes: usize,
    /// Groups open at once.
    pub max_group_depth: usize,
    /// Syntax nodes. Each literal character is one; the engine joins them.
    pub max_nodes: usize,
    /// Capture groups.
    pub max_groups: usize,
    /// Items written in one class.
    pub max_class_items: usize,
    /// Class ranges, summed over the pattern.
    pub max_total_ranges: usize,
    /// The largest number in `{m,n}`.
    pub max_repeat: u32,
}

impl Default for FrontLimits {
    fn default() -> Self {
        Self {
            max_pattern_bytes: 65_536,
            max_group_depth: 64,
            max_nodes: 65_536,
            max_groups: 255,
            max_class_items: 4_096,
            max_total_ranges: 65_536,
            max_repeat: 10_000,
        }
    }
}

/// Told which branches of the parser ran, for a test's coverage signal. It
/// cannot change anything, and production leaves it unset.
///
/// `Sync`, so that [`Options`] holding one can still be shared and sent
/// between threads.
pub trait Probe: std::fmt::Debug + Sync {
    /// A branch was taken. Numbers are stable only within one build.
    fn reached(&self, point: u32);
}

// Checked when the crate is compiled: a server shares one `Options` across
// its threads.
const fn send_and_sync<T: Send + Sync>() {}
const _: () = send_and_sync::<Options<'static>>();

/// Everything the host says about a pattern.
#[derive(Clone, Copy, Debug)]
pub struct Options<'a> {
    /// The dialect.
    pub dialect: Dialect,
    /// The flags the host sets: letters, as after `/re/` in JavaScript.
    pub flags: &'a str,
    /// The host call.
    pub api: ApiMode,
    /// What groups record.
    pub captures: CaptureMode,
    /// Front-end budgets.
    pub front: FrontLimits,
    /// Engine budgets.
    pub limits: Limits,
    /// For tests; `None` in production.
    #[doc(hidden)]
    pub probe: Option<&'a dyn Probe>,
}

impl<'a> Options<'a> {
    /// Rust `regex` defaults: no flags, unanchored search.
    pub fn rust() -> Self {
        Self {
            dialect: Dialect::RustRegex,
            flags: "",
            api: ApiMode::Search,
            captures: CaptureMode::Keep,
            front: FrontLimits::default(),
            limits: Limits::default(),
            probe: None,
        }
    }

    /// ECMAScript with the given flags, which must include `u`.
    pub fn ecmascript(flags: &'a str) -> Self {
        Self {
            dialect: Dialect::EcmaScript,
            flags,
            ..Self::rust()
        }
    }

    /// The same options for another host call.
    pub fn api(mut self, api: ApiMode) -> Self {
        self.api = api;
        self
    }

    /// The same options with another capture mode.
    pub fn captures(mut self, captures: CaptureMode) -> Self {
        self.captures = captures;
        self
    }
}

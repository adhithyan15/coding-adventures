//! # mosaic-kit-dump: what a kernel primitive means, written down (UI97 brick 3)
//!
//! MosaicBook previews components by compiling `.mil` packages. A **kernel
//! primitive** (`HostButton`) has no package, so it cannot be shown that way.
//! What it does have is a meaning: the recording kit turns it into a node of
//! the semantic tree. This crate renders each primitive that way and writes the
//! result as a small text file, which MosaicBook shows.
//!
//! ```text
//!   Primitive::ALL ──► stories ──► RecordingKit ──► SemanticTree
//!                                                     │
//!                        outline ◄────────────────────┤
//!                        reader transcript ◄──────────┤  mosaic-a11y-check
//!                        checker findings ◄───────────┘
//!                              │
//!                              ▼
//!                   roster.kroster, HostButton.kdump  (committed)
//! ```
//!
//! ## The format, version 1
//!
//! Lines of TAB-separated fields, pure ASCII. The first field says what the
//! line is:
//!
//! ```text
//! mosaic-kernel-dump  1
//! primitive  <tag>  <title>
//! story      <id>   <title>
//! case       <title>
//! input      <bytes>  <first characters of the input>
//! node       <depth> <role> <provenance|-> <name> <states|-> <actions|->
//! say        <line a screen reader would say>
//! finding    <problem>  <node line number, from 0, or ->
//! summary    <nodes>  <says>  <findings>
//! refused    <why the kit refused the input>
//! endcase
//! endstory
//! end
//! ```
//!
//! A case holds `node`, `say`, `finding` and `summary` lines, or one `refused`
//! line. `summary` lets a reader tell "no findings" from a cut file.
//!
//! The roster file is `mosaic-kernel-roster 1`, one `primitive <tag>` line per
//! primitive, and `end`.
//!
//! **Escaping.** Printable ASCII stands for itself, except `\`, written `\\`.
//! Every other character is `\u{hex}`. So a bidirectional override or a
//! newline can never reorder or split a line, in an editor or in a diff.
//!
//! **No paths.** Neither file holds a path to be opened. A tag is a letter
//! followed by letters and digits.
//!
//! **Nothing is pressed.** The kit is given a clock and a sink that both
//! refuse, so a dump cannot dispatch an event.
//!
//! This library is pure: it writes into a caller's [`fmt::Write`].

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::fmt::{self, Write};

use mosaic_a11y_check::{check, transcript, Problem};
use mosaic_kit::{
    authored_name, name_from_host, name_slot, Actor, Button, DispatchSink, EventName, Kit, Name,
    NoAgent, Origin, SinkRefused, TextError,
};
use mosaic_kit_fake::{ClockFault, KitError, Mounted, RecordClock, RecordingKit};
use mosaic_semantics::{
    Checked, Limits, NodeId, Primitive, Provenance, RiskClass, SemanticTree, States, NAME_MAX_BYTES,
};

/// The version in the first line of both files.
pub const DUMP_VERSION: u32 = 1;
/// Most bytes in one file.
pub const FILE_MAX_BYTES: usize = 256 * 1024;
/// Most lines in one file.
pub const MAX_LINES: usize = 4096;
/// Most bytes in one line, the newline not counted.
pub const LINE_MAX_BYTES: usize = 8 * 1024;
/// Most bytes in one field before it is escaped.
pub const FIELD_MAX_BYTES: usize = 1280;
/// Most characters of an input that are copied into the dump.
pub const INPUT_SHOWN_CHARS: usize = 96;

/// Why a dump could not be written. It carries no text from a screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DumpError {
    /// One of the limits above would be passed.
    TooLarge,
    /// The recording kit refused.
    Kit(KitError),
    /// The writer failed.
    Write,
}

impl fmt::Display for DumpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DumpError::TooLarge => f.write_str("the dump passes a size limit"),
            DumpError::Kit(error) => write!(f, "{error}"),
            DumpError::Write => f.write_str("the writer failed"),
        }
    }
}

impl std::error::Error for DumpError {}

impl From<KitError> for DumpError {
    fn from(error: KitError) -> DumpError {
        DumpError::Kit(error)
    }
}

/// Escape one field. See the module documentation.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            _ => out.extend(c.escape_unicode()),
        }
    }
    out
}

/// A writer of lines that stops at the limits.
struct Lines<'a, W: Write> {
    out: &'a mut W,
    bytes: usize,
    lines: usize,
}

impl<'a, W: Write> Lines<'a, W> {
    fn new(out: &'a mut W) -> Lines<'a, W> {
        Lines {
            out,
            bytes: 0,
            lines: 0,
        }
    }

    /// One line: the keyword, then each field escaped.
    fn line(&mut self, keyword: &str, fields: &[&str]) -> Result<(), DumpError> {
        let mut line = String::from(keyword);
        for field in fields {
            if field.len() > FIELD_MAX_BYTES {
                return Err(DumpError::TooLarge);
            }
            line.push('\t');
            line.push_str(&escape(field));
        }
        self.bytes += line.len() + 1;
        self.lines += 1;
        if line.len() > LINE_MAX_BYTES || self.bytes > FILE_MAX_BYTES || self.lines > MAX_LINES {
            return Err(DumpError::TooLarge);
        }
        line.push('\n');
        self.out.write_str(&line).map_err(|_| DumpError::Write)
    }
}

// ---------------------------------------------------------------------------
// The stories
// ---------------------------------------------------------------------------

/// Where a case's name comes from.
#[derive(Clone, Copy)]
enum Input {
    /// The literal `Save`, checked while this crate is compiled.
    Authored,
    /// Run-time text, cleaned by `name_from_host` as a kit does.
    Host(&'static str, Origin),
    /// Run-time text made of `unit` repeated, cut to `bytes` bytes.
    Repeated(&'static str, usize, Origin),
}

impl Input {
    /// The raw text and what the kit makes of it.
    fn name(self) -> (String, Result<Name, TextError>) {
        let raw = match self {
            Input::Authored => return ("Save".to_owned(), Ok(authored_name!("Save"))),
            Input::Host(text, _) => text.to_owned(),
            // `unit` is ASCII, so any cut is on a character boundary.
            Input::Repeated(unit, bytes, _) => unit.chars().cycle().take(bytes).collect(),
        };
        let origin = match self {
            Input::Host(_, origin) | Input::Repeated(_, _, origin) => origin,
            Input::Authored => unreachable!("returned above"),
        };
        let name = name_from_host(name_slot!("label"), &raw, origin);
        (raw, name)
    }
}

struct Case {
    title: &'static str,
    input: Input,
    disabled: bool,
}

struct Story {
    id: &'static str,
    title: &'static str,
    cases: &'static [Case],
}

const fn case(title: &'static str, input: Input) -> Case {
    Case {
        title,
        input,
        disabled: false,
    }
}

const fn hostile(title: &'static str, text: &'static str) -> Case {
    case(title, Input::Host(text, Origin::Remote))
}

const BUTTON_STORIES: &[Story] = &[
    Story {
        id: "enabled",
        title: "Enabled",
        cases: &[case("Authored name", Input::Authored)],
    },
    Story {
        id: "disabled",
        title: "Disabled",
        cases: &[Case {
            title: "Authored name",
            input: Input::Authored,
            disabled: true,
        }],
    },
    Story {
        id: "long-name",
        title: "Long name",
        cases: &[
            case(
                "A name at the cap",
                Input::Repeated("Save draft ", NAME_MAX_BYTES, Origin::User),
            ),
            case(
                "One byte over the cap",
                Input::Repeated("x", NAME_MAX_BYTES + 1, Origin::User),
            ),
        ],
    },
    Story {
        id: "hostile-name",
        title: "Hostile name",
        cases: &[
            hostile(
                "Markup and quotes",
                "<script>alert(\"x\")</script> & 'quoted'",
            ),
            hostile("Newline and tab", "Delete\n\teverything"),
            hostile("Looks like a path", "../../etc/passwd"),
            hostile("Right-to-left letters", "\u{5e9}\u{5de}\u{5d5}\u{5e8}"),
            hostile("Direction marks", "\u{200f}Save\u{200e}"),
            hostile("Right-to-left override", "Save \u{202e}txt.exe"),
            hostile("Right-to-left isolate", "Save \u{2067}draft\u{2069}"),
            hostile("Nothing visible", "\u{200b} \n"),
            case(
                "A very long string",
                Input::Repeated("<b>\"long\"</b> ", 100_000, Origin::Remote),
            ),
        ],
    },
];

/// The stories of a primitive. The `match` is exhaustive on purpose: a new
/// primitive does not compile until it has a title and stories here.
fn catalogue(primitive: Primitive) -> (&'static str, &'static [Story]) {
    match primitive {
        Primitive::HostButton => ("Button", BUTTON_STORIES),
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// A dump never presses anything, so the clock and the sink refuse.
struct NoClock;

impl RecordClock for NoClock {
    fn now_millis(&mut self) -> Result<u64, ClockFault> {
        Err(ClockFault)
    }
}

struct NoSink;

impl DispatchSink<NoAgent> for NoSink {
    fn dispatch(&mut self, _: &EventName, _: &Actor<NoAgent>) -> Result<(), SinkRefused> {
        Err(SinkRefused)
    }
}

fn provenance(p: Provenance) -> &'static str {
    match p {
        Provenance::Authored => "authored",
        Provenance::User => "user",
        Provenance::Remote => "remote",
    }
}

fn state_words(states: States) -> String {
    let checked = states.checked.map(|c| match c {
        Checked::On => "checked",
        Checked::Off => "not-checked",
        Checked::Mixed => "mixed",
    });
    let words = [
        states.disabled.then_some("disabled"),
        states
            .selected
            .map(|on| if on { "selected" } else { "not-selected" }),
        states
            .expanded
            .map(|on| if on { "expanded" } else { "collapsed" }),
        checked,
        states.busy.then_some("busy"),
        states.invalid.then_some("invalid"),
        states.read_only.then_some("read-only"),
        states.required.then_some("required"),
        states.hidden.then_some("hidden"),
        states.focused.then_some("focused"),
    ];
    join_or_dash(words.into_iter().flatten().map(str::to_owned))
}

fn join_or_dash(words: impl Iterator<Item = String>) -> String {
    let joined = words.collect::<Vec<_>>().join(",");
    if joined.is_empty() {
        "-".to_owned()
    } else {
        joined
    }
}

fn problem(p: Problem) -> &'static str {
    match p {
        Problem::Unnamed => "unnamed",
        Problem::RoleActionMismatch => "role-action-mismatch",
        Problem::NotInvokable => "not-invokable",
        Problem::NotFocusable => "not-focusable",
        Problem::MissingFromFocusOrder => "missing-from-focus-order",
        Problem::ExtraInFocusOrder => "extra-in-focus-order",
        Problem::RepeatedInFocusOrder => "repeated-in-focus-order",
        Problem::WrongFocusOrder => "wrong-focus-order",
        Problem::FocusOrderTooLong => "focus-order-too-long",
    }
}

/// How many steps `id` is below the root. Bounded by the tree's depth limit.
fn depth(tree: &SemanticTree, id: NodeId) -> usize {
    std::iter::successors(tree.parent(id).ok().flatten(), |&at| {
        tree.parent(at).ok().flatten()
    })
    .count()
}

/// The outline, the transcript and the findings of one mounted screen.
fn write_screen<W: Write>(
    lines: &mut Lines<'_, W>,
    tree: &SemanticTree,
    focus_order: &[NodeId],
) -> Result<(), DumpError> {
    let nodes = tree.preorder();
    for &id in &nodes {
        let node = tree.get(id).map_err(KitError::from)?;
        let name = tree.resolve_name(id).map_err(KitError::from)?;
        let actions = join_or_dash(node.actions().map(|(kind, risk)| {
            let risk = match risk {
                RiskClass::Safe => "safe",
                RiskClass::Mutating => "mutating",
                RiskClass::Irreversible => "irreversible",
            };
            format!("{}:{risk}", kind.as_str())
        }));
        lines.line(
            "node",
            &[
                &depth(tree, id).to_string(),
                node.role().as_str(),
                name.map_or("-", |n| provenance(n.provenance())),
                name.map_or("", |n| n.as_str()),
                &state_words(node.states()),
                &actions,
            ],
        )?;
    }
    let said = transcript(tree);
    for utterance in &said {
        lines.line("say", &[utterance.line()])?;
    }
    let findings = check(tree, focus_order);
    for finding in &findings {
        let at = finding
            .id
            .and_then(|id| nodes.iter().position(|&n| n == id))
            .map_or_else(|| "-".to_owned(), |i| i.to_string());
        lines.line("finding", &[problem(finding.problem), &at])?;
    }
    lines.line(
        "summary",
        &[
            &nodes.len().to_string(),
            &said.len().to_string(),
            &findings.len().to_string(),
        ],
    )
}

fn write_case<W: Write>(lines: &mut Lines<'_, W>, case: &Case) -> Result<(), DumpError> {
    lines.line("case", &[case.title])?;
    let (raw, name) = case.input.name();
    let shown: String = raw.chars().take(INPUT_SHOWN_CHARS).collect();
    lines.line("input", &[&raw.len().to_string(), &shown])?;
    match name {
        Err(refused) => lines.line("refused", &[&refused.to_string()])?,
        Ok(name) => {
            // A literal that is not a valid event name would be a bug here.
            let on_click = EventName::new("onClick").map_err(|_| DumpError::Write)?;
            let node = RecordingKit.button(Button {
                name,
                disabled: case.disabled,
                on_click,
            });
            let screen = Mounted::new(1, Limits::default(), [node], NoClock, NoSink)?;
            write_screen(lines, screen.tree(), &screen.focus_order())?;
        }
    }
    lines.line("endcase", &[])
}

/// Write the dump of one primitive.
pub fn write_primitive<W: Write>(primitive: Primitive, out: &mut W) -> Result<(), DumpError> {
    let (title, stories) = catalogue(primitive);
    let mut lines = Lines::new(out);
    lines.line("mosaic-kernel-dump", &[&DUMP_VERSION.to_string()])?;
    lines.line("primitive", &[primitive.semantics().tag, title])?;
    for story in stories {
        lines.line("story", &[story.id, story.title])?;
        for case in story.cases {
            write_case(&mut lines, case)?;
        }
        lines.line("endstory", &[])?;
    }
    lines.line("end", &[])
}

/// Write the roster: every primitive in `Primitive::ALL`.
pub fn write_roster<W: Write>(out: &mut W) -> Result<(), DumpError> {
    let mut lines = Lines::new(out);
    lines.line("mosaic-kernel-roster", &[&DUMP_VERSION.to_string()])?;
    for primitive in Primitive::ALL {
        lines.line("primitive", &[primitive.semantics().tag])?;
    }
    lines.line("end", &[])
}

/// The roster file's name.
pub const ROSTER_FILE: &str = "roster.kroster";

/// Every file a dump consists of, as `(file name, contents)`. The names come
/// from the roster, which is compiled in.
pub fn dump_files() -> Result<Vec<(String, String)>, DumpError> {
    let mut roster = String::new();
    write_roster(&mut roster)?;
    let mut files = vec![(ROSTER_FILE.to_owned(), roster)];
    for &primitive in Primitive::ALL {
        let mut dump = String::new();
        write_primitive(primitive, &mut dump)?;
        files.push((format!("{}.kdump", primitive.semantics().tag), dump));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaping_leaves_only_printable_ascii() {
        assert_eq!(escape("a b<>\""), "a b<>\"");
        assert_eq!(escape("a\\b"), "a\\\\b");
        assert_eq!(
            escape("\n\t\r\u{202e}é\u{1f600}\u{7f}"),
            "\\u{a}\\u{9}\\u{d}\\u{202e}\\u{e9}\\u{1f600}\\u{7f}"
        );
    }

    #[test]
    fn every_limit_refuses_instead_of_writing_past_it() {
        let mut out = String::new();
        let mut lines = Lines::new(&mut out);
        let long = "x".repeat(FIELD_MAX_BYTES + 1);
        assert_eq!(lines.line("say", &[&long]), Err(DumpError::TooLarge));
        // A field inside its cap whose escaped line is not.
        let escaped = "\u{1}".repeat(FIELD_MAX_BYTES);
        assert_eq!(
            lines.line("say", &[&escaped, &escaped]),
            Err(DumpError::TooLarge)
        );

        let mut out = String::new();
        let mut lines = Lines::new(&mut out);
        for _ in 0..MAX_LINES {
            lines.line("endcase", &[]).unwrap();
        }
        assert_eq!(lines.line("end", &[]), Err(DumpError::TooLarge));
        assert!(!out.ends_with("end\n"));

        let mut out = String::new();
        let mut lines = Lines::new(&mut out);
        let field = "x".repeat(FIELD_MAX_BYTES);
        let written = (0..MAX_LINES)
            .take_while(|_| lines.line("say", &[&field]).is_ok())
            .count();
        assert!(written < MAX_LINES);
        assert!(out.len() <= FILE_MAX_BYTES);
    }

    #[test]
    fn a_failing_writer_is_an_error() {
        struct Broken;
        impl Write for Broken {
            fn write_str(&mut self, _: &str) -> fmt::Result {
                Err(fmt::Error)
            }
        }
        assert_eq!(write_roster(&mut Broken), Err(DumpError::Write));
        assert_eq!(
            write_primitive(Primitive::HostButton, &mut Broken),
            Err(DumpError::Write)
        );
    }

    #[test]
    fn the_dump_never_reaches_the_sink() {
        assert!(NoSink
            .dispatch(&EventName::new("onClick").unwrap(), &Actor::Person)
            .is_err());
        assert!(NoClock.now_millis().is_err());
    }

    /// The checker is not decoration: a screen with a problem is written with
    /// its finding, and the finding points at the node line.
    #[test]
    fn a_problem_in_the_tree_is_written_as_a_finding() {
        let on_click = EventName::new("onClick").unwrap();
        let node = RecordingKit.button(Button {
            name: authored_name!("Save"),
            disabled: false,
            on_click,
        });
        let screen = Mounted::new(1, Limits::default(), [node], NoClock, NoSink).unwrap();
        let mut out = String::new();
        // An empty Tab order: the button is not reached.
        write_screen(&mut Lines::new(&mut out), screen.tree(), &[]).unwrap();
        assert!(
            out.contains("finding\tmissing-from-focus-order\t1\n"),
            "{out}"
        );
        assert!(out.ends_with("summary\t2\t1\t1\n"), "{out}");
    }
}

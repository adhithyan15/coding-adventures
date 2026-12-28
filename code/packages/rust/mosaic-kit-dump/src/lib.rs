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
//! node       <depth> <role> <provenance|-> <name> <states|-> <actions|-> [<level>]
//! say        <line a screen reader would say>
//! finding    <problem>  <node line number, from 0, or ->
//! summary    <nodes>  <says>  <findings>
//! refused    <why the kit refused the input>
//! endcase
//! endstory
//! end
//! ```
//!
//! `<level>` is written for a heading that has one, and is `1`, `2` or `3`.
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
    authored_name, authored_shown, name_from_host, name_slot, shown_from_host, Actor, Button,
    Children, Column, DispatchSink, EventName, Group, Heading, HeadingLevel, Kit, Name, NoAgent,
    Origin, Row, ShownText, SinkRefused, Text, CONTAINER_MAX_CHILDREN, NODE_MAX_LEVELS,
    SHOWN_TEXT_MAX_CHARS,
};
use mosaic_kit_fake::{ClockFault, KitError, Mounted, RecordClock, RecordedNode, RecordingKit};
use mosaic_semantics::{
    Checked, Limits, NodeId, Primitive, Provenance, RiskClass, SemanticTree, States,
    NAME_MAX_BYTES, SHOWN_TEXT_MAX_BYTES,
};

/// The version in the first line of both files.
pub const DUMP_VERSION: u32 = 1;
/// Most bytes in one file.
pub const FILE_MAX_BYTES: usize = 256 * 1024;
/// Most lines in one file.
pub const MAX_LINES: usize = 4096;
/// Most bytes in one line, the newline not counted.
pub const LINE_MAX_BYTES: usize = 64 * 1024;
/// Most bytes in one field before it is escaped.
pub const FIELD_MAX_BYTES: usize = SHOWN_TEXT_MAX_BYTES + mosaic_a11y_check::MAX_SUFFIX_BYTES;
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

/// Where a case's name or content comes from.
#[derive(Clone, Copy)]
enum Input {
    /// A literal, checked while this crate is compiled: `Save` for a button,
    /// the case's own literal for text.
    Authored,
    /// Run-time text, cleaned by the kit.
    Host(&'static str, Origin),
    /// Run-time text made of `unit` repeated, cut to `chars` characters.
    Repeated(&'static str, usize, Origin),
}

impl Input {
    /// The raw text and who wrote it. `None` for a literal.
    fn raw(self) -> Option<(String, Origin)> {
        match self {
            Input::Authored => None,
            Input::Host(text, origin) => Some((text.to_owned(), origin)),
            Input::Repeated(unit, chars, origin) => {
                Some((unit.chars().cycle().take(chars).collect(), origin))
            }
        }
    }
}

/// What a case mounts.
#[derive(Clone, Copy)]
enum Shows {
    Button {
        disabled: bool,
    },
    Text,
    /// A heading at this number, which need not be a level.
    Heading(u8),
    /// Authored headings at these numbers, in reading order.
    Outline(&'static [u8]),
    /// A tree of containers. The text says its shape, for the `input` line.
    Tree(&'static str, Item),
    /// A group named by the case's input, holding one text.
    NamedGroup,
    /// Columns and rows, in turn, around one text: this many levels in all.
    Nested(u32),
    /// A column of this many texts.
    Wide(usize),
}

/// An authored text item. A closure that captures nothing is a constant.
macro_rules! words {
    ($literal:literal) => {
        Item::Text(|| authored_shown!($literal))
    };
}

/// What a container case is made of.
#[derive(Clone, Copy)]
enum Item {
    /// The developer's words, made by a function as a name is.
    Text(fn() -> ShownText),
    Button,
    Column(&'static [Item]),
    Row(&'static [Item]),
    /// The name is made by a function because a `Name` is not a constant.
    Group(Option<fn() -> Name>, &'static [Item]),
}

fn delivery() -> Name {
    authored_name!("Delivery address")
}

fn payment() -> Name {
    authored_name!("Payment")
}

fn card() -> Name {
    authored_name!("Card")
}

struct Case {
    title: &'static str,
    input: Input,
    shows: Shows,
}

struct Story {
    id: &'static str,
    title: &'static str,
    cases: &'static [Case],
}

const fn button(title: &'static str, input: Input) -> Case {
    Case {
        title,
        input,
        shows: Shows::Button { disabled: false },
    }
}

const fn hostile(title: &'static str, text: &'static str) -> Case {
    button(title, Input::Host(text, Origin::Remote))
}

const fn text(title: &'static str, input: Input) -> Case {
    Case {
        title,
        input,
        shows: Shows::Text,
    }
}

const fn hostile_text(title: &'static str, raw: &'static str) -> Case {
    text(title, Input::Host(raw, Origin::Remote))
}

const fn heading(title: &'static str, level: u8, input: Input) -> Case {
    Case {
        title,
        input,
        shows: Shows::Heading(level),
    }
}

const fn outline(title: &'static str, levels: &'static [u8]) -> Case {
    Case {
        title,
        input: Input::Authored,
        shows: Shows::Outline(levels),
    }
}

const BUTTON_STORIES: &[Story] = &[
    Story {
        id: "enabled",
        title: "Enabled",
        cases: &[button("Authored name", Input::Authored)],
    },
    Story {
        id: "disabled",
        title: "Disabled",
        cases: &[Case {
            title: "Authored name",
            input: Input::Authored,
            shows: Shows::Button { disabled: true },
        }],
    },
    Story {
        id: "long-name",
        title: "Long name",
        cases: &[
            button(
                "A name at the cap",
                Input::Repeated("Save draft ", NAME_MAX_BYTES, Origin::User),
            ),
            button(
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
            button(
                "A very long string",
                Input::Repeated("<b>\"long\"</b> ", 100_000, Origin::Remote),
            ),
        ],
    },
];

const TEXT_STORIES: &[Story] = &[
    Story {
        id: "plain",
        title: "Plain",
        cases: &[
            text("Static text", Input::Authored),
            text(
                "Bound to what the user typed",
                Input::Host("CODE39-123", Origin::User),
            ),
            text(
                "Bound to what the network sent",
                Input::Host("Ready to encode", Origin::Remote),
            ),
        ],
    },
    Story {
        id: "empty",
        title: "Empty",
        cases: &[
            text("Nothing", Input::Host("", Origin::User)),
            text("Only white space", Input::Host(" \n\t ", Origin::User)),
        ],
    },
    Story {
        id: "long",
        title: "4,096 characters",
        cases: &[
            text(
                "At the cap",
                Input::Repeated("Encode me. ", SHOWN_TEXT_MAX_CHARS, Origin::User),
            ),
            text(
                "One character over the cap",
                Input::Repeated("x", SHOWN_TEXT_MAX_CHARS + 1, Origin::User),
            ),
            text(
                "A very long string",
                Input::Repeated("<b>\"long\"</b> ", 100_000, Origin::Remote),
            ),
        ],
    },
    Story {
        id: "right-to-left",
        title: "Right to left",
        cases: &[
            hostile_text(
                "Hebrew",
                "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}",
            ),
            hostile_text(
                "Arabic with digits",
                "\u{645}\u{631}\u{62d}\u{628}\u{627} 39",
            ),
        ],
    },
    Story {
        id: "hostile-marks",
        title: "Hostile marks",
        cases: &[
            hostile_text("Bidirectional override", "Save \u{202e}txt.exe"),
            hostile_text("Zero-width space", "pay\u{200b}pal"),
            hostile_text("Zero-width non-joiner and joiner", "a\u{200c}b\u{200d}c"),
            hostile_text(
                "Stacked combining marks",
                "e\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}",
            ),
            hostile_text("Newline", "Delete\neverything"),
            hostile_text("Script markup", "<script>alert(\"x\")</script>"),
        ],
    },
];

const HEADING_STORIES: &[Story] = &[
    Story {
        id: "levels",
        title: "Levels 1 to 3",
        cases: &[
            heading("Level 1", 1, Input::Authored),
            heading("Level 2", 2, Input::Authored),
            heading("Level 3", 3, Input::Authored),
            heading("Level 0 is refused", 0, Input::Authored),
            heading("Level 4 is refused", 4, Input::Authored),
        ],
    },
    Story {
        id: "outline",
        title: "Outline",
        cases: &[
            outline("In order", &[1, 2, 3, 2, 1]),
            outline("A skipped level", &[1, 3]),
        ],
    },
    Story {
        id: "empty",
        title: "Empty",
        cases: &[heading("Nothing", 1, Input::Host("", Origin::User))],
    },
    Story {
        id: "long",
        title: "4,096 characters",
        cases: &[heading(
            "At the cap",
            3,
            Input::Repeated("Encode me. ", SHOWN_TEXT_MAX_CHARS, Origin::User),
        )],
    },
    Story {
        id: "hostile",
        title: "Hostile",
        cases: &[
            heading(
                "Right-to-left letters",
                2,
                Input::Host("\u{5e9}\u{5de}\u{5d5}\u{5e8}", Origin::Remote),
            ),
            heading(
                "Bidirectional override",
                2,
                Input::Host("Total \u{202e}00.1$", Origin::Remote),
            ),
            heading(
                "Newline and markup",
                2,
                Input::Host("Total\n<script>", Origin::Remote),
            ),
        ],
    },
];

const fn tree(title: &'static str, shape: &'static str, root: Item) -> Case {
    Case {
        title,
        input: Input::Authored,
        shows: Shows::Tree(shape, root),
    }
}

const fn named_group(title: &'static str, input: Input) -> Case {
    Case {
        title,
        input,
        shows: Shows::NamedGroup,
    }
}

const fn built(title: &'static str, shows: Shows) -> Case {
    Case {
        title,
        input: Input::Authored,
        shows,
    }
}

const COLUMN_STORIES: &[Story] = &[
    Story {
        id: "text",
        title: "A column of text",
        cases: &[tree(
            "Read top to bottom",
            "text, text, text",
            Item::Column(&[
                words!("First line"),
                words!("Second line"),
                words!("Third line"),
            ]),
        )],
    },
    Story {
        id: "children",
        title: "One child and 100",
        cases: &[
            built("One child", Shows::Wide(1)),
            built("100 children", Shows::Wide(100)),
        ],
    },
    Story {
        id: "empty",
        title: "Empty",
        cases: &[
            tree("Nothing in it", "no children", Item::Column(&[])),
            tree(
                "An empty one inside a full one",
                "text, column",
                Item::Column(&[words!("Above"), Item::Column(&[])]),
            ),
        ],
    },
    Story {
        id: "deep",
        title: "Deep nest",
        cases: &[
            built("63 levels, the cap", Shows::Nested(NODE_MAX_LEVELS)),
            built(
                "64 levels, one over the cap",
                Shows::Nested(NODE_MAX_LEVELS + 1),
            ),
        ],
    },
    Story {
        id: "wide",
        title: "Too many children",
        cases: &[built(
            "1,025 children, one over the cap",
            Shows::Wide(CONTAINER_MAX_CHILDREN + 1),
        )],
    },
];

const ROW_STORIES: &[Story] = &[
    Story {
        id: "mixed",
        title: "Text and a button",
        cases: &[tree(
            "Read start to end",
            "text, button, text",
            Item::Row(&[words!("Total"), Item::Button, words!("EUR")]),
        )],
    },
    Story {
        id: "empty",
        title: "Empty",
        cases: &[tree("Nothing in it", "no children", Item::Row(&[]))],
    },
];

const GROUP_STORIES: &[Story] = &[
    Story {
        id: "named",
        title: "Named",
        cases: &[
            named_group("Authored name", Input::Authored),
            named_group(
                "Named by what the user typed",
                Input::Host("Invoice 39", Origin::User),
            ),
        ],
    },
    Story {
        id: "unnamed",
        title: "Unnamed",
        cases: &[tree(
            "Structure only",
            "text, text",
            Item::Group(None, &[words!("Street"), words!("City")]),
        )],
    },
    Story {
        id: "nested",
        title: "Nested",
        cases: &[tree(
            "A group in a group",
            "text, group of row",
            Item::Group(
                Some(payment),
                &[
                    words!("Choose how to pay"),
                    Item::Group(Some(card), &[Item::Row(&[words!("Visa"), Item::Button])]),
                ],
            ),
        )],
    },
    Story {
        id: "empty",
        title: "Empty",
        cases: &[tree(
            "A name and nothing in it",
            "no children",
            Item::Group(Some(delivery), &[]),
        )],
    },
    Story {
        id: "hostile-name",
        title: "Hostile name",
        cases: &[
            named_group(
                "Markup",
                Input::Host("<script>alert(\"x\")</script>", Origin::Remote),
            ),
            named_group(
                "Right-to-left override",
                Input::Host("Pay \u{202e}txt.exe", Origin::Remote),
            ),
            named_group(
                "Nothing visible",
                Input::Host("\u{200b} \n", Origin::Remote),
            ),
        ],
    },
];

/// The stories of a primitive. The `match` is exhaustive on purpose: a new
/// primitive does not compile until it has a title and stories here.
fn catalogue(primitive: Primitive) -> (&'static str, &'static [Story]) {
    match primitive {
        Primitive::HostButton => ("Button", BUTTON_STORIES),
        Primitive::Text => ("Text", TEXT_STORIES),
        Primitive::Heading => ("Heading", HEADING_STORIES),
        Primitive::Column => ("Column", COLUMN_STORIES),
        Primitive::Row => ("Row", ROW_STORIES),
        Primitive::Group => ("Group", GROUP_STORIES),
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
        Problem::EmptyText => "empty-text",
        Problem::EmptyHeading => "empty-heading",
        Problem::NoHeadingLevel => "no-heading-level",
        Problem::SkippedHeadingLevel => "skipped-heading-level",
        Problem::EmptyContainer => "empty-container",
        Problem::EmptyGroupName => "empty-group-name",
        Problem::TooDeeplyNested => "too-deeply-nested",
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
        let depth = depth(tree, id).to_string();
        let states = state_words(node.states());
        let level = node.level().map(|level| level.number().to_string());
        let mut fields = vec![
            depth.as_str(),
            node.role().as_str(),
            name.map_or("-", |n| provenance(n.provenance())),
            name.map_or("", |n| n.as_str()),
            &states,
            &actions,
        ];
        fields.extend(level.as_deref());
        lines.line("node", &fields)?;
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

/// The children of a container, as the kit takes them.
fn children(
    nodes: impl IntoIterator<Item = RecordedNode>,
) -> Result<Children<RecordedNode>, String> {
    Children::new(nodes).map_err(|refused| refused.to_string())
}

fn click() -> Result<EventName, String> {
    EventName::new("onClick").map_err(|refused| refused.to_string())
}

/// One item of a container case. The recursion is over constants compiled in
/// here, a few levels deep.
fn item(item_: Item) -> Result<RecordedNode, String> {
    let all = |items: &[Item]| {
        let built: Result<Vec<_>, String> = items.iter().map(|&i| item(i)).collect();
        children(built?)
    };
    Ok(match item_ {
        Item::Text(content) => RecordingKit.text(Text { content: content() }),
        Item::Button => RecordingKit.button(Button {
            name: authored_name!("Save"),
            disabled: false,
            on_click: click()?,
        }),
        Item::Column(items) => RecordingKit.column(Column {
            children: all(items)?,
        }),
        Item::Row(items) => RecordingKit.row(Row {
            children: all(items)?,
        }),
        Item::Group(name, items) => RecordingKit.group(Group {
            name: name.map(|name| name()),
            children: all(items)?,
        }),
    })
}

/// A text inside columns and rows in turn, `levels` levels in all.
fn nested(levels: u32) -> Result<RecordedNode, String> {
    let mut node = item(words!("The innermost text"))?;
    for level in 1..levels {
        let children = children([node])?;
        node = if level % 2 == 0 {
            RecordingKit.row(Row { children })
        } else {
            RecordingKit.column(Column { children })
        };
    }
    Ok(node)
}

/// What the kit makes of a case: the nodes to mount, or why it refused.
fn build(case: &Case) -> Result<Result<Vec<RecordedNode>, String>, DumpError> {
    let raw = case.input.raw();
    let shown = |authored| match &raw {
        None => Ok(authored),
        Some((text, origin)) => shown_from_host(name_slot!("content"), text, *origin),
    };
    let level = |number| HeadingLevel::new(number);
    Ok(match case.shows {
        Shows::Button { disabled } => {
            let name = match &raw {
                None => Ok(authored_name!("Save")),
                Some((text, origin)) => name_from_host(name_slot!("label"), text, *origin),
            };
            // A literal that is not a valid event name would be a bug here.
            let on_click = EventName::new("onClick").map_err(|_| DumpError::Write)?;
            name.map(|name| {
                vec![RecordingKit.button(Button {
                    name,
                    disabled,
                    on_click,
                })]
            })
            .map_err(|refused| refused.to_string())
        }
        Shows::Text => shown(authored_shown!("Code 39 turns text into bars."))
            .map(|content| vec![RecordingKit.text(Text { content })])
            .map_err(|refused| refused.to_string()),
        Shows::Heading(number) => match level(number) {
            Err(refused) => Err(refused.to_string()),
            Ok(level) => shown(authored_shown!("Code 39 Visualizer"))
                .map(|content| vec![RecordingKit.heading(Heading { content, level })])
                .map_err(|refused| refused.to_string()),
        },
        Shows::Tree(_, root) => item(root).map(|node| vec![node]),
        Shows::Nested(levels) => nested(levels).map(|node| vec![node]),
        Shows::Wide(count) => item(words!("x"))
            .and_then(|text| children(std::iter::repeat_n(text, count)))
            .map(|children| vec![RecordingKit.column(Column { children })]),
        Shows::NamedGroup => {
            let name = match &raw {
                None => Ok(delivery()),
                Some((text, origin)) => name_from_host(name_slot!("name"), text, *origin),
            };
            name.map_err(|refused| refused.to_string())
                .and_then(|name| {
                    let children = children([item(words!("Street"))?])?;
                    Ok(vec![RecordingKit.group(Group {
                        name: Some(name),
                        children,
                    })])
                })
        }
        Shows::Outline(numbers) => numbers
            .iter()
            .map(|&number| {
                Ok(RecordingKit.heading(Heading {
                    content: authored_shown!("Section"),
                    level: level(number).map_err(|refused| refused.to_string())?,
                }))
            })
            .collect(),
    })
}

/// The text a literal case shows, for the `input` line.
fn literal(shows: Shows) -> &'static str {
    match shows {
        Shows::Button { .. } => "Save",
        Shows::Text => "Code 39 turns text into bars.",
        Shows::Heading(_) => "Code 39 Visualizer",
        Shows::Outline(_) => "Section",
        Shows::Tree(shape, _) => shape,
        Shows::NamedGroup => "Delivery address",
        Shows::Nested(_) => "columns and rows around one text",
        Shows::Wide(_) => "text, repeated",
    }
}

fn write_case<W: Write>(lines: &mut Lines<'_, W>, case: &Case) -> Result<(), DumpError> {
    lines.line("case", &[case.title])?;
    let raw = case
        .input
        .raw()
        .map_or_else(|| literal(case.shows).to_owned(), |(text, _)| text);
    let shown: String = raw.chars().take(INPUT_SHOWN_CHARS).collect();
    lines.line("input", &[&raw.len().to_string(), &shown])?;
    match build(case)? {
        Err(refused) => lines.line("refused", &[&refused])?,
        Ok(nodes) => {
            let screen = Mounted::new(1, Limits::default(), nodes, NoClock, NoSink)?;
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

    /// The widest text a kit can show still fits a field and a line, so a
    /// story may hold any accepted content.
    #[test]
    fn the_widest_shown_text_is_writable() {
        let widest = "\u{10400}".repeat(SHOWN_TEXT_MAX_CHARS);
        let content = shown_from_host(name_slot!("content"), &widest, Origin::User).unwrap();
        let node = RecordingKit.heading(Heading {
            content,
            level: HeadingLevel::Three,
        });
        let screen = Mounted::new(1, Limits::default(), [node], NoClock, NoSink).unwrap();
        let mut out = String::new();
        write_screen(&mut Lines::new(&mut out), screen.tree(), &[]).unwrap();
        assert!(out.ends_with("summary\t2\t1\t0\n"));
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

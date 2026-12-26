//! The closed roster of node tags and prop names (UI29 §2.5, #23294).
//!
//! # Why it exists
//!
//! The grammar takes any NAME as a node tag and any NAME as a prop name, and
//! the emitters look props up *by name*. So a typo was never an error:
//!
//! ```text
//! Text ( contnet: title )   no emitter asks for `contnet` → the text is empty
//! Txet ( content: title )   an emitter imports a component called `Txet`
//! ```
//!
//! The first silently drops a value and the second fails late, or never. The
//! roster closes both: a name is either listed here (or in one of the shared
//! groups below), or belongs to a component's own interface, or is refused
//! with the nearest listed name.
//!
//! The table is quoted in UI29 §2.5, and `tests/roster_spec.rs` fails when the
//! two differ. **A row lists what at least one emitter reads**, with one
//! exception: `HostSwitch`'s props are registered ahead of its lowering
//! (UI38). Adding a prop means adding its lowering first; listing one early
//! would bring the silent drop back. "At least one" is all that is promised:
//! a backend may still ignore a listed prop.
//!
//! # Component call sites
//!
//! `pkg::P::C` props name `C`'s slots and emits, which only the package
//! resolver can read (`UnknownSlotBinding`), so this walk leaves them alone.

use std::collections::{HashMap, HashSet};

use crate::{did_you_mean, echo, CompileError, ErrorKind, LayoutDef, LayoutNode};
use crate::{LayoutPropValue, MAX_UNBOUND_REPORTS};

/// Every kernel tag, with the props only it (and its group) takes.
///
/// The kernel (UI29 §2.1, extended by UI29-1 … UI29-6, UI31, UI35, UI38,
/// UI39, UI40) is frozen: a new primitive needs a spec and a lowering on every
/// backend. Each `Host*` lowers to the platform's own widget, because
/// composition cannot supply native roles, keyboard behaviour or drag systems.
/// `For`, `If` and `Else` are control flow. The legacy `Grid` built-in was
/// removed (U29-X1); it is a userland component now.
pub const NODE_ROSTER: &[(&str, &[&str])] = &[
    (
        "Box",
        &[
            "onClick",
            "onTap",
            "a11y-hidden",
            "a11y-role",
            "table-cell-role",
        ],
    ),
    ("Row", &["onClick", "onTap", "a11y-hidden", "a11y-role"]),
    ("Column", &["onClick", "onTap", "a11y-hidden", "a11y-role"]),
    ("Stack", &["onClick", "onTap", "a11y-hidden", "a11y-role"]),
    ("Spacer", &["onClick", "onTap", "a11y-hidden", "a11y-role"]),
    ("Divider", &["onClick", "onTap", "a11y-hidden", "a11y-role"]),
    ("Scroll", &["onClick", "onTap", "a11y-hidden", "a11y-role"]),
    (
        "Text",
        &[
            "content",
            "font-size",
            "a11y-label",
            "a11y-hidden",
            "a11y-role",
            "table-cell-role",
            "onClick",
            "onTap",
        ],
    ),
    (
        "Image",
        &["source", "onClick", "onTap", "a11y-hidden", "a11y-role"],
    ),
    (
        "Icon",
        &[
            "glyph",
            "source",
            "name",
            "aria-label",
            "content-description",
            "onClick",
            "onTap",
            "a11y-hidden",
            "a11y-role",
        ],
    ),
    ("Path", &["kind", "cx", "cy", "r", "x1", "y1", "x2", "y2"]),
    ("For", &["each", "as", "index"]),
    ("If", &["when"]),
    ("Else", &[]),
    (
        "HostInput",
        &[
            "value",
            "placeholder",
            "disabled",
            "read-only",
            "auto-focus",
            "multiline",
            "max-length",
            "a11y-label",
            "font-size",
            "onChange",
            "onCommit",
            "onCancel",
            "onFocus",
        ],
    ),
    (
        "Input",
        &[
            "value",
            "placeholder",
            "disabled",
            "read-only",
            "auto-focus",
            "multiline",
            "max-length",
            "a11y-label",
            "font-size",
            "onChange",
            "onCommit",
            "onCancel",
            "onFocus",
        ],
    ),
    (
        "HostButton",
        &[
            "label",
            "a11y-label",
            "disabled",
            "selected",
            "font-size",
            "onClick",
            "onTap",
        ],
    ),
    (
        "HostTable",
        &[
            "a11y-label",
            "dir",
            "focusable",
            "font-size",
            "selected-row",
            "selected-col",
            "total-rows",
            "viewport-offset",
            "onViewportRows",
            "onViewportShift",
        ],
    ),
    ("HostTableColGroup", &[]),
    ("HostTableHead", &[]),
    ("HostTableBody", &[]),
    ("HostTableFoot", &[]),
    ("Col", &[]),
    (
        "HostScroll",
        &["axis", "onClick", "onTap", "a11y-hidden", "a11y-role"],
    ),
    (
        "HostDialog",
        &[
            "open",
            "modal",
            "title",
            "dismiss-on-backdrop",
            "onOpen",
            "onClose",
        ],
    ),
    ("HostSurface", &["content"]),
    (
        "HostCheckbox",
        &["checked", "disabled", "indeterminate", "label", "onToggle"],
    ),
    (
        "HostRadio",
        &["checked", "disabled", "group", "label", "value", "onSelect"],
    ),
    (
        "HostLink",
        &["href", "label", "external", "target", "onActivate"],
    ),
    ("HostTooltip", &["text"]),
    (
        "HostNumberInput",
        &[
            "value",
            "placeholder",
            "disabled",
            "min",
            "max",
            "step",
            "onChange",
        ],
    ),
    (
        "HostSlider",
        &[
            "value",
            "min",
            "max",
            "step",
            "disabled",
            "a11y-label",
            "onChange",
            "onCommit",
        ],
    ),
    ("HostSwitch", &["label", "checked", "disabled", "onToggle"]),
    (
        "HostDraggable",
        &[
            "drag-key",
            "drag-kind",
            "drag-label",
            "drag-disabled",
            "disabled",
            "onDragStart",
            "onDragEnd",
        ],
    ),
    (
        "HostDropTarget",
        &[
            "drop-key",
            "accepts",
            "drop-disabled",
            "disabled",
            "onDrop",
            "onDropHover",
            "onDragEnter",
            "onDragLeave",
        ],
    ),
    (
        "HostNavigationSplit",
        &["pane-title", "pane-width", "collapse"],
    ),
    ("HostProgressRing", &["value", "a11y-label"]),
];

/// UI36 data-driven sizes and `background`: accepted on every node but the
/// control-flow ones.
const BOUND_STYLE_PROPS: &[&str] = &[
    "width",
    "height",
    "min-width",
    "max-width",
    "min-height",
    "max-height",
    "background",
];

/// UI28-1 state predicates: `state-when-selected: ( … )`. The suffix names a
/// state block of the part's `.msl`.
const STATE_PREFIX: &str = "state-when-";

/// The nodes whose emit handler takes a payload from props named after the
/// emit's parameters (UI37).
const GENERIC_CONTAINERS: &[&str] = &[
    "Box",
    "Row",
    "Column",
    "Stack",
    "Text",
    "Image",
    "Spacer",
    "Divider",
    "Icon",
    "Scroll",
    "HostScroll",
];

/// The props whose emit's parameters a generic container may carry (UI37).
const PAYLOAD_EMIT_PROPS: &[&str] = &["onClick", "onTap"];

/// The control-flow tags, which take their own props and nothing shared.
pub(crate) const CONTROL_FLOW: &[&str] = &["For", "If", "Else"];

/// The props `tag` lists, or `None` if it is no kernel tag.
pub(crate) fn own_props(tag: &str) -> Option<&'static [&'static str]> {
    NODE_ROSTER
        .iter()
        .find(|(name, _)| *name == tag)
        .map(|(_, props)| *props)
}

/// Parameter names of each emit, from the interface descriptor.
pub(crate) type Payloads = HashMap<String, HashSet<String>>;

/// Refuse every tag and prop name of `def` that the roster does not list.
/// `siblings` are the components of the layout's own package; `payloads` is
/// `None` when there is no interface to read them from.
pub(crate) fn check_roster<'a>(
    def: &'a LayoutDef,
    package: Option<&'a EnclosingPackage<'a>>,
    interface: Option<Interface<'a>>,
    errors: &'a mut Vec<CompileError>,
) {
    let mut walk = RosterCheck {
        component: &def.component_name,
        package,
        interface,
        path: Vec::new(),
        reported: 0,
        omitted: Vec::new(),
        errors,
    };
    walk.visit(&def.root, None);
    // One summary per kind that was cut, so that a caller filtering by kind
    // still sees that its kind was cut.
    let component = echo(walk.component);
    for (kind, count) in walk.omitted {
        walk.errors.push(CompileError {
            kind,
            message: format!(
                "`{component}` layout: {count} more errors of this kind omitted (only the \
                 first {MAX_UNBOUND_REPORTS} are reported)"
            ),
        });
    }
}

/// The package a layout belongs to: its exports may be mounted by bare name.
pub struct EnclosingPackage<'a> {
    /// The manifest's package name, as `pkg::<name>::C` writes it.
    pub name: &'a str,
    pub exports: &'a HashSet<String>,
}

/// What the component's `.mil` declares, as far as this walk reads it.
pub(crate) struct Interface<'a> {
    pub slots: &'a HashSet<String>,
    pub emits: &'a HashSet<String>,
    pub payloads: &'a Payloads,
}

/// How many of a node's nearest ancestors a report names, itself included.
const PATH_SHOWN: usize = 4;

/// `Column[root] > Box#1`, or `… > ` and the last [`PATH_SHOWN`] steps: the
/// depth of a tree is the author's choice, the size of a report is not.
fn shortened(path: &[String]) -> String {
    let skipped = path.len().saturating_sub(PATH_SHOWN);
    let kept = path[skipped..].join(" > ");
    if skipped == 0 {
        kept
    } else {
        format!("… > {kept}")
    }
}

/// The prop an author most likely meant by one that names another framework's
/// spelling, so that the message says what to write.
fn replacement(tag: &str, prop: &str) -> Option<&'static str> {
    match (tag, prop) {
        ("Text", "slot") => Some("content"),
        ("Image", "slot" | "src") => Some("source"),
        _ => None,
    }
}

struct RosterCheck<'a> {
    component: &'a str,
    package: Option<&'a EnclosingPackage<'a>>,
    interface: Option<Interface<'a>>,
    path: Vec<String>,
    reported: usize,
    /// How many reports of each kind the cap cut.
    omitted: Vec<(ErrorKind, usize)>,
    errors: &'a mut Vec<CompileError>,
}

impl RosterCheck<'_> {
    fn visit(&mut self, node: &LayoutNode, position: Option<usize>) {
        let tag = echo(&node.tag);
        self.path.push(match (&node.part_name, position) {
            (Some(part), _) => format!("{tag}[{}]", echo(part)),
            (None, Some(index)) => format!("{tag}#{}", index + 1),
            (None, None) => tag,
        });

        self.references(node);

        // A `slot:` child mount and a `pkg::` call site are checked
        // elsewhere (the validator and the resolver).
        if !node.is_child_slot_mount() && !node.tag.starts_with("pkg::") {
            match own_props(&node.tag) {
                // A kernel name that the package also exports could mean
                // either, so neither is chosen. A component cannot mount
                // itself, so its own name is not ambiguous in its layout.
                Some(_) if node.tag != self.component && self.exported(&node.tag) => {
                    self.ambiguous(&node.tag);
                }
                Some(own) if CONTROL_FLOW.contains(&node.tag.as_str()) => {
                    self.control_flow(node, own);
                }
                Some(own) => self.props(node, own),
                // A sibling's props are its slots: the resolver's business.
                None if self.exported(&node.tag) => {}
                None => self.unknown_tag(&node.tag),
            }
        }

        for (index, child) in node.children.iter().enumerate() {
            self.visit(child, Some(index));
        }
        self.path.pop();
    }

    fn exported(&self, tag: &str) -> bool {
        self.package.is_some_and(|p| p.exports.contains(tag))
    }

    fn ambiguous(&mut self, tag: &str) {
        self.report(ErrorKind::InvalidPrimitiveUsage, |check| {
            let package = echo(check.package.map_or("", |p| p.name));
            let tag = echo(tag);
            format!(
                "`{}` layout: `{tag}` at {} is both a kernel primitive and this package's \
                 component; write `pkg::{package}::{tag}` for the component",
                echo(check.component),
                shortened(&check.path),
            )
        });
    }

    /// Every `slot:` and `emit:` value names something the `.mil` declares.
    fn references(&mut self, node: &LayoutNode) {
        for prop in &node.props {
            let (kind, what, name) = match (&prop.value, &self.interface) {
                (LayoutPropValue::SlotRef(name), Some(i)) if !i.slots.contains(name) => {
                    (ErrorKind::UnknownSlot, "slot", name)
                }
                (LayoutPropValue::EmitRef(name), Some(i)) if !i.emits.contains(name) => {
                    (ErrorKind::UnknownEmit, "emit", name)
                }
                _ => continue,
            };
            self.report(kind, |_| {
                format!(
                    "Unknown {what} '{}' referenced in layout — not declared in .mil",
                    echo(name)
                )
            });
        }
    }

    /// `For` and `If` take their own props and nothing else. (`Else` takes
    /// none, which the validator reports with their count.)
    fn control_flow(&mut self, node: &LayoutNode, own: &[&str]) {
        if node.tag == "Else" {
            return;
        }
        for prop in &node.props {
            let name = prop.name.as_str();
            if own.contains(&name) {
                continue;
            }
            self.report(ErrorKind::InvalidPrimitiveUsage, |_| {
                let listed: Vec<String> = own.iter().map(|p| format!("`{p}:`")).collect();
                format!(
                    "`{}` does not accept prop `{}`; allowed props are {} only{}",
                    echo(&node.tag),
                    echo(name),
                    listed.join(", "),
                    did_you_mean(name, own.iter().copied()),
                )
            });
        }
    }

    fn props(&mut self, node: &LayoutNode, own: &[&str]) {
        // The emits whose parameters this node may carry as props (UI37): the
        // first `onClick` and the first `onTap` of a generic container, which
        // are the ones an emitter reads. At most two, so each prop costs at
        // most two set lookups however large the layout and interface are.
        let emits: Vec<&str> = if GENERIC_CONTAINERS.contains(&node.tag.as_str()) {
            PAYLOAD_EMIT_PROPS
                .iter()
                .filter_map(|wanted| {
                    let first = node.props.iter().find(|p| p.name == *wanted)?;
                    match &first.value {
                        LayoutPropValue::EmitRef(emit) => Some(emit.as_str()),
                        _ => None,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let params: Vec<&HashSet<String>> = self
            .interface
            .as_ref()
            .map(|i| emits.iter().filter_map(|e| i.payloads.get(*e)).collect())
            .unwrap_or_default();
        // An emit but no interface: the parameter names are unknown, so any
        // value prop may be one of them.
        let unknown_payload = !emits.is_empty() && self.interface.is_none();

        for prop in &node.props {
            let name = prop.name.as_str();
            let state = name
                .strip_prefix(STATE_PREFIX)
                .filter(|state| !state.is_empty());
            if let Some(state) = state {
                if node.part_name.is_none() {
                    self.report(ErrorKind::InvalidPrimitiveUsage, |check| {
                        format!(
                            "`{}` layout: `{}` at {} needs a part name, `{} [ name ]`: a state \
                             is styled by `part name {{ state {} {{ … }} }}`",
                            echo(check.component),
                            echo(name),
                            shortened(&check.path),
                            echo(&node.tag),
                            echo(state),
                        )
                    });
                }
                continue;
            }
            // A parameter is a value: an `emit:` under its name is not one.
            let payload = !matches!(prop.value, LayoutPropValue::EmitRef(_))
                && (unknown_payload || params.iter().any(|p| p.contains(name)));
            if own.contains(&name) || BOUND_STYLE_PROPS.contains(&name) || payload {
                continue;
            }
            self.report(ErrorKind::UnknownProp, |check| {
                let mut hint = match replacement(&node.tag, name) {
                    Some(right) => format!("; write `{right}:`"),
                    None => {
                        let payload = params.iter().flat_map(|p| p.iter()).map(String::as_str);
                        let candidates = own
                            .iter()
                            .chain(BOUND_STYLE_PROPS)
                            .copied()
                            .chain(payload);
                        did_you_mean(name, candidates)
                    }
                };
                if hint.is_empty() {
                    let listed: Vec<String> = own.iter().map(|p| format!("`{p}`")).collect();
                    hint = if listed.is_empty() {
                        format!("; `{}` has no props of its own", echo(&node.tag))
                    } else {
                        format!("; `{}` takes {}", echo(&node.tag), listed.join(", "))
                    };
                }
                let (tag, name) = (echo(&node.tag), echo(name));
                format!(
                    "`{}` layout: `{tag}` has no prop `{name}` in `{tag} ( {name}: … )` at {}{hint}",
                    echo(check.component),
                    shortened(&check.path),
                )
            });
        }
    }

    fn unknown_tag(&mut self, tag: &str) {
        self.report(ErrorKind::UnknownPrimitive, |check| {
            let candidates = NODE_ROSTER.iter().map(|(name, _)| *name).chain(
                check
                    .package
                    .into_iter()
                    .flat_map(|p| p.exports.iter().map(String::as_str)),
            );
            format!(
                "`{}` layout: unknown node `{}` at {} — no kernel primitive or component of \
                 this package has that name (another package's component is written \
                 `pkg::name::Component`){}",
                echo(check.component),
                echo(tag),
                shortened(&check.path),
                did_you_mean(tag, candidates),
            )
        });
    }

    /// Push one finding, or only count it once the cap is reached.
    fn report(&mut self, kind: ErrorKind, message: impl FnOnce(&Self) -> String) {
        if self.reported >= MAX_UNBOUND_REPORTS {
            match self.omitted.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, count)) => *count += 1,
                None => self.omitted.push((kind, 1)),
            }
            return;
        }
        self.reported += 1;
        let message = message(self);
        self.errors.push(CompileError { kind, message });
    }
}

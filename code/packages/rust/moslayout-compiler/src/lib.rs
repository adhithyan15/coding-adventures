//! # moslayout-compiler — Compiling `.mll` component layout files.
//!
//! `moslayout` is the structural layout language for the Mosaic UI stack.
//! A `.mll` file answers exactly one question: *how are a component's
//! primitives arranged in space, and how do they wire to the component's
//! interface?*
//!
//! It does this by connecting `mosmodel` slot and emit names to a closed
//! vocabulary of layout primitives: `Box`, `Row`, `Column`, `Text`,
//! `Image`, `Spacer`, `Grid`.
//!
//! # Pipeline
//!
//! ```text
//! .mll source  +  interface descriptor JSON (.mil output)
//!       │
//!       ▼  tokenize()
//! Vec<Token>          (moslayout.tokens grammar via GrammarLexer)
//!       │
//!       ▼  parse()
//! GrammarASTNode      (moslayout.grammar via GrammarParser)
//!       │
//!       ▼  analyze()
//! LayoutDef           (typed IR: component name + node tree)
//!       │
//!       ▼  validate()
//! ValidationResult    (slot refs, emit refs, part uniqueness)
//!       │
//!       ▼  emit_part_map_json()
//! String              (part map JSON consumed by mosstyle)
//! ```
//!
//! # Primitives
//!
//! | Name    | Children? | Props                                      |
//! |---------|-----------|---------------------------------------------|
//! | `Box`   | yes       | direction, align, justify, wrap, grow, etc. |
//! | `Row`   | yes       | same as Box (direction fixed to row)        |
//! | `Column`| yes       | same as Box (direction fixed to column)     |
//! | `Text`  | no        | `slot: <name>` (must be text-typed)         |
//! | `Image` | no        | `slot: <name>` (must be image-typed)        |
//! | `Spacer`| no        | optional `grow: <number>`                   |
//! | `Grid`  | no        | `headers: slot: <name>`, `rows: slot: <name>`, … |
//! | `For`   | yes       | `each: <expr>` (slot ref or expression), `as: <NAME>`, `index: <NAME>?` (UI29 §3.1, §3.3) |
//! | `If`    | yes       | `when: <expr>` (slot ref or expression) (UI29 §3.2, §3.3) |
//! | `Else`  | yes       | no props; must follow an `If` sibling (UI29 §3.2) |
//!
//! # Quick start
//!
//! ```no_run
//! use moslayout_compiler::compile;
//!
//! let layout_src = r#"
//!   layout Grid {
//!     Column [ root ] {
//!       Grid [ cell-grid ] (
//!         headers: slot: column-headers ,
//!         rows:    slot: viewport-rows
//!       )
//!     }
//!   }
//! "#;
//!
//! let result = compile(layout_src, None).expect("compilation failed");
//! println!("{}", result.part_map_json);
//! ```

use lexer::grammar_lexer::GrammarLexer;
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode, GrammarParser};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

mod _grammar;

// ===========================================================================
// The valid primitive node names — validated semantically, not in the grammar.
// ===========================================================================

/// The set of built-in layout primitives.
///
/// Everything else at a node position is either a component reference (upper-
/// case first letter) or a compile error (unknown identifier).
///
/// UI29 §2.1 froze the kernel at 15 primitives. `For` is one of the two
/// meta-primitives in that set (the other is `If`, landing in U29-G2).
///
/// **U29-X1 milestone (PR landing this comment block):** the legacy
/// `Grid` built-in primitive has been removed. It survived through
/// UI31-L10 as a backwards-compat shim for VisiCalc's pre-UI28-1
/// Grid.{desktop,touch}.mll, and through UI28-1 v0.2.0 as a "just
/// in case some demo we forgot still uses it" safety net. Both of
/// those reasons are gone now:
///
///   - mosaic-pkg-grid v0.2.0 (#4408) ships the userland Grid
///     composition that proves Cell-and-Column userland composition
///     end-to-end.
///   - VisiCalc's Grid.{desktop,touch}.mll (#4411) was rewired to
///     use the v0.2.0 composition shape directly (inlined until the
///     cross-package resolver lands).
///   - A grep across the entire repo confirms ZERO `.mll` files use
///     `Grid` as a tag — the primitive is dead in the source layer.
///
/// Per-emitter `"Grid" => ...` special-case dispatch is now dead
/// code; a follow-up PR will sweep it. This PR removes the
/// registration so any future use of `Grid` resolves as a userland
/// component reference (matching the userland v0.2.0 package).
#[allow(dead_code)] // retained as API surface / scaffolding
const PRIMITIVES: &[&str] = &[
    "Box",
    "Row",
    "Column",
    "Text",
    "Image",
    "Spacer",
    // Extended set from earlier specs (kept for completeness):
    "Scroll",
    "Divider",
    "Stack",
    "Icon",
    // U29-G1 — control-flow meta-primitive. See `validate_for_node` for the
    // prop contract (`each:`, `as:`, optional `index:`).
    "For",
    // U29-G2 — conditional meta-primitives. `If` carries the `when:` prop;
    // an `Else` sibling (no props) immediately following an `If` declares
    // the negative branch. Pairing into a single IR node is a follow-up
    // (currently both nodes coexist as siblings in `children`).
    "If",
    "Else",
    // UI29 §2.1 / UI29-1 / UI29-2 / UI29-3 / UI29-4 / UI38 — host primitives. Each
    // lowers to the host platform's native widget (DOM <input>,
    // SwiftUI TextField, Qt TextInput, etc.). HostDialog (UI29-1) is
    // the 16th kernel primitive, added after mosaic-pkg-dialog v0.1.0
    // exposed the need for a native dialog primitive with modal/focus/
    // top-layer/accessibility semantics that composition cannot
    // provide.
    // HostCheckbox and HostRadio (UI29-2) are the 17th and 18th,
    // added after mosaic-pkg-toolkit's Checkbox/Radio were found to
    // be fake HostButton wrappers — losing native a11y role,
    // checked-state visuals (tri-state, focus ring), and keyboard
    // semantics that only the platform's real checkbox/radio widget
    // provides.
    // HostLink, HostTooltip, and HostNumberInput (UI29-4) are the
    // 19th, 20th, and 21st. HostLink closes the only remaining fake-
    // X pattern in the toolkit (Breadcrumb + Nav fake `<a>` via
    // HostButton, losing role="link", Ctrl-click new-tab, visited-
    // state). HostTooltip wraps a single child with a platform-native
    // hover/long-press tooltip with proper aria-describedby wiring.
    // HostNumberInput exposes numeric-only entry with mobile numeric
    // keyboard, ± stepper buttons (Qt SpinBox / WinUI NumberBox), and
    // min/max validation. See code/specs/UI29-4-form-and-nav-
    // candidates-survey.md for the full inclusion-criteria audit.
    // HostSlider (UI29-3) preserves the platform slider's adjustable
    // accessibility role, announced range/value, keyboard increments,
    // pointer/touch drag behavior, and native thumb/track rendering.
    // HostSwitch (UI38) preserves the platform switch role, announced
    // on/off state, keyboard/touch behavior, and native track/thumb rendering.
    "HostInput",
    "HostButton",
    "HostTable",
    "HostScroll",
    "HostDialog",
    // Typed native composition boundary for host-supplied `node` slots.
    "HostSurface",
    "HostCheckbox",
    "HostRadio",
    "HostLink",
    "HostTooltip",
    "HostNumberInput",
    "HostSlider",
    "HostSwitch",
    // UI31 — `HostTable` sibling primitives. Recognised by the React
    // emitter's HostTable dispatcher pre-UI31; promoting to PRIMITIVES
    // here so the parser stops routing them through the unknown-
    // component-reference fallback path and so future backends'
    // emitters can match on them directly. See
    // `code/specs/UI31-host-table.md` §2 for the structural shape.
    "HostTableColGroup",
    "HostTableHead",
    "HostTableBody",
    "HostTableFoot",
    "Col",
    // UI35 — the drag-and-drop family. Before this the kernel had **no**
    // drag primitive of any kind, so "drag a card to another column" —
    // the defining gesture of board software — could not be expressed in
    // a `.mll` at all. Composition cannot supply it: each platform has
    // its own native drag system (HTML pointer events, SwiftUI
    // `.draggable`/`.dropDestination`, Compose dragAndDropSource/Target,
    // QDrag, Flutter Draggable/DragTarget, WinUI CanDrag/Drop), and the
    // keyboard-equivalent path, screen-reader announcements, and touch
    // support that make dragging usable are per-platform concerns an
    // author cannot re-derive. Two primitives because a drag has two
    // ends — a card is typically both. See
    // `code/specs/UI35-host-drag-drop.md`.
    "HostDraggable",
    "HostDropTarget",
    // UI39 — the kernel drawing primitive. Before this, nothing in the
    // kernel could draw an actual shape: `Icon` is a catalog lookup
    // (FontIcon/SF Symbols/Material Icons/a CSS icon-font class), never
    // real geometry. `Path` fills that gap with four parametric shape
    // kinds (`circle`/`line`/`curve`/`arc`, selected by a `kind:` prop) —
    // deliberately not an arbitrary SVG path-data string or a structured
    // path-command list; see UI39 §3.1 for why. It reuses the existing
    // `background`/`border-color`/`border-width` style props for
    // fill/stroke rather than adding new ones (UI39 §3.2).
    "Path",
    // #13176 — `HostProgressRing` preserves the platform's native
    // determinate progress-ring role (`progressbar`, announced
    // `aria-valuenow`/value-changed live region), the real
    // accessibility surface a `Box`+`Box` CSS conic-gradient trick
    // (the web-only donut TaskApp's ring used before this) can't
    // provide on native backends at all — those backends silently
    // ignore a slot-bound `background` on a plain `Box`. Leaf
    // primitive, no children, like `Icon`/`HostSlider`.
    "HostProgressRing",
    // UI29-6 (#15481) — `HostNavigationSplit`, the adaptive navigation
    // container. A pane beside a detail area is two `Column`s underneath,
    // and four layouts build it that way today with four different answers
    // to pane width. What composition cannot supply is the platform's own
    // collapse (`NavigationSplitView`, WinUI `NavigationView`,
    // `NavigationSuiteScaffold` adapt inside their own layout pass, which
    // UI48 §5.6 rules out routing through an event) and the pane landmark a
    // screen reader navigates by. Exactly two children, pane then detail.
    "HostNavigationSplit",
];

/// Whether `tag` is a kernel primitive rather than a component reference
/// (`pkg::P::C`, or a local component such as a package's sibling export).
/// The bare-name check (`check_bare_names`) skips call sites by this test.
fn is_primitive(tag: &str) -> bool {
    PRIMITIVES.contains(&tag)
}

// ===========================================================================
// Public output types
// ===========================================================================

/// The result of a successful `compile()` call.
#[derive(Debug, Clone)]
pub struct CompileOutput {
    /// The analyzed layout IR.
    pub def: LayoutDef,
    /// The list of named parts exported by this layout.
    pub parts: Vec<PartEntry>,
    /// The part map as a JSON string (consumed by mosstyle-compiler).
    pub part_map_json: String,
}

// ===========================================================================
// Layout IR types
// ===========================================================================

/// The analyzed representation of a `.mll` file.
///
/// Produced by `analyze()` from the grammar AST.  Used by `mosaic-driver` to
/// assemble a `MosaicFile` IR for feeding into `MosaicVM`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutDef {
    /// PascalCase component name (matches the `.mil` component name).
    pub component_name: String,
    /// The root node of the layout tree.
    ///
    /// A well-formed `.mll` file has exactly one root node. The grammar
    /// allows multiple top-level nodes; the compiler validates there is one.
    pub root: LayoutNode,
}

/// A node in the layout tree.
///
/// Every node has a tag (the primitive or component name), an optional part
/// name for mosstyle targeting, optional structural properties, and optional
/// child nodes.
///
/// # Examples
///
/// `Column [ root ] { ... }` becomes:
/// ```text
/// LayoutNode { tag: "Column", part_name: Some("root"), props: [], children: [...] }
/// ```
///
/// `Grid [ cell-grid ] ( headers: slot: column-headers , rows: slot: viewport-rows )` becomes:
/// ```text
/// LayoutNode {
///   tag: "Grid",
///   part_name: Some("cell-grid"),
///   props: [
///     LayoutProp { name: "headers", value: SlotRef("column-headers") },
///     LayoutProp { name: "rows",    value: SlotRef("viewport-rows") },
///   ],
///   children: [],
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutNode {
    /// Element type name.
    ///
    /// Two forms (UI34):
    ///
    /// * **Unqualified** — a single PascalCase component or kernel
    ///   primitive name: `"Column"`, `"Grid"`, `"HostTable"`.  This
    ///   is the legacy form used by every pre-UI34 `.mll` file.
    /// * **Qualified** — the canonical UI34 cross-package reference:
    ///   `"pkg::mosaic-pkg-grid::Grid"`.  The string is the
    ///   author-written source syntax verbatim, so the AST round-
    ///   trips to the same `.mll` text.
    ///
    /// Callers that care about the structure should prefer the
    /// helper methods [`LayoutNode::package_ref`] and
    /// [`LayoutNode::component`] over splitting the string by hand.
    ///
    /// **Resolver invariant.**  After the `mosaic-compile`
    /// package-resolver has run (UI34 §5), no `tag` may start with
    /// `pkg::` — every qualified reference must have been
    /// substituted with the resolved sub-tree.  Each backend emitter
    /// asserts this with a `debug_assert!` in its entry point.
    pub tag: String,
    /// Optional part name for mosstyle targeting, e.g. `root`, `cell-grid`.
    pub part_name: Option<String>,
    /// Structural properties (direction, align, slot bindings, etc.).
    pub props: Vec<LayoutProp>,
    /// Child nodes (containers only; leaf nodes like `Grid` have no children).
    pub children: Vec<LayoutNode>,
}

/// Internal IR tag for `slot: <name>` in layout child position.
///
/// The package resolver consumes these mounts before backend emission and
/// replaces them with caller-authored component children. Keeping the mount in
/// the existing `LayoutNode` shape avoids a breaking IR enum migration while
/// still making accidental emitter leakage easy to detect.
pub const CHILD_SLOT_MOUNT_TAG: &str = "$mosaic-child-slot";

/// The `(tag, prop)` positions where a bare NAME value is an **enum
/// literal**, which no backend ever lowers to an identifier.
///
/// A bare NAME prop value (`content: title`, `axis: horizontal`) parses as
/// [`LayoutPropValue::Keyword`], and the IR does not say which of two things
/// it is:
///
/// ```text
/// Text ( a11y-role: heading )    literal: an enum value, the same in every scope
/// HostScroll ( axis: both )      literal
/// Text ( content: row )          identifier: the emitters write `{row}`, the
///                                `For` binding or prop named `row` in scope
/// ```
///
/// The emitters decide case by case, and they do not all agree: SwiftUI
/// renders `Text ( content: row )` as the literal text `"row"`, where React
/// and HTML read a variable. So this table lists the positions that are
/// literal on every backend, and everything else is treated as possibly an
/// identifier. `true` and `false` are literals in any position, and a `For`'s
/// `as:` and `index:` are binders, not uses; neither is listed.
///
/// Listing the literal positions rather than the identifier ones is
/// deliberate. The package resolver checks that an identifier names
/// something the component declares (`mosaic-package-resolver`,
/// `check_callee_scope`). With this table, a position missing from the list
/// gets that check, and the cost of an omission is a compile error naming
/// the prop. With a table of identifier positions, the cost of an omission
/// would be a silent read of the consumer's scope.
///
/// `mosaic-package-artifact-builder`'s
/// `keyword_literal_props_are_literal_on_react_swiftui_and_html` builds every
/// entry on those three backends, inside a `For` that binds the same name,
/// and checks that none of them reads it as a variable.
pub const KEYWORD_LITERAL_PROPS: &[(&str, &str)] = &[
    ("Text", "a11y-role"),
    ("Box", "table-cell-role"),
    ("Text", "table-cell-role"),
    ("HostScroll", "axis"),
    ("HostNavigationSplit", "collapse"),
    ("Path", "kind"),
    ("HostTable", "dir"),
    ("HostLink", "target"),
];

/// Whether a bare NAME `value` of prop `prop` on a `tag` node is a literal
/// rather than a possible identifier: `true`/`false` anywhere, or any value
/// in a [`KEYWORD_LITERAL_PROPS`] position.
///
/// ```
/// use moslayout_compiler::is_keyword_literal;
/// assert!(is_keyword_literal("HostScroll", "axis", "horizontal"));
/// assert!(is_keyword_literal("HostButton", "disabled", "true"));
/// assert!(!is_keyword_literal("Text", "content", "title"));
/// ```
pub fn is_keyword_literal(tag: &str, prop: &str, value: &str) -> bool {
    value == "true"
        || value == "false"
        || KEYWORD_LITERAL_PROPS
            .iter()
            .any(|&(t, p)| t == tag && p == prop)
}

impl LayoutNode {
    /// Whether this node is a UI29-2 authored-children mount.
    pub fn is_child_slot_mount(&self) -> bool {
        self.tag == CHILD_SLOT_MOUNT_TAG
    }

    /// The mounted interface slot name for a UI29-2 child mount.
    pub fn child_slot_name(&self) -> Option<&str> {
        if !self.is_child_slot_mount() {
            return None;
        }
        self.props
            .iter()
            .find_map(|prop| match (&*prop.name, &prop.value) {
                ("slot", LayoutPropValue::SlotRef(name)) => Some(name.as_str()),
                _ => None,
            })
    }

    /// UI34 — return `Some((package_name, component_name))` when
    /// `tag` is a qualified `pkg::P::C` reference; `None`
    /// otherwise.
    ///
    /// ```
    /// # use moslayout_compiler::LayoutNode;
    /// let q = LayoutNode {
    ///     tag: "pkg::mosaic-pkg-grid::Grid".to_string(),
    ///     part_name: None, props: vec![], children: vec![],
    /// };
    /// assert_eq!(q.package_ref(), Some(("mosaic-pkg-grid", "Grid")));
    ///
    /// let p = LayoutNode {
    ///     tag: "HostTable".to_string(),
    ///     part_name: None, props: vec![], children: vec![],
    /// };
    /// assert_eq!(p.package_ref(), None);
    /// ```
    pub fn package_ref(&self) -> Option<(&str, &str)> {
        let rest = self.tag.strip_prefix("pkg::")?;
        let (pkg, comp) = rest.split_once("::")?;
        // Defensive: a well-formed qualified tag has exactly
        // `pkg::P::C`.  If the parser ever emits a malformed shape
        // (extra `::`) we return `None` rather than guessing — the
        // validator will surface a clean error.
        if pkg.is_empty() || comp.is_empty() || comp.contains("::") {
            return None;
        }
        Some((pkg, comp))
    }

    /// The component name portion of `tag` — strips the
    /// `pkg::P::` prefix when present, otherwise returns `tag`
    /// unchanged.
    ///
    /// Use this in emitter switch statements where the package is
    /// irrelevant (e.g. counting node depth) but care must be
    /// taken to compare the bare component name.
    ///
    /// ```
    /// # use moslayout_compiler::LayoutNode;
    /// let q = LayoutNode {
    ///     tag: "pkg::mosaic-pkg-grid::Grid".to_string(),
    ///     part_name: None, props: vec![], children: vec![],
    /// };
    /// assert_eq!(q.component(), "Grid");
    ///
    /// let p = LayoutNode {
    ///     tag: "HostTable".to_string(),
    ///     part_name: None, props: vec![], children: vec![],
    /// };
    /// assert_eq!(p.component(), "HostTable");
    /// ```
    pub fn component(&self) -> &str {
        match self.package_ref() {
            Some((_, comp)) => comp,
            None => &self.tag,
        }
    }
}

/// UI61 -- the axis a `HostScroll` viewport scrolls.
///
/// `HostScroll` shipped with no axis at all, and the eight backends
/// resolved that silence differently: html/react/webcomponent scrolled
/// both axes; Compose, SwiftUI, Flutter and XAML scrolled only
/// vertically; Qt inherited whatever QML's `ScrollView` default is.
/// None of them was wrong, because the kernel had not said anything for
/// them to be wrong about.
///
/// The default is [`ScrollAxis::Vertical`]. Four backends already behave
/// that way, and XAML does it by writing
/// `HorizontalScrollBarVisibility="Disabled"` outright rather than by
/// inheriting a toolkit default -- a decision someone already took, in
/// one emitter, and nowhere else. A default of `Both` would add a
/// horizontal scrollbar to every `HostScroll` already shipped on those
/// four, for no reason the author wrote down.
///
/// ```
/// use moslayout_compiler::{LayoutNode, LayoutProp, LayoutPropValue, ScrollAxis};
///
/// let plain = LayoutNode {
///     tag: "HostScroll".to_string(),
///     part_name: None,
///     props: vec![],
///     children: vec![],
/// };
/// // Silence still means vertical, so existing layouts do not move.
/// assert_eq!(ScrollAxis::of(&plain), ScrollAxis::Vertical);
/// assert!(plain_scrolls_down(&plain));
/// # fn plain_scrolls_down(n: &LayoutNode) -> bool {
/// #     ScrollAxis::of(n).scrolls_vertically()
/// # }
///
/// let sideways = LayoutNode {
///     tag: "HostScroll".to_string(),
///     part_name: None,
///     props: vec![LayoutProp {
///         name: "axis".to_string(),
///         value: LayoutPropValue::Keyword("horizontal".to_string()),
///     }],
///     children: vec![],
/// };
/// assert_eq!(ScrollAxis::of(&sideways), ScrollAxis::Horizontal);
/// // "horizontal" means horizontal ONLY -- not "horizontal as well".
/// assert!(!ScrollAxis::of(&sideways).scrolls_vertically());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAxis {
    /// Scrolls up and down only. The default.
    Vertical,
    /// Scrolls left and right only -- **not** both. A viewport that
    /// scrolls an axis the author did not ask for is as much a defect as
    /// one that refuses the axis they did.
    Horizontal,
    /// Scrolls both axes.
    Both,
}

impl ScrollAxis {
    /// The `.mll` property name carrying the axis.
    pub const PROP: &'static str = "axis";

    /// Every spelling the kernel accepts, in the order they are
    /// suggested back to the author on a typo.
    pub const KEYWORDS: [&'static str; 3] = ["vertical", "horizontal", "both"];

    /// Parses one authored keyword. `None` is an unknown spelling, which
    /// the layout compiler rejects rather than rounding to a default --
    /// silently treating `axis: verticle` as vertical would produce a
    /// layout that looks correct and ignores what was written.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "vertical" => Some(Self::Vertical),
            "horizontal" => Some(Self::Horizontal),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    /// Reads the axis off a node, defaulting to [`ScrollAxis::Vertical`].
    ///
    /// Infallible on purpose. An unknown keyword is rejected once, in
    /// [`validate`](crate::validate), before any emitter runs -- so the
    /// eight backends can read the axis without each re-deriving what
    /// counts as valid, and without eight copies of the same error.
    pub fn of(node: &LayoutNode) -> Self {
        node.props
            .iter()
            .find(|p| p.name == Self::PROP)
            .and_then(|p| match &p.value {
                LayoutPropValue::Keyword(k) => Self::parse(k),
                LayoutPropValue::String(k) => Self::parse(k),
                _ => None,
            })
            .unwrap_or(Self::Vertical)
    }

    /// Whether this axis scrolls up and down.
    pub fn scrolls_vertically(self) -> bool {
        matches!(self, Self::Vertical | Self::Both)
    }

    /// Whether this axis scrolls left and right.
    pub fn scrolls_horizontally(self) -> bool {
        matches!(self, Self::Horizontal | Self::Both)
    }
}

/// A structural property on a layout node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutProp {
    /// Property name in kebab-case, e.g. `headers`, `direction`, `grow`.
    pub name: String,
    /// The property value.
    pub value: LayoutPropValue,
}

/// The value of a structural property.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum LayoutPropValue {
    /// A slot reference: `slot: column-headers`.
    SlotRef(String),
    /// An emit reference: `emit: onNavigate`.
    EmitRef(String),
    /// A keyword value: `row`, `column`, `true`, `false`, `center`, etc.
    Keyword(String),
    /// A numeric value: `1.5`, `0`, `2`.
    Number(f64),
    /// A double-quoted string literal: `"Enter formula"`, `"system-ui"`.
    ///
    /// Stored *unquoted and unescaped*: the lexer emits the source text
    /// including the surrounding `"` characters, and `extract_prop_value`
    /// strips them and resolves `\n`, `\t`, `\\`, `\"`, etc. so downstream
    /// emitters can treat the value as the literal text the author meant.
    String(String),
    /// An expression in the moslayout `expr` non-terminal (UI29 §3.3).
    ///
    /// Stored as the reconstructed source substring (tokens joined with
    /// spaces). Backends parse it themselves for now — a future PR can
    /// lower this to a typed expression AST.
    ///
    /// Only constructed when the parsed `expr` contains at least one
    /// operator (`==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`, `||`, `!`),
    /// member access (`.`), index access (`[...]`), or grouping (`(...)`).
    /// The four legacy primary forms (slot ref, NAME, NUMBER, STRING)
    /// still come back as `SlotRef`/`EmitRef`/`Keyword`/`Number`/`String`
    /// so all G1/G2 tests and downstream backends keep working unchanged.
    Expr(String),
}

/// A named part exported by this layout (consumed by the mosstyle compiler).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartEntry {
    /// The part name, e.g. `root`, `cell-grid`, `header-text`.
    pub name: String,
    /// The primitive tag this part wraps, e.g. `Column`, `Grid`, `Text`.
    pub primitive: String,
}

// ===========================================================================
// Compiler errors
// ===========================================================================

/// A structured compile error from the layout compiler.
#[derive(Debug, Clone, PartialEq)]
pub struct CompileError {
    pub kind: ErrorKind,
    pub message: String,
}

/// Error kinds for the moslayout compiler (§9 of UI14-moslayout.md).
#[derive(Debug, Clone, PartialEq)]
pub enum ErrorKind {
    /// A slot reference names a slot not declared in the interface descriptor.
    UnknownSlot,
    /// An emit reference names an emit not declared in the interface descriptor.
    UnknownEmit,
    /// A bare NAME prop value in a name-reference position (`Text ( content:
    /// hello )`) that no enclosing `For` binds and that names no slot of the
    /// component. Every backend lowers such a name to a variable read, so
    /// left alone it fails late, differently on each one. UI29 §3.4.
    UnboundName,
    /// Two parts share the same name.
    DuplicatePart,
    /// An unknown identifier appears in node position (not a primitive or component).
    UnknownPrimitive,
    /// The layout body has zero or more than one root nodes.
    BadRootCount,
    /// A primitive is used with an invalid or incomplete prop set. Used for
    /// kernel meta-primitives (`For`, `If`) where prop validity is structural
    /// rather than per-slot-type. UI29 §3.1 / §3.2.
    InvalidPrimitiveUsage,
    /// The AST has an unexpected shape (internal error).
    InternalError,
    /// The interface descriptor passed to [`validate`] is not a well-formed
    /// mosmodel descriptor (#22282, UI14 §9). Nothing is checked against it.
    MalformedInterface,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for CompileError {}

// ===========================================================================
// Tokenizer
// ===========================================================================

/// Tokenize moslayout source text into a flat `Vec<Token>`.
///
/// Whitespace and comments are skipped.  The returned vector ends with EOF.
/// Tokenize moslayout source text into a flat `Vec<Token>`.
///
/// Returns `Err(CompileError)` rather than panicking if the lexer encounters
/// a character it cannot recognise.  Callers such as `parse_layout` propagate
/// this error upward through the `compile` pipeline.
pub fn tokenize(source: &str) -> Result<Vec<Token>, CompileError> {
    let grammar = _grammar::token_grammar();
    let mut lexer = GrammarLexer::new(source, &grammar);
    lexer.tokenize().map_err(|e| CompileError {
        kind: ErrorKind::InternalError,
        message: format!("moslayout tokenization failed: {e}"),
    })
}

// ===========================================================================
// Parser
// ===========================================================================

/// Recursion-depth cap for the moslayout [`GrammarParser`] — see
/// [`GrammarParser::with_max_depth`] and
/// [`parser::grammar_parser::DEFAULT_MAX_RULE_DEPTH`] for why the underlying
/// guard exists at all (deep recursion through `parse_rule` can overflow
/// the *native* thread stack — an uncatchable process abort — before this
/// crate's own `Result`-returning entry points ever get a chance to report
/// anything). `moslayout-compiler` is reachable via the `mosaic` CLI on
/// arbitrary `.mll` files, a real attack surface.
///
/// # Three independent recursive shapes
///
/// This grammar has three *independent* recursion paths that must all be
/// measured, since a single `MAX_RULE_DEPTH` bounds the parser's internal
/// rule-invocation counter for any of them:
///
/// - **Node-tree nesting** — `node = qualified_name [...] [LBRACE {node}
///   RBRACE]`, direct self-recursion (1 rule-frame per real nesting level).
/// - **`!` (NOT) chain** — `unary = NOT unary | postfix`, direct
///   self-recursion (1 rule-frame per real nesting level), independent of
///   the expression cycle below.
/// - **Expression re-entry cycle** — `primary -> expr -> or_expr ->
///   and_expr -> eq_expr -> rel_expr -> unary -> postfix -> primary`,
///   reached by two distinct concrete constructs with different
///   rule-frames-per-level: parenthesised nesting (8 hops/level) and
///   bracket-index nesting (7 hops/level, since `postfix`'s bracket form
///   calls `expr` directly inside its own loop, skipping a `primary`
///   frame).
///
/// Measured (binary search, uncapped parser, on the true default-stack
/// per-test worker thread — no `RUST_MIN_STACK` override and no explicit
/// `Builder::stack_size`, matching what `cargo test` and a production
/// caller both actually get — debug build, adversarial 5000-level input):
/// node-tree nesting (the *binding*, lower floor) safe through 145
/// rule-frames, crashes at 146; NOT-chain safe through 210, crashes at 220;
/// bracket-index nesting safe through 260, crashes at 270; parenthesised
/// nesting safe through 280, crashes at 290.
///
/// `MAX_RULE_DEPTH` is set to **100** — about 31% below the binding
/// 145-rule-frame floor (comparable margin to sibling crates' 25-45%
/// convention), independently confirmed not to crash a default-stack
/// thread even thousands of rule-frames past the cap for any of the
/// shapes (see this crate's tests). Measured real-nesting headroom at 100
/// (capped parser, so no crash risk): node-tree nesting parses cleanly up
/// to 97 levels (98 trips the cap), NOT-chain up to 86 levels (87 trips
/// the cap), bracket-index nesting up to 12 levels (13 trips the cap),
/// parenthesised nesting up to 10 levels (11 trips the cap) — comfortably
/// past any hand-written moslayout expression's real nesting.
const MAX_RULE_DEPTH: usize = 100;

/// Parse moslayout source text into a grammar AST.
///
/// The AST mirrors the grammar rules exactly; call `analyze` to convert it
/// to a strongly-typed `LayoutDef`.
pub fn parse_layout(source: &str) -> Result<GrammarASTNode, String> {
    let tokens = tokenize(source).map_err(|e| e.message)?;
    let grammar = _grammar::parser_grammar();
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| format!("parse error: {e}"))
}

// ===========================================================================
// Analyzer — GrammarASTNode → LayoutDef
// ===========================================================================

/// Walk the raw grammar AST and produce a typed `LayoutDef`.
pub fn analyze(ast: &GrammarASTNode) -> Result<LayoutDef, CompileError> {
    // AST root is `file` which contains `layout_def`.
    // layout_def: KEYWORD("layout") NAME LBRACE { node } RBRACE
    let layout_node = find_rule(ast, "layout_def").ok_or_else(|| CompileError {
        kind: ErrorKind::InternalError,
        message: "layout_def rule not found in AST".to_string(),
    })?;

    let component_name = extract_layout_name(layout_node)?;
    let child_nodes = extract_child_nodes(layout_node)?;

    if child_nodes.len() != 1 {
        return Err(CompileError {
            kind: ErrorKind::BadRootCount,
            message: format!(
                "layout '{}' must have exactly one root node, found {}",
                component_name,
                child_nodes.len()
            ),
        });
    }

    Ok(LayoutDef {
        component_name,
        root: child_nodes.into_iter().next().unwrap(),
    })
}

/// Validate a `LayoutDef` against the interface descriptor.
///
/// `interface_json` is the output of `mosmodel_compiler::compile().descriptor_json`.
/// Pass `None` to skip interface validation (useful during development).
pub fn validate(
    def: &LayoutDef,
    interface_json: Option<&str>,
) -> Result<Vec<PartEntry>, Vec<CompileError>> {
    let mut errors = Vec::new();

    // Build known slot/emit name sets from interface descriptor.
    let (known_slots, known_emits, slot_kinds) = if let Some(json) = interface_json {
        // A corrupted hand-off is refused before anything is checked
        // against it (#22282): an empty or partial slot set would blame
        // the layout for the descriptor's defect, or pass it vacuously.
        parse_interface_sets(json).map_err(|message| {
            vec![CompileError {
                kind: ErrorKind::MalformedInterface,
                message,
            }]
        })?
    } else {
        (HashSet::new(), HashSet::new(), HashMap::new())
    };
    let has_interface = interface_json.is_some();

    // Collect all parts and validate references.
    let mut parts = Vec::new();
    let mut part_names: HashSet<String> = HashSet::new();

    // UI29 §3.4 — start with an empty loop-binding scope at the layout
    // root. Each `For` node we walk into pushes its `as:` (and optional
    // `index:`) bindings onto the stack for the duration of its
    // children walk. The stack is per-call rather than per-tree-level
    // — siblings never see each other's bindings, only ancestors'.
    let mut loop_bindings: HashSet<String> = HashSet::new();
    let mut child_mount_count = 0;

    if def.root.is_child_slot_mount() {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: "`slot: <name>` child mounts must be nested inside a layout container"
                .to_string(),
        });
    }

    validate_node(
        &def.root,
        &known_slots,
        &known_emits,
        &slot_kinds,
        has_interface,
        &mut loop_bindings,
        &mut child_mount_count,
        &mut parts,
        &mut part_names,
        &mut errors,
    );

    // UI29 §3.4 — every name must be bound, bare or inside an expression.
    // Like `UnknownSlot`, this needs the interface: without one the slots are
    // unknown, and any name might be one, so the check is skipped rather than
    // guessed.
    if has_interface {
        check_names(def, &known_slots, &mut errors);
    }

    if errors.is_empty() {
        Ok(parts)
    } else {
        Err(errors)
    }
}

#[allow(clippy::too_many_arguments)] // threaded validation context; signature kept as-is
fn validate_node(
    node: &LayoutNode,
    known_slots: &HashSet<String>,
    known_emits: &HashSet<String>,
    slot_kinds: &HashMap<String, InterfaceSlotKind>,
    has_interface: bool,
    loop_bindings: &mut HashSet<String>,
    child_mount_count: &mut usize,
    parts: &mut Vec<PartEntry>,
    part_names: &mut HashSet<String>,
    errors: &mut Vec<CompileError>,
) {
    // UI61 -- reject an unknown `axis` here, once, rather than in each of
    // the eight emitters. `ScrollAxis::of` is infallible precisely
    // because this ran first; rounding `axis: verticle` down to the
    // default instead would emit a plausible layout that ignores what
    // the author wrote.
    if node.tag == "HostScroll" {
        for prop in node.props.iter().filter(|p| p.name == ScrollAxis::PROP) {
            let raw = match &prop.value {
                LayoutPropValue::Keyword(k) | LayoutPropValue::String(k) => Some(k.as_str()),
                _ => None,
            };
            let ok = raw.map(|r| ScrollAxis::parse(r).is_some()).unwrap_or(false);
            if !ok {
                errors.push(CompileError {
                    kind: ErrorKind::InvalidPrimitiveUsage,
                    message: format!(
                        "HostScroll `axis` must be one of {} — got `{}`",
                        ScrollAxis::KEYWORDS.join(", "),
                        raw.unwrap_or("a non-keyword value"),
                    ),
                });
            }
        }
    }
    // UI29-6 §4.1 — the pane and the detail are the two children, in order,
    // because the kernel has no named child slots. A different count is a
    // compile error rather than a silent drop: a one-child split would lower
    // to a pane with nothing beside it on every backend, and the author's
    // intent is unrecoverable at that point.
    if node.tag == "HostNavigationSplit" && node.children.len() != 2 {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: format!(
                "HostNavigationSplit takes exactly two children — the pane, then the detail — got {}",
                node.children.len()
            ),
        });
    }
    // UI29-6 §4.1 — `pane-title` is required, and this is where that is
    // enforced rather than five times over in five emitters. An unnamed
    // landmark is the defect the primitive exists to fix: a pane the screen
    // reader announces as "pane" is no better than the two `Column`s it
    // replaced, and by lowering time the author is gone.
    if node.tag == "HostNavigationSplit" && !node.props.iter().any(|prop| prop.name == "pane-title")
    {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message:
                "HostNavigationSplit requires `pane-title` — it names the pane for assistive technology"
                    .to_string(),
        });
    }
    if let Some(slot_name) = node.child_slot_name() {
        *child_mount_count += 1;
        if *child_mount_count > 1 {
            errors.push(CompileError {
                kind: ErrorKind::InvalidPrimitiveUsage,
                message: "a layout may declare at most one default `slot: <name>` child mount"
                    .to_string(),
            });
        }
        if has_interface && !known_slots.contains(slot_name) {
            errors.push(CompileError {
                kind: ErrorKind::UnknownSlot,
                message: format!(
                    "Unknown child slot '{}' referenced in layout — not declared in .mil",
                    slot_name
                ),
            });
        } else if has_interface
            && !matches!(
                slot_kinds.get(slot_name),
                Some(InterfaceSlotKind::Node | InterfaceSlotKind::NodeList)
            )
        {
            errors.push(CompileError {
                kind: ErrorKind::InvalidPrimitiveUsage,
                message: format!(
                    "child slot '{}' must have interface type `node` or `list<node>`",
                    slot_name
                ),
            });
        }
        return;
    }

    // U29-G1 / U29-G2 — kernel meta-primitive structural validation.
    //
    // `For`, `If`, `Else` carry control-flow semantics, not visual ones;
    // their prop sets are fixed and they have no part_name. Validation runs
    // first because a malformed control-flow node should report
    // `InvalidPrimitiveUsage` before the rest of the prop-walking surfaces
    // `UnknownSlot` for `each:` / `when:`-referenced slots the user already
    // mistyped.
    //
    // UI29 §3.4 — `For` validation now consults `loop_bindings` to allow
    // a NAME in `each:` to resolve to an enclosing For's binding. Without
    // the scope, `For (each: row, as: cell) { ... }` (nested-For-over-
    // outer-binding) would be rejected as "must be a slot reference or
    // expression" because the parser parses bare NAMEs as Keyword, which
    // pre-§3.4 the validator unconditionally rejected.
    match node.tag.as_str() {
        "For" => validate_for_node(node, loop_bindings, errors),
        "If" => validate_if_node(node, errors),
        "Else" => validate_else_node(node, errors),
        _ => {}
    }

    // U29-G2 — `Else` orphan check. An Else node must immediately follow an
    // If sibling. Children are walked in order below, but the orphan check
    // needs the surrounding sibling list, so we run it once per parent (see
    // the post-loop hook at the end of this function for the child walk).

    // Collect part name.
    if let Some(part) = &node.part_name {
        if part_names.contains(part) {
            errors.push(CompileError {
                kind: ErrorKind::DuplicatePart,
                message: format!("Duplicate part name '{}' in layout", part),
            });
        } else {
            part_names.insert(part.clone());
            parts.push(PartEntry {
                name: part.clone(),
                primitive: node.tag.clone(),
            });
        }
    }

    // Validate slot/emit references in props.
    for prop in &node.props {
        match &prop.value {
            LayoutPropValue::SlotRef(slot_name)
                if has_interface && !known_slots.contains(slot_name) =>
            {
                errors.push(CompileError {
                    kind: ErrorKind::UnknownSlot,
                    message: format!(
                        "Unknown slot '{}' referenced in layout — not declared in .mil",
                        slot_name
                    ),
                });
            }
            LayoutPropValue::EmitRef(emit_name)
                if has_interface && !known_emits.contains(emit_name) =>
            {
                errors.push(CompileError {
                    kind: ErrorKind::UnknownEmit,
                    message: format!(
                        "Unknown emit '{}' referenced in layout — not declared in .mil",
                        emit_name
                    ),
                });
            }
            _ => {}
        }
    }

    // U29-G2 — sibling-context check for `Else`. We walk the children list
    // with a windowed view so each `Else` is verified to immediately follow
    // an `If`. Doing this here (not inside `validate_else_node`) is the
    // simplest way to access the previous sibling without restructuring the
    // IR. A later pass can collapse the If+Else pair into a single typed
    // node; for now they coexist as siblings.
    let mut prev_tag: Option<&str> = None;
    for child in &node.children {
        if child.tag == "Else" && prev_tag != Some("If") {
            errors.push(CompileError {
                kind: ErrorKind::InvalidPrimitiveUsage,
                message: "`Else` must immediately follow an `If` sibling".to_string(),
            });
        }
        prev_tag = Some(child.tag.as_str());
    }

    // UI29 §3.4 — extend the loop-binding scope when descending into a
    // `For`'s body. The For's `as:` and (optional) `index:` bindings are
    // visible only to descendants in this subtree; siblings of the For
    // do NOT see them (the per-call scope set is rebuilt per recursion).
    //
    // Shadowing: an inner For's `as:` with the same NAME as an outer's
    // is silently allowed per UI29 §3.4 ("Nested `For`s shadow"). The
    // shadow-warning case (For binding shadowing a slot) is also
    // accepted today — see the open question in §3.4 ("Slots win? `For`
    // wins?") — defaulting to "For wins" by construction since the
    // loop_bindings scope is checked before the slot-known set in any
    // emitter's name-resolution.
    //
    // The scope is one set for the whole walk, changed in place: a `For`
    // adds its first `as:` and `index:` for its children and takes out
    // again what it added. Copying it for every node's children cost
    // O(scope × nodes), and binder names can be long (#22424 review).
    let mut added: Vec<String> = Vec::new();
    if node.tag == "For" {
        for binder in ["as", "index"] {
            let first = node.props.iter().find(|p| p.name == binder);
            if let Some(LayoutPropValue::Keyword(name)) = first.map(|p| &p.value) {
                if !loop_bindings.contains(name) {
                    loop_bindings.insert(name.clone());
                    added.push(name.clone());
                }
            }
        }
    }

    // Recurse into children.
    for child in &node.children {
        validate_node(
            child,
            known_slots,
            known_emits,
            slot_kinds,
            has_interface,
            loop_bindings,
            child_mount_count,
            parts,
            part_names,
            errors,
        );
    }
    for name in added {
        loop_bindings.remove(&name);
    }
}

// ===========================================================================
// U29-G1 — `For` meta-primitive validation
// ===========================================================================
//
// Per UI29 §3.1 a `For` node carries exactly three structural props:
//
//   For (each: slot: <name>, as: <name>, index: <name>?) { ...children... }
//
// • `each:` — required. Must be a SlotRef pointing at a list-typed slot.
//   (Type-of-list checking belongs in a later pass that has access to the
//   .mil descriptor's slot types; here we only enforce the slot-ref shape.)
// • `as:`   — required. Must be a NAME-keyword (parsed as `Keyword(...)`).
//   This is the per-element binding visible to children.
// • `index:` — optional. Same shape as `as:`.
//
// A `For` node may carry children — that is the whole point — but it should
// not carry a `part_name` because it produces no visual element of its own
// (control-flow primitives are styled through their children). We surface
// that as an `InvalidPrimitiveUsage` rather than silently accepting and
// dropping the part_name.
//
// What this function deliberately does NOT validate:
//
// • The `as:` / `index:` bindings are usable inside the children's expression
//   contexts. That requires `expr` (U29-G3) and a real lexical-scope walker;
//   it cannot be checked at the `LayoutNode` level today.
// • The `each:` slot's element type. Needs interface-aware analysis.
fn validate_for_node(
    node: &LayoutNode,
    loop_bindings: &HashSet<String>,
    errors: &mut Vec<CompileError>,
) {
    // Part_name on a control-flow primitive is a category error.
    if let Some(part) = &node.part_name {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: format!(
                "`For` is a control-flow primitive and cannot declare a part name (got '{}'); \
                 style its children instead",
                part
            ),
        });
    }

    let mut saw_each = false;
    let mut saw_as = false;
    let mut saw_index = false;
    // How many times each of `each:`, `as:` and `index:` appears. Each may
    // appear once (UI29 §3.1, #22424): a loop iterates one collection and
    // binds one element and one index. A repeat is reported once per prop,
    // with its count, however many times it repeats.
    let mut counts = [("each:", 0usize), ("as:", 0), ("index:", 0)];

    for prop in &node.props {
        if let Some((_, count)) = counts
            .iter_mut()
            .find(|(name, _)| name.trim_end_matches(':') == prop.name)
        {
            *count += 1;
        }
        match prop.name.as_str() {
            "each" => {
                saw_each = true;
                // Pre-G3 this was SlotRef-only. U29-G3 lifted the restriction
                // so `each:` can be either a slot reference (`each: slot: rows`)
                // or any expression that evaluates to a list at runtime
                // (`each: cols.visible`, `each: row.cells`). U29 §3.4 further
                // lifts the restriction to accept a bare NAME (parsed as
                // Keyword) when the NAME shadows an enclosing `For`'s `as:`
                // or `index:` binding — the nested-For-over-outer-binding
                // case that mosaic-pkg-grid's Grid.mll needs:
                //
                //   For (each: slot: rows, as: row) {       ← outer
                //     For (each: row, as: cell) { … }       ← inner: each: row
                //   }                                          resolves to
                //                                              outer's `as:`
                //
                // Type-of-list checking still belongs in a later pass with
                // .mil-aware analysis; here we only enforce that the value
                // shape is one of {SlotRef, Expr, Keyword-in-loop-scope}.
                let accepted = match &prop.value {
                    LayoutPropValue::SlotRef(_) | LayoutPropValue::Expr(_) => true,
                    LayoutPropValue::Keyword(name) => loop_bindings.contains(name),
                    _ => false,
                };
                if !accepted {
                    // The error message tailors to the bad shape: a Keyword
                    // that's NOT in scope means the author wrote a bare
                    // NAME that's neither a loop binding nor a slot — the
                    // most useful hint is "did you mean `slot: NAME`?".
                    let msg = match &prop.value {
                        LayoutPropValue::Keyword(name) => format!(
                            "`For` prop `each:` references bare name `{}`, but it isn't \
                             an enclosing `For`'s `as:`/`index:` binding. Did you mean \
                             `each: slot: {}`? (UI29 §3.4)",
                            name, name
                        ),
                        _ => "`For` prop `each:` must be a slot reference, an enclosing \
                              `For` binding, or an expression (e.g. `each: slot: rows`, \
                              `each: row` where `row` is bound by an outer `For`, or \
                              `each: cols.visible`)"
                            .to_string(),
                    };
                    errors.push(CompileError {
                        kind: ErrorKind::InvalidPrimitiveUsage,
                        message: msg,
                    });
                }
            }
            "as" => {
                saw_as = true;
                if !matches!(prop.value, LayoutPropValue::Keyword(_)) {
                    errors.push(CompileError {
                        kind: ErrorKind::InvalidPrimitiveUsage,
                        message: "`For` prop `as:` must be a NAME (e.g. `as: row`)".to_string(),
                    });
                }
            }
            "index" => {
                saw_index = true;
                if !matches!(prop.value, LayoutPropValue::Keyword(_)) {
                    errors.push(CompileError {
                        kind: ErrorKind::InvalidPrimitiveUsage,
                        message: "`For` prop `index:` must be a NAME (e.g. `index: r`)".to_string(),
                    });
                }
            }
            other => {
                errors.push(CompileError {
                    kind: ErrorKind::InvalidPrimitiveUsage,
                    message: format!(
                        "`For` does not accept prop `{}`; allowed props are `each:`, `as:`, \
                         and optional `index:`",
                        other
                    ),
                });
            }
        }
    }

    for (prop, count) in counts {
        if count > 1 {
            errors.push(CompileError {
                kind: ErrorKind::InvalidPrimitiveUsage,
                message: format!(
                    "`For` binds `{prop}` more than once ({count} times); a loop iterates one \
                     collection and binds one element (`as:`) and at most one index \
                     (`index:`) (UI29 §3.1)"
                ),
            });
        }
    }

    // `as:` and `index:` must also differ as emitters bind them. Both become
    // parameters of one function, so `as: note-type , index: noteType` would
    // emit `(noteType, noteType) => …`, which is not JavaScript. Only this
    // loop's own two names are compared: an inner loop may rebind an outer
    // name, which shadows it.
    let written = |wanted: &str| {
        node.props.iter().find_map(|prop| match &prop.value {
            LayoutPropValue::Keyword(name) if prop.name == wanted => Some(name.as_str()),
            _ => None,
        })
    };
    if let (Some(element), Some(index)) = (written("as"), written("index")) {
        let bound = to_camel_case_first_lower(element);
        if bound == to_camel_case_first_lower(index) {
            errors.push(CompileError {
                kind: ErrorKind::InvalidPrimitiveUsage,
                message: format!(
                    "`For` cannot take `as: {}` with `index: {}`: emitters both bind `{}`, and \
                     the element and the index need different names (UI29 §3.1)",
                    echo(element),
                    echo(index),
                    echo(&bound)
                ),
            });
        }
    }

    if !saw_each {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: "`For` is missing required prop `each:` (a slot reference to iterate over)"
                .to_string(),
        });
    }
    if !saw_as {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: "`For` is missing required prop `as:` (the per-element binding name)"
                .to_string(),
        });
    }
    // `index:` is optional — no missing check.
    let _ = saw_index;
}

// ===========================================================================
// UI29 §3.4 — a bare name must be bound (backlog 6f1p)
// ===========================================================================
//
// A bare NAME prop value parses as `LayoutPropValue::Keyword`, and in most
// positions it is UI29 §3.3's `name_ref`: every backend lowers it to a read
// of a variable.
//
//   Text ( content: hello )   React {hello}   SwiftUI _mosaicText(hello)
//                             Web Components  this.hello   Compose  hello
//
// So the name has to exist. Before this check the validator accepted any
// bare name, and one that nothing bound failed late and differently on each
// backend: `tsc`, `swiftc`, `kotlinc` and `dart analyze` errors, or, on Web
// Components, a runtime `ReferenceError` that blanked the whole component.
//
// A bare name is bound when it is
//
//   1. the `as:` or `index:` of an enclosing `For`, matched exactly as
//      written (the package resolver's `for_scope` matches the same way);
//      a `For` binding wins over a slot of the same name (UI29 §3.4), which
//      needs no code here because either way the name is bound; or
//   2. a slot of this component, in its declared kebab-case spelling or its
//      camelCase form (`display-name` or `displayName`), the lookup the
//      resolver's `CalleeScope::slot_named` makes.
//
// Which positions are name references is the resolver's table, not a new
// one, so the two can never disagree about a bare NAME:
//
//   position                                   checked?
//   ─────────────────────────────────────────  ─────────────────────────────
//   `true` / `false`, anywhere                 no — a literal
//   a KEYWORD_LITERAL_PROPS position           no — an enum value
//     (`axis: both`, `a11y-role: heading`)
//   any prop of `For` / `If` / `Else`          no — `as:`/`index:` bind;
//                                              `each:` and `when:` have
//                                              their own rules above
//   a component call site (`pkg::P::C`, or     no — see below
//     any tag that is not a kernel primitive)
//   any other prop of a kernel primitive       yes
//
// Call sites are skipped because a bare value there can be a value of the
// mounted component's `one-of` slot (`Badge ( tone: loud )`), a literal,
// and only the callee's interface says so; this validator sees only the
// caller's. They are not unchecked, though. Inside a package layout the
// resolver checks each call-site value against the mounted component's
// slots (`check_callee_scope`). In a consumer, the artifact builder runs
// this validator again on the inlined tree, where a value that was not one
// of the callee's declared values sits in the callee's primitives as an
// ordinary bare name of the consumer's scope.
//
// ===========================================================================
// UI29 §3.4 — every identifier in an expression resolves (#23011)
// ===========================================================================
//
// An expression reaches this pass as text: the analyzer joins its tokens
// with spaces (`( bodies [ i ] )`), and the package inliner rewrites that
// text before the builder validates the inlined tree. So the check reads the
// text, not the parse tree, and so sees exactly what an emitter will see.
//
// Expressions are checked on EVERY node, `For`, `If` and component call
// sites included: unlike a bare value, an expression can never be a callee's
// enum value, only a read in the scope of the layout that wrote it.
//
//   written               must be
//   ────────────────────  ───────────────────────────────────────────────
//   name                  `true` / `false`, or the BOUND spelling of a
//                         slot or of a `For` binding in scope
//   slot: / emit: name    nothing — a whole prop value, not an operand
//   .name                 nothing — no slot shape has members
//   "text" inside [ … ]   nothing — a member read spelt as an index
//
// `true` and `false` are the only built-ins. The grammar has no calls, and no
// emitter defines a global that an expression may read.
//
// The bound spelling is the camelCase-first-lower form. Every emitter declares
// its variable that way and copies expression text as written:
//
//   declared          bound as          `( written )` in React
//   ────────────────  ────────────────  ────────────────────────────────
//   selected-index    selectedIndex     selected-index  → a subtraction
//   as: note-type     noteType          note-type       → a subtraction
//   slot Label        label             Label           → reads nothing
//
// So only the right-hand column of the middle pair is admitted, and `index: I`
// binds `i`, not `I`.

/// At most this many `UnboundName` errors are reported for one layout; the
/// rest are counted in one summary error. A layout can hold an unbound name
/// in every node, and layouts can come from third-party packages, so an
/// uncapped report would let a small malformed dependency produce gigabytes
/// of error text. The resolver caps its own errors the same way
/// (`MAX_REPORTED_ERRORS`).
const MAX_UNBOUND_REPORTS: usize = 100;

/// Layout text echoed into an `UnboundName` message (names, tags, part
/// names) is cut to this many characters, for the same reason.
const MAX_ECHOED_CHARS: usize = 64;

/// `text`, or its first [`MAX_ECHOED_CHARS`] characters followed by `…`.
fn echo(text: &str) -> String {
    if text.chars().count() <= MAX_ECHOED_CHARS {
        text.to_string()
    } else {
        let mut cut: String = text.chars().take(MAX_ECHOED_CHARS).collect();
        cut.push('…');
        cut
    }
}

/// Every name in `names`, in its declared spelling and its camelCase form.
fn both_spellings(names: &HashSet<String>) -> HashSet<String> {
    let mut out = HashSet::with_capacity(names.len() * 2);
    for name in names {
        out.insert(name.clone());
        out.insert(to_camel_case_first_lower(name));
    }
    out
}

/// Report every name in `def` that resolves to nothing: a bare NAME in a
/// name-reference position, or any identifier inside an expression.
fn check_names(def: &LayoutDef, known_slots: &HashSet<String>, errors: &mut Vec<CompileError>) {
    let mut walk = NameCheck {
        component: &def.component_name,
        // Built once: both spellings for bare values, the bound one for
        // expressions.
        slot_names: both_spellings(known_slots),
        bound_slots: known_slots
            .iter()
            .map(|slot| to_camel_case_first_lower(slot))
            .collect(),
        path: Vec::new(),
        reported: 0,
        omitted: 0,
        errors,
    };
    walk.visit(&def.root, None, &mut Scope::default());
    if walk.omitted > 0 {
        let component = echo(&def.component_name);
        walk.errors.push(CompileError {
            kind: ErrorKind::UnboundName,
            message: format!(
                "`{component}` layout: {} more unbound names omitted \
                 (only the first {MAX_UNBOUND_REPORTS} are reported)",
                walk.omitted
            ),
        });
    }
}

/// The `For` bindings in scope. One value for the whole walk, changed in
/// place: a `For` adds what it binds and is not bound yet, and takes exactly
/// that out after its children. Copying it at every `For` cost
/// O(depth × loops × scope) (#22424 review).
#[derive(Default)]
struct Scope {
    /// Binder names as written: what a bare value may read.
    written: HashSet<String>,
    /// Binder names as emitters bind them (camelCase-first-lower): what an
    /// expression may read.
    in_expressions: HashSet<String>,
}

/// What one [`Scope::bind`] added, so that it can be taken out again.
#[derive(Default)]
struct Bound {
    written: Vec<String>,
    in_expressions: Vec<String>,
}

impl Scope {
    /// Bring `node`'s `as:` and `index:` into scope, if it is a `For`.
    fn bind(&mut self, node: &LayoutNode) -> Bound {
        let mut added = Bound::default();
        if node.tag != "For" {
            return added;
        }
        for prop in &node.props {
            let ("as" | "index", LayoutPropValue::Keyword(name)) =
                (prop.name.as_str(), &prop.value)
            else {
                continue;
            };
            if self.written.insert(name.clone()) {
                added.written.push(name.clone());
            }
            let bound = to_camel_case_first_lower(name);
            if self.in_expressions.insert(bound.clone()) {
                added.in_expressions.push(bound);
            }
        }
        added
    }

    fn unbind(&mut self, added: Bound) {
        for name in added.written {
            self.written.remove(&name);
        }
        for name in added.in_expressions {
            self.in_expressions.remove(&name);
        }
    }
}

struct NameCheck<'a> {
    component: &'a str,
    /// Every slot, kebab-case and camelCase.
    slot_names: HashSet<String>,
    /// Every slot as emitters bind it, camelCase-first-lower.
    bound_slots: HashSet<String>,
    /// `Tag[part]` / `Tag#n` segments from the root to the node visited,
    /// the call-site path format of the resolver's `SlotBindingMissing`.
    path: Vec<String>,
    /// `UnboundName` errors pushed so far, at most [`MAX_UNBOUND_REPORTS`].
    reported: usize,
    /// Unbound names found past the cap, reported as one count.
    omitted: usize,
    errors: &'a mut Vec<CompileError>,
}

impl NameCheck<'_> {
    /// Whether `word` names a slot: as written, or in camelCase.
    fn is_slot(&self, word: &str) -> bool {
        self.slot_names.contains(word) || self.slot_names.contains(&to_camel_case_first_lower(word))
    }

    /// Visit `node`, the `position`-th child of its parent (`None` for the
    /// root), with `scope` holding the `For` bindings in scope.
    fn visit(&mut self, node: &LayoutNode, position: Option<usize>, scope: &mut Scope) {
        let tag = echo(&node.tag);
        self.path.push(match (&node.part_name, position) {
            (Some(part), _) => format!("{tag}[{}]", echo(part)),
            (None, Some(index)) => format!("{tag}#{}", index + 1),
            (None, None) => tag,
        });

        let control_flow = matches!(node.tag.as_str(), "For" | "If" | "Else");
        let call_site = !is_primitive(&node.tag) || node.is_child_slot_mount();
        for prop in &node.props {
            match &prop.value {
                LayoutPropValue::Keyword(word) if !control_flow && !call_site => {
                    if is_keyword_literal(&node.tag, &prop.name, word)
                        || scope.written.contains(word)
                        || self.is_slot(word)
                    {
                        continue;
                    }
                    self.unbound(&node.tag, &prop.name, word, scope);
                }
                LayoutPropValue::Expr(text) => {
                    self.expression(&node.tag, &prop.name, text, scope);
                }
                _ => {}
            }
        }

        // A `For`'s own props are evaluated outside it; only its children
        // see its `as:` and `index:`.
        let added = scope.bind(node);
        for (index, child) in node.children.iter().enumerate() {
            self.visit(child, Some(index), scope);
        }
        scope.unbind(added);
        self.path.pop();
    }

    /// Resolve every identifier of the expression `text`, the value of
    /// `prop` on a node tagged `tag`.
    fn expression(&mut self, tag: &str, prop: &str, text: &str, scope: &Scope) {
        let tokens = expression_tokens(text);
        let at = |i: usize| tokens.get(i).copied();
        // How many `[` are open. A string anywhere inside one is a member
        // read spelt as an index, however it is reached (`[0 || "x"]`): the
        // grammar has no array literals to make it anything else.
        let mut open = 0usize;
        let mut i = 0;
        while let Some(token) = at(i) {
            i += 1;
            match token {
                ExprToken::Punct('[') => open += 1,
                ExprToken::Punct(']') => open = open.saturating_sub(1),
                ExprToken::Str if open > 0 => self.report(ErrorKind::UnboundName, |check| {
                    format!(
                        "{} indexes with a string literal, which reads a member — no slot or \
                         `For` binding has members",
                        check.site(tag, prop, text, "an index")
                    )
                }),
                ExprToken::Punct('.') => {
                    if let Some(ExprToken::Name(member)) = at(i) {
                        i += 1;
                        self.report(ErrorKind::UnboundName, |check| {
                            format!(
                                "{} cannot be resolved — no slot or `For` binding has members",
                                check.site(tag, prop, text, &format!("member `.{}`", echo(member)))
                            )
                        });
                    }
                }
                ExprToken::Name(word) => match (at(i), at(i + 1)) {
                    // `slot: x`, `emit: x`: prop-value forms, not operands.
                    (Some(ExprToken::Punct(':')), Some(ExprToken::Name(name))) => {
                        i += 2;
                        self.keyword_operand(tag, prop, text, (word, name));
                    }
                    _ => {
                        if !matches!(word, "true" | "false")
                            && !scope.in_expressions.contains(word)
                            && !self.bound_slots.contains(word)
                        {
                            self.unresolved(tag, prop, text, word, scope);
                        }
                    }
                },
                ExprToken::Str | ExprToken::Number | ExprToken::Punct(_) => {}
            }
        }
    }

    /// `word`, read by an expression, is no bound name. Either it is one
    /// spelt differently, and the message says how to write it, or nothing
    /// declares it.
    fn unresolved(&mut self, tag: &str, prop: &str, text: &str, word: &str, scope: &Scope) {
        self.report(ErrorKind::UnboundName, |check| {
            let shown = echo(word);
            let site = check.site(tag, prop, text, &format!("name `{shown}`"));
            let bound = to_camel_case_first_lower(word);
            if scope.in_expressions.contains(&bound) || check.bound_slots.contains(&bound) {
                return format!(
                    "{site} is not the name that is bound — write `{}`: emitters bind the \
                     camelCase form and copy an expression as written",
                    echo(&bound)
                );
            }
            format!(
                "{site} is not bound — no enclosing `For` binds it and {}.mil declares no \
                 slot `{shown}`{}",
                echo(check.component),
                did_you_mean(word, check.bound_slots.iter().chain(&scope.in_expressions)),
            )
        });
    }

    /// The operand `keyword: name` inside an expression. `slot:` and `emit:`
    /// are whole prop values; inside an expression (parentheses included)
    /// an emitter copies them into its output.
    fn keyword_operand(
        &mut self,
        tag: &str,
        prop: &str,
        text: &str,
        (keyword, name): (&str, &str),
    ) {
        self.report(ErrorKind::InvalidPrimitiveUsage, |check| {
            let bound = to_camel_case_first_lower(name);
            let hint = match keyword {
                "slot" if check.bound_slots.contains(&bound) => {
                    format!("; write `{}`", echo(&bound))
                }
                "slot" => did_you_mean(name, &check.bound_slots),
                _ => String::new(),
            };
            let written = format!("`{}: {}`", echo(keyword), echo(name));
            format!(
                "{} cannot be part of an expression — `slot:` and `emit:` are whole prop \
                 values{hint}",
                check.site(tag, prop, text, &written)
            )
        });
    }

    /// Where a finding about an expression is: `` `C` layout: <what> in the
    /// expression `…` of `Tag ( prop: … )` at Path ``.
    fn site(&self, tag: &str, prop: &str, text: &str, what: &str) -> String {
        format!(
            "`{}` layout: {what} in the expression `{}` of `{} ( {}: … )` at {}",
            echo(self.component),
            printable(&echo(text)),
            echo(tag),
            echo(prop),
            self.path.join(" > "),
        )
    }

    /// Push one finding, or only count it once the cap is reached: the
    /// message is not even built then.
    fn report(&mut self, kind: ErrorKind, message: impl FnOnce(&Self) -> String) {
        if self.reported >= MAX_UNBOUND_REPORTS {
            self.omitted += 1;
            return;
        }
        self.reported += 1;
        let message = message(self);
        self.errors.push(CompileError { kind, message });
    }

    fn unbound(&mut self, tag: &str, prop: &str, word: &str, scope: &Scope) {
        self.report(ErrorKind::UnboundName, |check| {
            let suggestion = did_you_mean(word, check.slot_names.iter().chain(&scope.written));
            let component = echo(check.component);
            let (tag, prop, word) = (echo(tag), echo(prop), echo(word));
            format!(
                "`{component}` layout: bare name `{word}` in `{tag} ( {prop}: {word} )` at {path} \
                 is not bound — no enclosing `For` binds it and {component}.mil declares no slot \
                 `{word}`. Declare `slot {word} : …` in {component}.mil, bind it with \
                 `For ( …, as: {word} )`, or quote it as a string literal \"{word}\"{suggestion}",
                path = check.path.join(" > "),
            )
        });
    }
}

/// `text` with unprintable characters escaped, control and bidirectional
/// formatting ones alike: an expression holds string literals, which may
/// carry any character but a newline, and a diagnostic must stay one line
/// that cannot drive or reorder a terminal (CWE-117). A backtick is escaped
/// too, so that a string cannot close the quoted span the message puts it
/// in. Quotes and backslashes are left as written.
fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '`' {
            out.extend(c.escape_unicode());
        } else if matches!(c, '"' | '\'' | '\\') {
            out.push(c);
        } else {
            out.extend(c.escape_debug());
        }
    }
    out
}

/// One token of expression text, as far as name resolution needs it.
#[derive(Clone, Copy)]
enum ExprToken<'a> {
    Name(&'a str),
    Number,
    Str,
    Punct(char),
}

/// Split expression text into tokens, dropping whitespace.
///
/// This mirrors `moslayout.tokens`: a NAME is letters and digits with `-`
/// joining two parts (`selected-index`; there is no subtraction), and a
/// NUMBER owns its decimal point, so `1.5` is not a member read. It does not
/// call [`tokenize`], because the inliner can write text the lexer refuses (a
/// negative number bound into a callee expression). Any input is read; an
/// unterminated string runs to the end.
fn expression_tokens(text: &str) -> Vec<ExprToken<'_>> {
    let bytes = text.as_bytes();
    let part = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        let start = i;
        i += c.len_utf8();
        if c == '"' {
            let mut escaped = false;
            while let Some(c) = text[i..].chars().next() {
                i += c.len_utf8();
                match c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    '"' => break,
                    _ => {}
                }
            }
            out.push(ExprToken::Str);
        } else if c.is_ascii_alphabetic() || c == '_' {
            while i < bytes.len()
                && (part(bytes[i])
                    || (bytes[i] == b'-'
                        && bytes.get(i + 1).is_some_and(|b| b.is_ascii_alphabetic())))
            {
                i += 1;
            }
            out.push(ExprToken::Name(&text[start..i]));
        } else if c.is_ascii_digit() {
            while i < bytes.len()
                && (bytes[i].is_ascii_digit()
                    || (bytes[i] == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)))
            {
                i += 1;
            }
            out.push(ExprToken::Number);
        } else if !c.is_whitespace() {
            out.push(ExprToken::Punct(c));
        }
    }
    out
}

/// Longest word, and most candidates, a suggestion is sought for: the
/// distance table is quadratic in text a layout's author chose.
const MAX_SUGGESTED_FROM: usize = 64;
const MAX_CANDIDATES: usize = 200;

/// `; did you mean `x`?` for the candidate within `max(1, length / 3)` edits
/// of `word`, or nothing. Ties go to the first in string order, so the
/// message does not depend on hash order.
///
/// No crate this one already depends on offers an edit distance, so it is
/// here: optimal string alignment, in which a swap of neighbours (`titel`)
/// is one edit.
fn did_you_mean<'a>(word: &str, candidates: impl IntoIterator<Item = &'a String>) -> String {
    let written: Vec<char> = word.chars().take(MAX_SUGGESTED_FROM + 1).collect();
    let candidates: Vec<&String> = candidates.into_iter().take(MAX_CANDIDATES + 1).collect();
    if written.len() > MAX_SUGGESTED_FROM || candidates.len() > MAX_CANDIDATES {
        return String::new();
    }
    let allowed = (written.len() / 3).max(1);
    candidates
        .into_iter()
        .filter(|c| c.len() <= MAX_SUGGESTED_FROM && c.as_str() != word)
        .map(|c| (edit_distance(&written, c), c))
        .filter(|(edits, _)| *edits <= allowed)
        .min()
        .map(|(_, c)| format!("; did you mean `{c}`?"))
        .unwrap_or_default()
}

/// Optimal string alignment distance, keeping three rows of the usual table.
fn edit_distance(a: &[char], b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut before_last = vec![0; b.len() + 1];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let substitute = last[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            row[j] = substitute.min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before_last[j - 2] + 1);
            }
        }
        before_last = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

/// `display-name` → `displayName`: the camelCase form the emitters give a
/// kebab-case name, and the second spelling the resolver accepts for a slot.
/// A copy of `mosaic-package-resolver`'s helper of the same name, which this
/// crate cannot depend on (the resolver depends on it).
fn to_camel_case_first_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cap_next = false;
    let mut first = true;
    for ch in s.chars() {
        if ch == '-' {
            cap_next = true;
            continue;
        }
        if first {
            out.push(ch.to_ascii_lowercase());
            first = false;
        } else if cap_next {
            out.push(ch.to_ascii_uppercase());
            cap_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

// ===========================================================================
// U29-G2 — `If` / `Else` meta-primitive validation
// ===========================================================================
//
// Per UI29 §3.2:
//
//   If ( when: <expr> ) { ...then-children... }
//   Else { ...else-children... }            // optional, must follow an If
//
// Until U29-G3 lands, `when:` accepts a single SlotRef (a boolean-typed
// slot). Once `expr` arrives, `when: <expr>` will accept the full
// boolean-expression grammar; the existing tests will still pass because
// a single `slot: x` reference is a valid trivial `expr`.
//
// `Else` exists as a separate primitive (rather than nested syntax under
// If) so the grammar didn't have to grow a new production. The orphan
// check — Else must immediately follow an If — runs in the parent's
// child-walk loop because the prev-sibling relation is needed.
//
// Neither `If` nor `Else` may carry a part_name; like `For`, they have no
// visual surface of their own.
fn validate_if_node(node: &LayoutNode, errors: &mut Vec<CompileError>) {
    if let Some(part) = &node.part_name {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: format!(
                "`If` is a control-flow primitive and cannot declare a part name (got '{}'); \
                 style its children instead",
                part
            ),
        });
    }

    let mut saw_when = false;
    for prop in &node.props {
        match prop.name.as_str() {
            "when" => {
                saw_when = true;
                // U29-G3 broadened the accepted shape: a boolean slot ref
                // (`when: slot: editing`) OR any expression (`when: r == editRow`,
                // `when: editing && !readonly`, `when: !disabled`). Bare NAME
                // values (parsed as `Keyword(...)`) are still rejected — those
                // mean a name in the *property-value enum* sense (`row`,
                // `true`, `false`, `center`), not a bound-name reference.
                // Once scoping (UI29 §3.4) is implemented we can let those in
                // too, but for now require either a slot ref or an explicit
                // expression with at least one operator / `.` / `[]` / `(`.
                if !matches!(
                    prop.value,
                    LayoutPropValue::SlotRef(_) | LayoutPropValue::Expr(_)
                ) {
                    errors.push(CompileError {
                        kind: ErrorKind::InvalidPrimitiveUsage,
                        message: "`If` prop `when:` must be a slot reference or expression \
                             (e.g. `when: slot: editing` or `when: r == editRow`)"
                            .to_string(),
                    });
                }
            }
            other => {
                errors.push(CompileError {
                    kind: ErrorKind::InvalidPrimitiveUsage,
                    message: format!(
                        "`If` does not accept prop `{}`; allowed props are `when:` only",
                        other
                    ),
                });
            }
        }
    }

    if !saw_when {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: "`If` is missing required prop `when:` (the boolean slot to branch on)"
                .to_string(),
        });
    }
}

fn validate_else_node(node: &LayoutNode, errors: &mut Vec<CompileError>) {
    if let Some(part) = &node.part_name {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: format!(
                "`Else` is a control-flow primitive and cannot declare a part name (got '{}')",
                part
            ),
        });
    }
    if !node.props.is_empty() {
        errors.push(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: format!(
                "`Else` does not accept any props (got {})",
                node.props.len()
            ),
        });
    }
    // Orphan check (Else must follow an If sibling) runs in the parent's
    // child-walk loop in `validate_node` because that's where the prev-
    // sibling relation is observable.
}

// ===========================================================================
// Full compile pipeline
// ===========================================================================

/// Compile a `.mll` source file into a `CompileOutput`.
///
/// `interface_json` is the descriptor JSON produced by `mosmodel_compiler`.
/// Pass `None` to skip interface validation.
///
/// # Errors
///
/// Returns `Err(Vec<CompileError>)` if tokenization, parsing, analysis, or
/// validation fails.
///
/// # Example
///
/// ```no_run
/// use moslayout_compiler::compile;
///
/// let src = r#"
///   layout Grid {
///     Column [ root ] {
///       Grid [ cell-grid ] (
///         headers: slot: column-headers ,
///         rows:    slot: viewport-rows
///       )
///     }
///   }
/// "#;
///
/// let result = compile(src, None).unwrap();
/// println!("Component: {}", result.def.component_name);
/// println!("Parts: {:?}", result.parts);
/// ```
pub fn compile(
    source: &str,
    interface_json: Option<&str>,
) -> Result<CompileOutput, Vec<CompileError>> {
    // Parse.
    let ast = parse_layout(source).map_err(|e| {
        vec![CompileError {
            kind: ErrorKind::InternalError,
            message: e,
        }]
    })?;

    // Analyze.
    let def = analyze(&ast).map_err(|e| vec![e])?;

    // Validate.
    let parts = validate(&def, interface_json)?;

    // Emit part map JSON.
    let part_map_json = emit_part_map_json(&def.component_name, &parts);

    Ok(CompileOutput {
        def,
        parts,
        part_map_json,
    })
}

// ===========================================================================
// Part map JSON emitter
// ===========================================================================

/// Serialize the part map to JSON (consumed by mosstyle-compiler).
///
/// ```json
/// {
///   "component": "Grid",
///   "parts": [
///     { "name": "root",      "primitive": "Column" },
///     { "name": "cell-grid", "primitive": "Grid"   }
///   ]
/// }
/// ```
pub fn emit_part_map_json(component_name: &str, parts: &[PartEntry]) -> String {
    // Use serde_json so that component_name, part names, and primitive names
    // are always properly escaped — preventing JSON injection if any value
    // were to contain '"' or '\' (e.g. from a future grammar extension or
    // direct API call with arbitrary input).
    //
    // PartEntry already derives Serialize, so this is zero extra boilerplate.
    let json = serde_json::json!({
        "component": component_name,
        "parts": parts,
    });
    serde_json::to_string_pretty(&json)
        .unwrap_or_else(|e| format!("{{\"error\": \"serialisation failed: {e}\"}}"))
}

// ===========================================================================
// AST walking helpers
// ===========================================================================

/// Find the first node with the given `rule_name` anywhere in the AST (DFS).
fn find_rule<'a>(node: &'a GrammarASTNode, rule: &str) -> Option<&'a GrammarASTNode> {
    if node.rule_name == rule {
        return Some(node);
    }
    for child in &node.children {
        if let ASTNodeOrToken::Node(n) = child {
            if let Some(found) = find_rule(n, rule) {
                return Some(found);
            }
        }
    }
    None
}

/// Extract the component name from a `layout_def` AST node.
///
/// layout_def = KEYWORD("layout") NAME LBRACE { node } RBRACE
/// The NAME immediately after the KEYWORD is the component name.
fn extract_layout_name(layout_def: &GrammarASTNode) -> Result<String, CompileError> {
    let mut saw_keyword = false;
    for child in &layout_def.children {
        if let ASTNodeOrToken::Token(t) = child {
            if t.type_ == TokenType::Keyword && t.value == "layout" {
                saw_keyword = true;
            } else if saw_keyword && t.type_ == TokenType::Name {
                return Ok(t.value.clone());
            }
        }
    }
    Err(CompileError {
        kind: ErrorKind::InternalError,
        message: "Could not extract component name from layout_def".to_string(),
    })
}

/// Extract all top-level `node` child rules from a `layout_def`.
///
/// The `{ node }` repetition inside `layout_def` creates a sequence of `node`
/// ASTNodes as direct children of `layout_def`.
fn extract_child_nodes(layout_def: &GrammarASTNode) -> Result<Vec<LayoutNode>, CompileError> {
    let mut nodes = Vec::new();
    for child in &layout_def.children {
        if let ASTNodeOrToken::Node(n) = child {
            if n.rule_name == "node" {
                nodes.push(analyze_node(n)?);
            }
        }
    }
    Ok(nodes)
}

/// Analyze a `node` AST node into a `LayoutNode`.
///
/// Grammar (UI34): `node = qualified_name [ part_name ] [ LPAREN prop_list RPAREN ] [ LBRACE { node } RBRACE ]`
///
/// where `qualified_name = NAME | KEYWORD(pkg) DOUBLE_COLON NAME DOUBLE_COLON NAME`.
///
/// The children of a `node` ASTNode contain (in order):
/// - ASTNode("qualified_name")            — the type-name reference (always present)
/// - ASTNode("part_name")                 — optional
/// - Token(LPAREN), ASTNode("prop_list"), Token(RPAREN)  — optional
/// - Token(LBRACE), ASTNode("node")*, Token(RBRACE)      — optional
fn analyze_node(node_ast: &GrammarASTNode) -> Result<LayoutNode, CompileError> {
    let children = &node_ast.children;
    let mut idx = 0;

    if let Some(ASTNodeOrToken::Node(mount)) = children.first() {
        if mount.rule_name == "child_slot_mount" {
            return analyze_child_slot_mount(mount);
        }
    }

    // ── TAG ──────────────────────────────────────────────────────────────────
    // First child must be the `qualified_name` AST node (UI34).  It either
    // wraps a single NAME token (legacy form) or a five-token sequence
    // `KEYWORD(pkg) :: NAME :: NAME` (qualified form).  We encode the
    // qualified form into the tag string verbatim (`"pkg::P::C"`); see the
    // doc-comment on [`LayoutNode::tag`].
    let tag = match children.get(idx) {
        Some(ASTNodeOrToken::Node(n)) if n.rule_name == "qualified_name" => {
            idx += 1;
            extract_qualified_name(n)?
        }
        // Fallback for the (currently impossible) case where the grammar
        // hands us a bare NAME token at the head of `node`.  Treating it
        // as an unqualified tag keeps the analyzer robust to grammar
        // evolution without silently producing the wrong AST.
        Some(ASTNodeOrToken::Token(t)) if t.type_ == TokenType::Name => {
            idx += 1;
            t.value.clone()
        }
        _ => {
            return Err(CompileError {
                kind: ErrorKind::InternalError,
                message: format!(
                    "Expected qualified_name AST node at start of node, got {:?}",
                    children.first()
                ),
            });
        }
    };

    // ── PART NAME (optional) ────────────────────────────────────────────────
    let part_name = if let Some(ASTNodeOrToken::Node(n)) = children.get(idx) {
        if n.rule_name == "part_name" {
            idx += 1;
            Some(extract_part_name(n)?)
        } else {
            None
        }
    } else {
        None
    };

    // ── PROPS (optional) ────────────────────────────────────────────────────
    // Signals: Token(LPAREN) at current position.
    let props = if matches!(children.get(idx), Some(ASTNodeOrToken::Token(t)) if t.value == "(") {
        idx += 1; // skip LPAREN
        let prop_list_node = match children.get(idx) {
            Some(ASTNodeOrToken::Node(n)) if n.rule_name == "prop_list" => {
                idx += 1;
                n
            }
            _ => {
                return Err(CompileError {
                    kind: ErrorKind::InternalError,
                    message: "Expected prop_list after LPAREN in node".to_string(),
                });
            }
        };
        let props = extract_prop_list(prop_list_node)?;
        // Skip RPAREN.
        if matches!(children.get(idx), Some(ASTNodeOrToken::Token(t)) if t.value == ")") {
            idx += 1;
        }
        props
    } else {
        Vec::new()
    };

    // ── CHILDREN (optional) ─────────────────────────────────────────────────
    // Signals: Token(LBRACE) at current position.
    let child_nodes = if matches!(children.get(idx), Some(ASTNodeOrToken::Token(t)) if t.value == "{")
    {
        idx += 1; // skip LBRACE
        let mut nodes = Vec::new();
        while let Some(child) = children.get(idx) {
            match child {
                ASTNodeOrToken::Node(n) if n.rule_name == "node" => {
                    nodes.push(analyze_node(n)?);
                    idx += 1;
                }
                ASTNodeOrToken::Token(t) if t.value == "}" => {
                    // RBRACE closes the child block; `idx` is not read after
                    // the loop, so no need to advance it here.
                    break;
                }
                _ => {
                    idx += 1; // skip unexpected (RBRACE usually)
                }
            }
        }
        nodes
    } else {
        Vec::new()
    };

    Ok(LayoutNode {
        tag,
        part_name,
        props,
        children: child_nodes,
    })
}

fn analyze_child_slot_mount(mount: &GrammarASTNode) -> Result<LayoutNode, CompileError> {
    let tokens = mount
        .children
        .iter()
        .filter_map(|child| match child {
            ASTNodeOrToken::Token(token) => Some(token),
            _ => None,
        })
        .collect::<Vec<_>>();
    let keyword = tokens.first().map(|token| token.value.as_str());
    let name = tokens
        .iter()
        .find(|token| token.type_ == TokenType::Name)
        .map(|token| token.value.clone());
    if keyword != Some("slot") || name.is_none() {
        return Err(CompileError {
            kind: ErrorKind::InvalidPrimitiveUsage,
            message: "child position accepts only `slot: <node-slot-name>`".to_string(),
        });
    }

    Ok(LayoutNode {
        tag: CHILD_SLOT_MOUNT_TAG.to_string(),
        part_name: None,
        props: vec![LayoutProp {
            name: "slot".to_string(),
            value: LayoutPropValue::SlotRef(name.unwrap()),
        }],
        children: Vec::new(),
    })
}

/// Extract a node's type-name from a `qualified_name` AST node (UI34).
///
/// Grammar:
///     qualified_name = NAME
///                    | KEYWORD(pkg) DOUBLE_COLON NAME DOUBLE_COLON NAME
///
/// Unqualified form returns the single NAME verbatim (`"Grid"`).  Qualified
/// form returns the canonical source-syntax string (`"pkg::P::C"`) — see
/// the doc-comment on [`LayoutNode::tag`] for the rationale.  Storing the
/// reference encoded into the existing `tag` field keeps the ≈ 350 in-repo
/// `LayoutNode { … }` literal constructions in emitter test code compiling
/// unchanged (UI34 §4.1).
fn extract_qualified_name(qn_ast: &GrammarASTNode) -> Result<String, CompileError> {
    // Walk the children.  We accept either:
    //   • A single NAME token → unqualified.
    //   • A KEYWORD(pkg) followed by `::`, NAME, `::`, NAME → qualified.
    // Anything else is an InternalError because the grammar should never
    // produce a `qualified_name` of a different shape.
    let children = &qn_ast.children;

    // Unqualified shape — single NAME token.
    if children.len() == 1 {
        if let Some(ASTNodeOrToken::Token(t)) = children.first() {
            if t.type_ == TokenType::Name {
                return Ok(t.value.clone());
            }
        }
    }

    // Qualified shape — `pkg :: P :: C` is exactly five tokens.
    if children.len() == 5 {
        // We don't need to inspect each token's `type_` exhaustively
        // (the grammar already constrained the shape).  Pull the raw
        // string values and re-glue them with `::`.
        let parts: Vec<&str> = children
            .iter()
            .filter_map(|c| match c {
                ASTNodeOrToken::Token(t) => Some(t.value.as_str()),
                _ => None,
            })
            .collect();
        if parts.len() == 5 && parts[1] == "::" && parts[3] == "::" {
            // The result string is `pkg::P::C` — the verbatim source
            // syntax the author wrote.  Storing the canonical form
            // means a future round-trip emitter can reconstitute the
            // original `.mll` text without consulting any side table.
            return Ok(format!("{}::{}::{}", parts[0], parts[2], parts[4]));
        }
    }

    Err(CompileError {
        kind: ErrorKind::InternalError,
        message: format!(
            "Could not extract qualified_name (got {} children)",
            children.len()
        ),
    })
}

/// Extract the part name from a `part_name` AST node.
///
/// Grammar: `part_name = LBRACKET NAME RBRACKET`
fn extract_part_name(part_name_ast: &GrammarASTNode) -> Result<String, CompileError> {
    for child in &part_name_ast.children {
        if let ASTNodeOrToken::Token(t) = child {
            if t.type_ == TokenType::Name {
                return Ok(t.value.clone());
            }
        }
    }
    Err(CompileError {
        kind: ErrorKind::InternalError,
        message: "Could not extract name from part_name node".to_string(),
    })
}

/// Extract all props from a `prop_list` AST node.
///
/// Grammar: `prop_list = prop { COMMA prop }`
fn extract_prop_list(prop_list_ast: &GrammarASTNode) -> Result<Vec<LayoutProp>, CompileError> {
    let mut props = Vec::new();
    for child in &prop_list_ast.children {
        match child {
            ASTNodeOrToken::Node(n) if n.rule_name == "prop" => {
                props.push(extract_prop(n)?);
            }
            // COMMA tokens are structural noise — skip.
            _ => {}
        }
    }
    Ok(props)
}

/// Extract a single `prop` from a `prop` AST node.
///
/// The grammar supports two alternatives:
///
/// **Named form** — `NAME COLON prop_value`
///
/// ```text
/// direction: row
/// headers:   slot: column-headers
/// grow:      1.5
/// ```
///
/// **Shorthand form** — `KEYWORD COLON NAME`
///
/// ```text
/// slot: label         →  prop name = "slot",  value = SlotRef("label")
/// emit: onNavigate    →  prop name = "emit",  value = EmitRef("onNavigate")
/// ```
///
/// The shorthand is sugar for single-slot leaf nodes (Text, Image) where
/// the binding target is unambiguous and writing `content: slot: label` is
/// unnecessarily verbose.
fn extract_prop(prop_ast: &GrammarASTNode) -> Result<LayoutProp, CompileError> {
    let children = &prop_ast.children;

    // ── Shorthand detection ─────────────────────────────────────────────────
    // If the first token is a KEYWORD (slot/emit), this is the shorthand form.
    // Children: Token(KEYWORD) Token(COLON) Token(NAME)
    if let Some(ASTNodeOrToken::Token(first)) = children.first() {
        if first.type_ == TokenType::Keyword {
            // Shorthand: KEYWORD COLON NAME
            // Prop name is the keyword itself ("slot" or "emit").
            // Prop value is derived from the NAME token that follows.
            let prop_name = first.value.clone();
            let slot_name = children
                .iter()
                .filter_map(|c| {
                    if let ASTNodeOrToken::Token(t) = c {
                        if t.type_ == TokenType::Name {
                            Some(t.value.clone())
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
                .next()
                .ok_or_else(|| CompileError {
                    kind: ErrorKind::InternalError,
                    message: format!("Shorthand prop '{}:' missing target name", prop_name),
                })?;

            let value = if prop_name == "slot" {
                LayoutPropValue::SlotRef(slot_name)
            } else if prop_name == "emit" {
                LayoutPropValue::EmitRef(slot_name)
            } else {
                return Err(CompileError {
                    kind: ErrorKind::InternalError,
                    message: format!(
                        "Unknown shorthand keyword '{}' (expected 'slot' or 'emit')",
                        prop_name
                    ),
                });
            };

            return Ok(LayoutProp {
                name: prop_name,
                value,
            });
        }
    }

    // ── Named form ──────────────────────────────────────────────────────────
    // Children: Token(NAME) Token(COLON) ASTNode("prop_value")
    let mut name: Option<String> = None;
    let mut value: Option<LayoutPropValue> = None;

    for child in children {
        match child {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name && name.is_none() => {
                name = Some(t.value.clone());
            }
            ASTNodeOrToken::Token(t) if t.value == ":" => {}
            ASTNodeOrToken::Node(n) if n.rule_name == "prop_value" => {
                value = Some(extract_prop_value(n)?);
            }
            _ => {}
        }
    }

    Ok(LayoutProp {
        name: name.ok_or_else(|| CompileError {
            kind: ErrorKind::InternalError,
            message: "prop missing name".to_string(),
        })?,
        value: value.ok_or_else(|| CompileError {
            kind: ErrorKind::InternalError,
            message: "prop missing value".to_string(),
        })?,
    })
}

/// Extract a `prop_value` from its AST node.
///
/// # Grammar context (UI29 §3.3, U29-G3)
///
/// `prop_value` is now an expression — `prop_value = expr` — and `expr`
/// reaches down through `or_expr → and_expr → eq_expr → rel_expr → unary
/// → postfix → primary`. A `primary` is one of:
///
/// * `KEYWORD COLON NAME` — slot/emit binding
/// * `NAME`               — keyword value (`row`, `true`, `center`)
/// * `NUMBER`             — numeric literal
/// * `STRING`             — quoted string literal
/// * `LPAREN expr RPAREN` — parenthesised sub-expression
///
/// # Strategy
///
/// We start at `prop_value` and descend through any chain of single-child
/// rule references. If we land at a `primary` whose only content is one of
/// the four legacy forms, we emit the same variant as pre-G3 — `SlotRef`,
/// `EmitRef`, `Keyword`, `Number`, or `String`. That keeps every G1/G2
/// test and every downstream backend (mosaic-emit-react, mosaic-vm, etc.)
/// working unchanged.
///
/// If anywhere along the descent we hit a node whose body is *more* than
/// a single rule reference (i.e. it actually used an operator: `||`,
/// `&&`, `==`, `!=`, comparison, `!`, postfix `.` / `[]`, or parenthesised
/// grouping), we treat the value as an opaque expression and emit
/// `Expr(text)`, where `text` is the reconstructed source substring
/// (tokens joined with spaces).
fn extract_prop_value(pv_ast: &GrammarASTNode) -> Result<LayoutPropValue, CompileError> {
    // ── Descend the chain rules (prop_value → expr → or_expr → and_expr →
    //    eq_expr → rel_expr → unary → postfix) while each level has exactly
    //    one structural child (a single nested rule node). Stop when we
    //    either reach `primary` or hit a node that carries an actual operator.
    let mut cur = pv_ast;
    loop {
        // A node is "transparent" when its only child is one nested rule node.
        // That happens for `prop_value`, `expr`, and for any of the precedence
        // wrappers whose RHS produced no operator at this level.
        if cur.children.len() == 1 {
            if let ASTNodeOrToken::Node(inner) = &cur.children[0] {
                cur = inner;
                continue;
            }
        }
        break;
    }

    // ── If we're at `primary`, try the four legacy shapes first. The
    //    primary rule's children are direct token references (no nesting),
    //    except for the parenthesised form which contains an `expr` child.
    if cur.rule_name == "primary" {
        match cur.children.as_slice() {
            // KEYWORD COLON NAME — slot: column-headers OR emit: onNavigate
            [ASTNodeOrToken::Token(kw), ASTNodeOrToken::Token(_colon), ASTNodeOrToken::Token(name_tok)]
                if kw.type_ == TokenType::Keyword =>
            {
                let ref_name = name_tok.value.clone();
                if kw.value == "slot" {
                    return Ok(LayoutPropValue::SlotRef(ref_name));
                } else if kw.value == "emit" {
                    return Ok(LayoutPropValue::EmitRef(ref_name));
                } else {
                    return Err(CompileError {
                        kind: ErrorKind::InternalError,
                        message: format!(
                            "Unknown binding keyword '{}' in primary (expected 'slot' or 'emit')",
                            kw.value
                        ),
                    });
                }
            }
            // NAME — keyword value: row, column, true, false, center, …
            [ASTNodeOrToken::Token(t)] if t.type_ == TokenType::Name => {
                return Ok(LayoutPropValue::Keyword(t.value.clone()));
            }
            // NUMBER — numeric value: 1.5, 0, 2
            [ASTNodeOrToken::Token(t)] if t.type_ == TokenType::Number => {
                let n = t.value.parse::<f64>().map_err(|_| CompileError {
                    kind: ErrorKind::InternalError,
                    message: format!("Invalid number literal '{}'", t.value),
                })?;
                return Ok(LayoutPropValue::Number(n));
            }
            // STRING — quoted literal: "Enter formula", "system-ui", …
            [ASTNodeOrToken::Token(t)] if t.type_ == TokenType::String => {
                return Ok(LayoutPropValue::String(unescape_string_literal(&t.value)?));
            }
            // LPAREN expr RPAREN — parenthesised expression. Fall through to
            // the expression-reconstruction path below; even `(x)` carries
            // meaningful grouping semantics worth preserving as `Expr`.
            _ => {}
        }
    }

    // ── Otherwise reconstruct the source substring from the tokens under
    //    this subtree. The grammar guarantees this only happens when the
    //    author actually wrote an operator, member access, index access,
    //    or grouping — i.e. when they meant an expression.
    let text = reconstruct_expr_text(pv_ast);
    Ok(LayoutPropValue::Expr(text))
}

/// Flatten an AST subtree to its underlying source-token string.
///
/// Tokens are joined with single spaces. This is lossy with respect to the
/// original formatting but preserves every token, which is what the backend
/// needs to re-parse the expression. A future PR can replace this with a
/// proper typed expression AST.
fn reconstruct_expr_text(node: &GrammarASTNode) -> String {
    let mut parts: Vec<String> = Vec::new();
    collect_tokens(node, &mut parts);
    parts.join(" ")
}

fn collect_tokens(node: &GrammarASTNode, out: &mut Vec<String>) {
    for child in &node.children {
        match child {
            ASTNodeOrToken::Token(t) => out.push(token_source_text(t)),
            ASTNodeOrToken::Node(n) => collect_tokens(n, out),
        }
    }
}

/// A token's text as it must appear in *reconstructed source*.
///
/// For every token type but one this is just the token's value. The exception is
/// `String`: the lexer strips a string literal's surrounding quotes and resolves its
/// escapes before storing the value (see `TokenType::String`), so pushing that value
/// verbatim silently rewrites the author's expression —
///
/// ```text
/// ( status == "done" )   reconstructs as   status == done
/// ```
///
/// — turning a string comparison into a comparison against an undefined identifier.
/// Re-quoting restores the author's meaning. It also means a string's contents can no
/// longer contribute structural characters (`}`, `,`, a bare quote) to the emitted
/// source, which is what kept expression text from being able to break out of the
/// construct it was interpolated into. See `code/specs/UI36-data-driven-sizing.md` §6.
fn token_source_text(t: &Token) -> String {
    if t.type_ != TokenType::String {
        return t.value.clone();
    }
    let mut out = String::with_capacity(t.value.len() + 2);
    out.push('"');
    for c in t.value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Resolve the standard `\`-escapes (`\n`, `\t`, `\\`, `\"`, `\r`, `\0`)
/// in a STRING token's value. The lexer has already stripped the
/// surrounding double quotes for us, so this function operates on the
/// inner text only. Any other `\x` sequence is preserved literally — the
/// grammar's STRING regex already rejects unescaped newlines and
/// unmatched quotes, so this function only needs to handle the
/// well-formed cases.
fn unescape_string_literal(raw: &str) -> Result<String, CompileError> {
    // Defensive: if a future lexer change starts shipping quotes, strip them.
    let inner: &str = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw);

    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('0') => out.push('\0'),
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some(other) => {
                    // Preserve unknown escapes verbatim (e.g. `\u` follow-up
                    // could land later as a separate feature).
                    out.push('\\');
                    out.push(other);
                }
                None => {
                    return Err(CompileError {
                        kind: ErrorKind::InternalError,
                        message: format!("Trailing backslash in string literal {:?}", raw),
                    });
                }
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

// ===========================================================================
// Interface descriptor parsing (for validation)
// ===========================================================================

/// Read the slot and emit names from an interface descriptor.
///
/// The descriptor is `mosmodel_compiler::compile().descriptor_json`: the
/// serde form of `MosmodelComponent`. It is read into the typed shape below,
/// not poked at through `serde_json::Value`, so the hand-off fails closed
/// (#22282, UI14 §9 `MalformedInterface`):
///
/// | document                          | `Value` poking (before) | typed (now) |
/// |-----------------------------------|-------------------------|-------------|
/// | not JSON, truncated, BOM          | empty sets              | error       |
/// | `slots` or `emits` missing        | empty set               | error       |
/// | a slot without a string `name`    | that slot skipped       | error       |
/// | `slots` given twice               | last copy wins          | error       |
/// | extra keys (`component`, …)       | ignored                 | ignored     |
///
/// Only the names and the `node` / `list<node>` kinds are needed here, so
/// `type` is kept as a raw value and classified below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InterfaceSlotKind {
    Node,
    NodeList,
    Other,
}

#[derive(Deserialize)]
struct InterfaceDoc {
    slots: Vec<InterfaceSlotDoc>,
    emits: Vec<InterfaceEmitDoc>,
}

#[derive(Deserialize)]
struct InterfaceSlotDoc {
    name: String,
    #[serde(rename = "type")]
    slot_type: serde_json::Value,
}

#[derive(Deserialize)]
struct InterfaceEmitDoc {
    name: String,
}

type InterfaceSets = (
    HashSet<String>,
    HashSet<String>,
    HashMap<String, InterfaceSlotKind>,
);

fn parse_interface_sets(json: &str) -> Result<InterfaceSets, String> {
    let doc: InterfaceDoc = serde_json::from_str(json).map_err(|error| {
        format!(
            "MalformedInterface: the interface descriptor is not a valid mosmodel \
             descriptor ({}); refusing to validate against it",
            bounded_serde_error(&error)
        )
    })?;
    let mut slots = HashSet::new();
    let mut slot_kinds = HashMap::new();
    for slot in doc.slots {
        let kind = match &slot.slot_type {
            serde_json::Value::String(value) if value == "node" => InterfaceSlotKind::Node,
            serde_json::Value::Object(value)
                if value.get("list") == Some(&serde_json::Value::String("node".into())) =>
            {
                InterfaceSlotKind::NodeList
            }
            _ => InterfaceSlotKind::Other,
        };
        slot_kinds.insert(slot.name.clone(), kind);
        slots.insert(slot.name);
    }
    let emits = doc.emits.into_iter().map(|emit| emit.name).collect();
    Ok((slots, emits, slot_kinds))
}

/// serde's message for a hand-off error, safe to put in a diagnostic.
///
/// serde can quote the offending input (`invalid type: string "…"`), and
/// the input may be huge or hold control characters. So the message is cut
/// to 160 characters and printed with `{:?}`: one bounded line that cannot
/// forge another (CWE-117).
pub(crate) fn bounded_serde_error(error: &serde_json::Error) -> String {
    let text = error.to_string();
    let cut: String = text.chars().take(160).collect();
    if cut.len() < text.len() {
        format!("{cut:?}…")
    } else {
        format!("{cut:?}")
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod host_navigation_split_tests {
    use super::*;

    fn layout(children: &str) -> String {
        format!(
            "layout Shell {{\n  HostNavigationSplit [ shell ] ( pane-title : \"Projects\" ) {{\n{children}  }}\n}}\n"
        )
    }

    /// UI29-6 §4.1: the pane and the detail are the two children, in order.
    #[test]
    fn two_children_compile() {
        let source = layout("    Column [ pane ] { }\n    Column [ detail ] { }\n");
        let out = compile(&source, None).expect("a pane and a detail must compile");
        assert_eq!(out.def.root.tag, "HostNavigationSplit");
        assert_eq!(out.def.root.children.len(), 2);
    }

    /// UI29-6 §4.1: the pane must be named. Without this the primitive
    /// lowers to a landmark a screen reader announces as nothing at all.
    #[test]
    fn a_pane_without_a_title_is_refused() {
        let source = "layout Shell {\n  HostNavigationSplit [ shell ] {\n    Column [ pane ] { }\n    Column [ detail ] { }\n  }\n}\n";
        let errors = compile(source, None).expect_err("an unnamed pane must not compile");
        assert!(
            errors.iter().any(|error| {
                error.kind == ErrorKind::InvalidPrimitiveUsage
                    && error.message.contains("requires `pane-title`")
            }),
            "the refusal must name the missing prop, got {errors:?}"
        );
    }

    /// A different count is refused, not silently lowered: a one-child split
    /// would render a pane with nothing beside it on every backend, and the
    /// author's intent is unrecoverable by then.
    #[test]
    fn any_other_child_count_is_refused_by_name() {
        for (children, count) in [
            ("", 0),
            ("    Column [ pane ] { }\n", 1),
            (
                "    Column [ pane ] { }\n    Column [ detail ] { }\n    Column [ extra ] { }\n",
                3,
            ),
        ] {
            let errors =
                compile(&layout(children), None).expect_err("only two children may compile");
            let named = errors.iter().find(|error| {
                error.kind == ErrorKind::InvalidPrimitiveUsage
                    && error
                        .message
                        .contains("HostNavigationSplit takes exactly two children")
            });
            let error = named.unwrap_or_else(|| {
                panic!("{count} children must be refused by name, got {errors:?}")
            });
            assert!(
                error.message.contains(&format!("got {count}")),
                "the refusal must say what it found: {}",
                error.message
            );
        }
    }
}

#[cfg(test)]
mod tests {

    // ---- UI61: a scroll viewport has an axis -------------------------

    fn scroll_node(axis: Option<LayoutPropValue>) -> LayoutNode {
        LayoutNode {
            tag: "HostScroll".to_string(),
            part_name: None,
            props: axis
                .map(|value| {
                    vec![LayoutProp {
                        name: "axis".to_string(),
                        value,
                    }]
                })
                .unwrap_or_default(),
            children: Vec::new(),
        }
    }

    /// The default must stay `vertical`. Asserted directly rather than
    /// through an emitter, because this is the promise that keeps every
    /// already-shipped `HostScroll` rendering the way it does today.
    #[test]
    fn ui61_an_unannotated_scroll_is_vertical() {
        let axis = ScrollAxis::of(&scroll_node(None));
        assert_eq!(axis, ScrollAxis::Vertical);
        assert!(axis.scrolls_vertically());
        assert!(
            !axis.scrolls_horizontally(),
            "defaulting to `both` would add a horizontal scrollbar to every shipped HostScroll"
        );
    }

    /// Both directions of the axis pair. `horizontal` means horizontal
    /// ONLY -- the negative half is the point, since an emitter that
    /// simply added a horizontal scroll on top of its existing vertical
    /// one would satisfy the positive half alone.
    #[test]
    fn ui61_each_axis_scrolls_exactly_what_it_names() {
        let cases = [
            ("vertical", true, false),
            ("horizontal", false, true),
            ("both", true, true),
        ];
        for (keyword, vertical, horizontal) in cases {
            let axis = ScrollAxis::of(&scroll_node(Some(LayoutPropValue::Keyword(
                keyword.to_string(),
            ))));
            assert_eq!(
                axis.scrolls_vertically(),
                vertical,
                "`axis: {keyword}` vertical"
            );
            assert_eq!(
                axis.scrolls_horizontally(),
                horizontal,
                "`axis: {keyword}` horizontal"
            );
        }
    }

    /// An unknown spelling is rejected, not rounded to the default.
    /// Paired with the accepting case below so a validator that never
    /// fires -- or one that rejects everything -- fails here.
    #[test]
    fn ui61_an_unknown_axis_is_rejected_and_a_known_one_is_not() {
        let mut parts: Vec<PartEntry> = Vec::new();
        let mut part_names: HashSet<String> = HashSet::new();
        let mut mounts = 0;
        let mut bindings: HashSet<String> = HashSet::new();

        let mut check = |node: &LayoutNode| {
            let mut errs = Vec::new();
            validate_node(
                node,
                &HashSet::new(),
                &HashSet::new(),
                &HashMap::new(),
                false,
                &mut bindings,
                &mut mounts,
                &mut parts,
                &mut part_names,
                &mut errs,
            );
            errs
        };

        let bad = check(&scroll_node(Some(LayoutPropValue::Keyword(
            "verticle".to_string(),
        ))));
        assert_eq!(bad.len(), 1, "a typo'd axis must be rejected: {bad:?}");
        assert_eq!(bad[0].kind, ErrorKind::InvalidPrimitiveUsage);
        assert!(
            bad[0].message.contains("verticle"),
            "the error must quote what was written, got: {}",
            bad[0].message
        );

        for good in ScrollAxis::KEYWORDS {
            let ok = check(&scroll_node(Some(LayoutPropValue::Keyword(
                good.to_string(),
            ))));
            assert!(ok.is_empty(), "`axis: {good}` must be accepted, got {ok:?}");
        }
        assert!(check(&scroll_node(None)).is_empty(), "silence is legal");
    }

    /// A non-keyword value (a number, a slot reference) is a bad axis
    /// too -- it must not slip through the `Keyword`-shaped match into
    /// the silent default.
    #[test]
    fn ui61_a_non_keyword_axis_is_rejected() {
        let mut parts: Vec<PartEntry> = Vec::new();
        let mut part_names: HashSet<String> = HashSet::new();
        let mut mounts = 0;
        let mut errs = Vec::new();
        validate_node(
            &scroll_node(Some(LayoutPropValue::Number(2.0))),
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
            false,
            &mut HashSet::new(),
            &mut mounts,
            &mut parts,
            &mut part_names,
            &mut errs,
        );
        assert_eq!(errs.len(), 1, "a numeric axis must be rejected: {errs:?}");
    }

    /// The axis prop is only meaningful on `HostScroll`; the validator
    /// must not start rejecting an unrelated `axis` elsewhere.
    #[test]
    fn ui61_axis_on_another_tag_is_not_the_scroll_axis() {
        let mut parts: Vec<PartEntry> = Vec::new();
        let mut part_names: HashSet<String> = HashSet::new();
        let mut mounts = 0;
        let mut errs = Vec::new();
        let mut node = scroll_node(Some(LayoutPropValue::Keyword("sideways".to_string())));
        node.tag = "Column".to_string();
        validate_node(
            &node,
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
            false,
            &mut HashSet::new(),
            &mut mounts,
            &mut parts,
            &mut part_names,
            &mut errs,
        );
        assert!(
            errs.is_empty(),
            "UI61 must not police a Column's props: {errs:?}"
        );
    }

    use super::*;

    // ── Tokenizer ────────────────────────────────────────────────────────────

    #[test]
    fn test_tokenize_keywords() {
        let src = "layout Grid { }";
        let tokens = tokenize(src).expect("tokenize failed");
        let non_eof: Vec<_> = tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .collect();
        // "layout" → Keyword, "Grid" → Name, "{" → Lbrace, "}" → Rbrace
        assert_eq!(non_eof[0].value, "layout");
        assert_eq!(non_eof[0].type_, TokenType::Keyword);
        assert_eq!(non_eof[1].value, "Grid");
        assert_eq!(non_eof[1].type_, TokenType::Name);
    }

    #[test]
    fn test_tokenize_slot_keyword() {
        let src = "slot column-headers";
        let tokens = tokenize(src).expect("tokenize failed");
        let non_eof: Vec<_> = tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .collect();
        assert_eq!(non_eof[0].value, "slot");
        assert_eq!(non_eof[0].type_, TokenType::Keyword);
        assert_eq!(non_eof[1].value, "column-headers");
        assert_eq!(non_eof[1].type_, TokenType::Name);
    }

    #[test]
    fn test_tokenize_brackets() {
        let src = "Column [ root ]";
        let tokens = tokenize(src).expect("tokenize failed");
        let values: Vec<_> = tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .map(|t| t.value.as_str())
            .collect();
        assert_eq!(values, &["Column", "[", "root", "]"]);
    }

    #[test]
    fn test_tokenize_number() {
        let src = "grow: 1.5";
        let tokens = tokenize(src).expect("tokenize failed");
        let non_eof: Vec<_> = tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .collect();
        assert_eq!(non_eof[2].value, "1.5");
        assert_eq!(non_eof[2].type_, TokenType::Number);
    }

    // ── Parser + Analyzer ────────────────────────────────────────────────────

    fn parse_and_analyze(src: &str) -> LayoutDef {
        let ast = parse_layout(src).expect("parse failed");
        analyze(&ast).expect("analyze failed")
    }

    #[test]
    fn test_minimal_layout() {
        let src = "layout Button { Box { } }";
        let def = parse_and_analyze(src);
        assert_eq!(def.component_name, "Button");
        assert_eq!(def.root.tag, "Box");
        assert!(def.root.children.is_empty());
    }

    #[test]
    fn test_layout_with_part_name() {
        let src = "layout Button { Box [ root ] { } }";
        let def = parse_and_analyze(src);
        assert_eq!(def.root.part_name, Some("root".to_string()));
    }

    #[test]
    fn test_layout_nested_children() {
        let src = r#"
          layout FormulaBar {
            Row [ root ] {
              Text [ address ] ( slot: cell-address )
              Text [ formula ] ( slot: formula )
            }
          }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(def.component_name, "FormulaBar");
        assert_eq!(def.root.tag, "Row");
        assert_eq!(def.root.children.len(), 2);
        assert_eq!(def.root.children[0].tag, "Text");
        assert_eq!(def.root.children[0].part_name, Some("address".to_string()));
        assert_eq!(def.root.children[1].tag, "Text");
    }

    #[test]
    fn test_slot_binding_prop() {
        let src = r#"
          layout Grid {
            Column [ root ] {
              Grid [ cell-grid ] (
                headers: slot: column-headers ,
                rows:    slot: viewport-rows
              )
            }
          }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(def.component_name, "Grid");
        assert_eq!(def.root.tag, "Column");
        assert_eq!(def.root.children.len(), 1);

        let grid = &def.root.children[0];
        assert_eq!(grid.tag, "Grid");
        assert_eq!(grid.part_name, Some("cell-grid".to_string()));
        assert_eq!(grid.props.len(), 2);

        assert_eq!(grid.props[0].name, "headers");
        assert_eq!(
            grid.props[0].value,
            LayoutPropValue::SlotRef("column-headers".to_string())
        );
        assert_eq!(grid.props[1].name, "rows");
        assert_eq!(
            grid.props[1].value,
            LayoutPropValue::SlotRef("viewport-rows".to_string())
        );
    }

    #[test]
    fn test_keyword_value_prop() {
        let src = r#"
          layout Button {
            Box [ root ] ( direction: row ) { }
          }
        "#;
        let def = parse_and_analyze(src);
        let root = &def.root;
        assert_eq!(root.tag, "Box");
        assert_eq!(root.props.len(), 1);
        assert_eq!(root.props[0].name, "direction");
        assert_eq!(
            root.props[0].value,
            LayoutPropValue::Keyword("row".to_string())
        );
    }

    #[test]
    fn test_numeric_prop() {
        let src = "layout Spacer { Spacer ( grow: 2 ) }";
        let def = parse_and_analyze(src);
        let root = &def.root;
        assert_eq!(root.tag, "Spacer");
        assert_eq!(root.props.len(), 1);
        assert_eq!(root.props[0].name, "grow");
        assert_eq!(root.props[0].value, LayoutPropValue::Number(2.0));
    }

    /// String-literal prop value: `placeholder: "Enter formula"`. The
    /// surrounding double quotes are stripped at compile time so downstream
    /// emitters see the literal text the author meant.
    #[test]
    fn test_string_literal_prop() {
        let src = r#"
          layout Bar {
            Input [ field ] ( placeholder: "Enter formula" ) { }
          }
        "#;
        let def = parse_and_analyze(src);
        let root = &def.root;
        assert_eq!(root.tag, "Input");
        assert_eq!(root.props.len(), 1);
        assert_eq!(root.props[0].name, "placeholder");
        assert_eq!(
            root.props[0].value,
            LayoutPropValue::String("Enter formula".to_string())
        );
    }

    /// Standard `\`-escapes inside a string literal are resolved at compile
    /// time: `\n`, `\t`, `\"`, `\\`. Unknown escapes are preserved verbatim.
    #[test]
    fn test_string_literal_escapes() {
        let src = r#"
          layout Bar {
            Input [ field ] ( placeholder: "line\none\ttwo\"three" ) { }
          }
        "#;
        let def = parse_and_analyze(src);
        let root = &def.root;
        assert_eq!(
            root.props[0].value,
            LayoutPropValue::String("line\none\ttwo\"three".to_string())
        );
    }

    /// Empty string is a valid literal — useful for clearing a previous
    /// placeholder when composing styles, or for sentinel values.
    #[test]
    fn test_empty_string_literal_prop() {
        let src = r#"
          layout Bar {
            Input [ field ] ( placeholder: "" ) { }
          }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(
            def.root.props[0].value,
            LayoutPropValue::String(String::new())
        );
    }

    #[test]
    fn test_emit_binding_prop() {
        let src = r#"
          layout Button {
            Box [ root ] ( focusable: true , connects: onClick ) { }
          }
        "#;
        let def = parse_and_analyze(src);
        // connects: onClick → but "onClick" is a NAME not a KEYWORD COLON NAME form.
        // The connects property uses `emit:` keyword for formal emit wiring.
        // For now, bare identifier like "onClick" → Keyword("onClick").
        let root = &def.root;
        assert_eq!(root.props.len(), 2);
        assert_eq!(root.props[0].name, "focusable");
        assert_eq!(
            root.props[0].value,
            LayoutPropValue::Keyword("true".to_string())
        );
        assert_eq!(root.props[1].name, "connects");
        assert_eq!(
            root.props[1].value,
            LayoutPropValue::Keyword("onClick".to_string())
        );
    }

    // ── Validation ───────────────────────────────────────────────────────────

    #[test]
    fn test_part_map_collected() {
        let src = r#"
          layout Grid {
            Column [ root ] {
              Grid [ cell-grid ] (
                headers: slot: column-headers ,
                rows:    slot: viewport-rows
              )
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        assert_eq!(result.parts.len(), 2);
        let names: Vec<_> = result.parts.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"root"));
        assert!(names.contains(&"cell-grid"));
    }

    #[test]
    fn test_duplicate_part_error() {
        let src = r#"
          layout Grid {
            Column [ root ] {
              Grid [ root ] (
                headers: slot: column-headers ,
                rows:    slot: viewport-rows
              )
            }
          }
        "#;
        let result = compile(src, None);
        assert!(result.is_err());
        let errs = result.unwrap_err();
        assert!(errs.iter().any(|e| e.kind == ErrorKind::DuplicatePart));
    }

    #[test]
    fn test_part_map_json_format() {
        let src = "layout Button { Box [ root ] { } }";
        let result = compile(src, None).unwrap();
        let json = &result.part_map_json;
        assert!(json.contains("\"component\": \"Button\""));
        assert!(json.contains("\"name\": \"root\""));
        assert!(json.contains("\"primitive\": \"Box\""));
    }

    #[test]
    fn test_interface_validation_unknown_slot() {
        let interface_json = r#"{
            "component": "Grid",
            "slots": [{ "name": "column-headers", "type": "list" }],
            "emits": []
        }"#;
        let src = r#"
          layout Grid {
            Column [ root ] {
              Grid [ cell-grid ] (
                headers: slot: column-headers ,
                rows:    slot: nonexistent-slot
              )
            }
          }
        "#;
        let result = compile(src, Some(interface_json));
        assert!(result.is_err());
        let errs = result.unwrap_err();
        assert!(errs.iter().any(|e| e.kind == ErrorKind::UnknownSlot));
    }

    #[test]
    fn test_interface_validation_passes() {
        let interface_json = r#"{
            "component": "Grid",
            "slots": [
                { "name": "column-headers", "type": "list" },
                { "name": "viewport-rows", "type": "list" }
            ],
            "emits": []
        }"#;
        let src = r#"
          layout Grid {
            Column [ root ] {
              Grid [ cell-grid ] (
                headers: slot: column-headers ,
                rows:    slot: viewport-rows
              )
            }
          }
        "#;
        let result = compile(src, Some(interface_json));
        assert!(result.is_ok());
    }

    #[test]
    fn test_formula_bar_layout() {
        let src = r#"
          layout FormulaBar {
            Row [ root ] {
              Text [ address ] ( slot: cell-address )
              Box  [ divider ] { }
              Text [ formula ] ( slot: formula )
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        assert_eq!(result.def.component_name, "FormulaBar");
        assert_eq!(result.parts.len(), 4); // root, address, divider, formula
    }

    #[test]
    fn test_single_root_required() {
        // Zero root nodes.
        let src = "layout Empty { }";
        let result = compile(src, None);
        assert!(result.is_err());
    }

    #[test]
    fn test_button_layout() {
        let src = r#"
          layout Button {
            Box [ root ] ( direction: row ) {
              Text [ label ] ( slot: label )
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        assert_eq!(result.def.component_name, "Button");
        assert_eq!(result.def.root.tag, "Box");
        assert_eq!(result.def.root.children.len(), 1);
        assert_eq!(result.def.root.children[0].tag, "Text");
    }

    // =====================================================================
    // U29-G1 — `For` meta-primitive validation tests
    // =====================================================================
    //
    // These tests pin down the `For` prop contract in UI29 §3.1:
    //   `For (each: slot: <name>, as: <NAME>, index: <NAME>?) { ... }`
    //
    // They run through `compile(src, None)` (no interface) so the only
    // validation surface in play is the structural one in
    // `validate_for_node`. Adding the interface (and slot/type checks for
    // `each:`) is a follow-up once G3 / R2 land — see UI29 §6.

    /// Helper: assert at least one error of the given kind matches `needle`.
    fn assert_error(errors: &[CompileError], kind: ErrorKind, needle: &str) {
        let matched = errors
            .iter()
            .any(|e| e.kind == kind && e.message.contains(needle));
        assert!(
            matched,
            "expected error with kind {:?} containing '{}', got: {:?}",
            kind, needle, errors
        );
    }

    #[test]
    fn for_each_as_index_well_formed_compiles_clean() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: row, index: r ) {
                Text ( slot: row )
              }
            }
          }
        "#;
        let result = compile(src, None).expect("well-formed For should compile");
        // Root is the Column; first child is the For node.
        let for_node = &result.def.root.children[0];
        assert_eq!(for_node.tag, "For");
        assert_eq!(for_node.props.len(), 3, "For should carry three props");
        // The For body still gets parsed and lives in `children`.
        assert_eq!(for_node.children.len(), 1);
        assert_eq!(for_node.children[0].tag, "Text");
    }

    #[test]
    fn for_without_index_is_allowed() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: row ) {
                Text ( slot: row )
              }
            }
          }
        "#;
        let result = compile(src, None).expect("`index:` is optional");
        assert_eq!(result.def.root.children[0].props.len(), 2);
    }

    #[test]
    fn for_missing_each_errors() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( as: row ) {
                Text ( slot: row )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("missing each: should reject");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "missing required prop `each:`",
        );
    }

    #[test]
    fn for_missing_as_errors() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows ) {
                Text ( slot: rows )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("missing as: should reject");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "missing required prop `as:`",
        );
    }

    #[test]
    fn for_each_must_be_slot_ref() {
        // `each: 5` is a number — wrong shape for a list-binding prop.
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: 5 , as: row ) {
                Text ( slot: rows )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("each: must be a slot ref");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "must be a slot reference",
        );
    }

    #[test]
    fn for_part_name_is_rejected() {
        // Control-flow primitives have no visual surface to style.
        let src = r#"
          layout L {
            Column [ root ] {
              For [ loop ] ( each: slot: rows, as: row ) {
                Text ( slot: row )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("part_name on a For should reject");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "cannot declare a part name",
        );
    }

    #[test]
    fn for_unknown_prop_rejected() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: row, limit: 10 ) {
                Text ( slot: row )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("limit: is not allowed");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "does not accept prop `limit`",
        );
    }

    #[test]
    fn for_nested_compiles_clean() {
        // The visicalc 2-D loop shape: row loop wraps a column loop.
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: viewport-rows, as: row, index: r ) {
                Row {
                  For ( each: slot: columns, as: col, index: c ) {
                    Text ( slot: row )
                  }
                }
              }
            }
          }
        "#;
        let result = compile(src, None).expect("nested For should compile");
        let outer = &result.def.root.children[0];
        assert_eq!(outer.tag, "For");
        let inner_row = &outer.children[0];
        assert_eq!(inner_row.tag, "Row");
        let inner_for = &inner_row.children[0];
        assert_eq!(inner_for.tag, "For");
    }

    // =====================================================================
    // U29-G2 — `If` / `Else` meta-primitive validation tests
    // =====================================================================

    #[test]
    fn if_with_when_compiles_clean() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: slot: editing ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        let result = compile(src, None).expect("well-formed If should compile");
        let if_node = &result.def.root.children[0];
        assert_eq!(if_node.tag, "If");
        assert_eq!(if_node.props.len(), 1);
        assert_eq!(if_node.children.len(), 1);
    }

    #[test]
    fn if_with_else_sibling_compiles_clean() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: slot: editing ) {
                Text ( slot: edit-buf )
              }
              Else {
                Text ( slot: label )
              }
            }
          }
        "#;
        let result = compile(src, None).expect("If followed by Else should compile clean");
        let children = &result.def.root.children;
        assert_eq!(children.len(), 2);
        assert_eq!(children[0].tag, "If");
        assert_eq!(children[1].tag, "Else");
        assert_eq!(children[1].children.len(), 1);
    }

    #[test]
    fn if_missing_when_errors() {
        let src = r#"
          layout L {
            Column [ root ] {
              If {
                Text ( slot: label )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("missing when: should reject");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "missing required prop `when:`",
        );
    }

    #[test]
    fn if_when_bare_name_rejected() {
        // `when: true` parses as a bare NAME → `Keyword("true")`. After G3,
        // `when:` accepts SlotRef or Expr only — bare NAMEs without any
        // operator/access are still rejected. (Once UI29 §3.4 scoping is in
        // and bound-name resolution exists, this can be revisited.) This
        // test guards that "must be a slot reference or expression" still
        // fires for the no-operator NAME case.
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: true ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("bare-name when: rejected");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "must be a slot reference or expression",
        );
    }

    #[test]
    fn if_extra_prop_rejected() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: slot: editing, mode: row ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("If only accepts when:");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "does not accept prop `mode`",
        );
    }

    #[test]
    fn if_part_name_rejected() {
        let src = r#"
          layout L {
            Column [ root ] {
              If [ cond ] ( when: slot: editing ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("If has no visual surface");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "cannot declare a part name",
        );
    }

    #[test]
    fn orphan_else_rejected() {
        // Else without a preceding If sibling.
        let src = r#"
          layout L {
            Column [ root ] {
              Text ( slot: label )
              Else {
                Text ( slot: alt )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("orphan Else rejected");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "must immediately follow an `If` sibling",
        );
    }

    #[test]
    fn else_first_child_rejected() {
        // Else as the very first child has no possible If sibling.
        let src = r#"
          layout L {
            Column [ root ] {
              Else {
                Text ( slot: alt )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("first-child Else rejected");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "must immediately follow an `If` sibling",
        );
    }

    #[test]
    fn else_with_props_rejected() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: slot: editing ) {
                Text ( slot: label )
              }
              Else ( mode: row ) {
                Text ( slot: alt )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("Else takes no props");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "Else` does not accept any props",
        );
    }

    #[test]
    fn else_part_name_rejected() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: slot: editing ) {
                Text ( slot: label )
              }
              Else [ neg ] {
                Text ( slot: alt )
              }
            }
          }
        "#;
        let errors = compile(src, None).expect_err("Else has no visual surface");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "Else` is a control-flow primitive and cannot declare a part name",
        );
    }

    #[test]
    fn if_and_else_are_in_primitives() {
        assert!(PRIMITIVES.contains(&"If"));
        assert!(PRIMITIVES.contains(&"Else"));
    }

    #[test]
    fn child_slot_mount_compiles_for_node_and_list_node_slots() {
        for mil in [
            "component Surface { slot children : node ; }",
            "component Surface { slot children : list<node> ; }",
        ] {
            let interface = mosmodel_compiler::compile(mil).expect("compile child-slot MIL");
            let output = compile(
                "layout Surface { Column [ root ] { slot: children } }",
                Some(&interface.descriptor_json),
            )
            .expect("typed child slot mount must compile");
            let mount = &output.def.root.children[0];
            assert!(mount.is_child_slot_mount());
            assert_eq!(mount.child_slot_name(), Some("children"));
            assert!(mount.children.is_empty());
        }
    }

    #[test]
    fn child_slot_mount_rejects_unknown_and_non_node_slots() {
        let interface = mosmodel_compiler::compile(
            "component Surface { slot title : text ; slot children : node ; }",
        )
        .expect("compile fixture MIL");

        let errors = compile(
            "layout Surface { Column { slot: missing } }",
            Some(&interface.descriptor_json),
        )
        .expect_err("unknown child slot must fail");
        assert_error(
            &errors,
            ErrorKind::UnknownSlot,
            "Unknown child slot 'missing'",
        );

        let errors = compile(
            "layout Surface { Column { slot: title } }",
            Some(&interface.descriptor_json),
        )
        .expect_err("text slot cannot mount authored nodes");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "must have interface type `node` or `list<node>`",
        );
    }

    #[test]
    fn child_slot_mount_is_nested_unique_and_slot_only() {
        let interface = mosmodel_compiler::compile(
            "component Surface { slot children : list<node> ; emit onMount ; }",
        )
        .expect("compile fixture MIL");

        let errors = compile(
            "layout Surface { slot: children }",
            Some(&interface.descriptor_json),
        )
        .expect_err("mount cannot be the layout root");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "must be nested inside a layout container",
        );

        let errors = compile(
            "layout Surface { Column { slot: children slot: children } }",
            Some(&interface.descriptor_json),
        )
        .expect_err("default child mount must be unique");
        assert_error(
            &errors,
            ErrorKind::InvalidPrimitiveUsage,
            "at most one default",
        );

        let error = compile(
            "layout Surface { Column { emit: onMount } }",
            Some(&interface.descriptor_json),
        )
        .expect_err("emit refs are invalid in child position");
        assert_error(
            &error,
            ErrorKind::InvalidPrimitiveUsage,
            "child position accepts only `slot:",
        );
    }

    #[test]
    fn component_reference_retains_authored_inline_children() {
        let output = compile(
            r#"layout App {
  pkg::mosaic-std-foundation::Surface {
    Text ( content: "Hello" )
    Row { Text ( content: "World" ) }
  }
}"#,
            None,
        )
        .expect("generic component reference child block must compile");
        assert_eq!(output.def.root.children.len(), 2);
        assert_eq!(output.def.root.children[0].tag, "Text");
        assert_eq!(output.def.root.children[1].tag, "Row");
    }

    /// UI29-1 — HostDialog joined the kernel as the 16th primitive after
    /// `mosaic-pkg-dialog` v0.1.0 demonstrated that composed dialogs lose
    /// modal/focus/top-layer/accessibility semantics. PRIMITIVES is the
    /// canonical roster every backend looks at; pin the entry so future
    /// refactors that mistakenly drop it are caught at test time.
    ///
    /// UI29-2 — `HostCheckbox` and `HostRadio` joined as primitives 17 and
    /// 18 after `mosaic-pkg-toolkit`'s Checkbox/Radio were found to be
    /// fake `HostButton` wrappers.
    ///
    /// UI29-4 — `HostLink`, `HostTooltip`, and `HostNumberInput` joined as
    /// primitives 19, 20, and 21 after the post-UI29-2 toolkit audit
    /// identified Breadcrumb and Nav as the only remaining fake-X
    /// patterns (both faking `<a>` via `HostButton`). HostTooltip and
    /// HostNumberInput were promoted in the same batch because their
    /// per-backend native-widget shape varies enough (e.g. Qt's `SpinBox`
    /// with built-in ± buttons, mobile platforms' `inputmode="numeric"`
    /// keyboard) that userland composition couldn't reach parity.
    /// The kernel now stands at 21 primitives.
    /// UI35 — `HostDraggable` and `HostDropTarget` joined the kernel as the
    /// drag-and-drop family. Before them the kernel had no drag primitive of
    /// any kind, so a board's defining gesture was inexpressible in a `.mll`.
    /// Pinned for the same reason as the rest: PRIMITIVES is the roster every
    /// backend matches against, and a refactor that silently drops an entry
    /// sends the tag down the unknown-component fallback instead of failing.
    #[test]
    fn drag_and_drop_family_in_primitives() {
        assert!(
            PRIMITIVES.contains(&"HostDraggable"),
            "UI35 added HostDraggable (the drag source)"
        );
        assert!(
            PRIMITIVES.contains(&"HostDropTarget"),
            "UI35 added HostDropTarget (the drop sink)"
        );
    }

    /// Registration only matters if a real layout can use it: a board card is a
    /// drop target wrapping a draggable, the shape every kanban lowering emits.
    /// Compiling proves the tags resolve as primitives rather than falling
    /// through to the unknown-component-reference path.
    #[test]
    fn a_draggable_card_inside_a_drop_target_compiles() {
        let src = r#"
          layout Board {
            Column [ board ] {
              HostDropTarget [ column ] {
                HostDraggable [ card ] {
                  Text ( content: "Write spec" )
                }
              }
            }
          }
        "#;
        compile(src, None).expect("UI35 drag/drop primitives must compile in a layout");
    }

    #[test]
    fn host_dialog_and_friends_in_primitives() {
        assert!(PRIMITIVES.contains(&"HostInput"));
        assert!(PRIMITIVES.contains(&"HostButton"));
        assert!(PRIMITIVES.contains(&"HostTable"));
        assert!(PRIMITIVES.contains(&"HostScroll"));
        assert!(PRIMITIVES.contains(&"HostSurface"));
        assert!(
            PRIMITIVES.contains(&"HostDialog"),
            "UI29-1 added HostDialog as the 16th kernel primitive"
        );
        assert!(
            PRIMITIVES.contains(&"HostCheckbox"),
            "UI29-2 added HostCheckbox as the 17th kernel primitive"
        );
        assert!(
            PRIMITIVES.contains(&"HostRadio"),
            "UI29-2 added HostRadio as the 18th kernel primitive"
        );
        assert!(
            PRIMITIVES.contains(&"HostLink"),
            "UI29-4 added HostLink as the 19th kernel primitive"
        );
        assert!(
            PRIMITIVES.contains(&"HostTooltip"),
            "UI29-4 added HostTooltip as the 20th kernel primitive"
        );
        assert!(
            PRIMITIVES.contains(&"HostNumberInput"),
            "UI29-4 added HostNumberInput as the 21st kernel primitive"
        );
        assert!(
            PRIMITIVES.contains(&"HostSlider"),
            "UI29-3 registered HostSlider as a kernel primitive"
        );
        assert!(
            PRIMITIVES.contains(&"HostSwitch"),
            "UI38 registered HostSwitch as a kernel primitive"
        );
        assert!(
            PRIMITIVES.contains(&"HostNavigationSplit"),
            "UI29-6 registered HostNavigationSplit as a kernel primitive"
        );
        // UI31 — HostTable family structural sub-tags.
        assert!(
            PRIMITIVES.contains(&"HostTableColGroup"),
            "UI31 added HostTableColGroup as a HostTable structural sub-tag"
        );
        assert!(
            PRIMITIVES.contains(&"HostTableHead"),
            "UI31 added HostTableHead as a HostTable structural sub-tag"
        );
        assert!(
            PRIMITIVES.contains(&"HostTableBody"),
            "UI31 added HostTableBody as a HostTable structural sub-tag"
        );
        assert!(
            PRIMITIVES.contains(&"HostTableFoot"),
            "UI31 added HostTableFoot as a HostTable structural sub-tag"
        );
        assert!(
            PRIMITIVES.contains(&"Col"),
            "UI31 added Col as the cell-definition sub-tag inside HostTableColGroup"
        );
    }

    #[test]
    fn host_slider_compiles_as_a_kernel_primitive() {
        let source = r#"
layout Volume {
  HostSlider [ volume ] (
    value: 35,
    min: 0,
    max: 100,
    step: 1,
    disabled: false,
    onChange: emit: onVolumeChange,
    onCommit: emit: onVolumeCommit
  )
}
"#;
        let output = compile(source, None).expect("HostSlider layout must compile");
        assert_eq!(output.def.root.tag, "HostSlider");
        assert_eq!(output.def.root.props.len(), 7);
    }

    #[test]
    fn host_switch_compiles_as_a_kernel_primitive() {
        let source = r#"
layout Notifications {
  HostSwitch [ notifications ] (
    label: "Notifications",
    checked: true,
    disabled: false,
    onToggle: emit: onNotificationsChange
  )
}
"#;
        let output = compile(source, None).expect("HostSwitch layout must compile");
        assert_eq!(output.def.root.tag, "HostSwitch");
        assert_eq!(output.def.root.props.len(), 4);
    }

    #[test]
    fn path_registered_as_a_kernel_primitive() {
        assert!(
            PRIMITIVES.contains(&"Path"),
            "UI39 registered Path as the kernel drawing primitive"
        );
    }

    #[test]
    fn path_circle_compiles_as_a_kernel_primitive() {
        let source = r#"
layout MoonIcon {
  Path [ moon-disc ] (
    kind: circle,
    cx: 17,
    cy: 17,
    r: 17
  )
}
"#;
        let output = compile(source, None).expect("Path circle layout must compile");
        assert_eq!(output.def.root.tag, "Path");
        assert_eq!(output.def.root.props.len(), 4);
    }

    #[test]
    fn path_curve_compiles_with_slot_bound_endpoints() {
        // UI39 §3.1 — coordinate props accept the same Number | SlotRef |
        // Expr three-way binding every other numeric prop already has, so a
        // connector between two data-dependent points (a Gantt dependency
        // arrow, say) needs no new binding mechanism.
        let interface = mosmodel_compiler::compile(
            "component Connector { slot end-x : number ; slot end-y : number ; }",
        )
        .expect("compile interface");
        let source = r#"
layout Connector {
  Path [ dependency-arrow ] (
    kind: curve,
    x1: 0,
    y1: 0,
    cx: 10,
    cy: 0,
    x2: slot: end-x,
    y2: slot: end-y
  )
}
"#;
        compile(source, Some(&interface.descriptor_json))
            .expect("Path curve must accept slot-bound coordinate props");
    }

    #[test]
    fn host_progress_ring_registered_as_a_kernel_primitive() {
        assert!(
            PRIMITIVES.contains(&"HostProgressRing"),
            "#13176 registered HostProgressRing as a kernel primitive"
        );
    }

    #[test]
    fn host_progress_ring_with_slot_bound_value_compiles() {
        let interface =
            mosmodel_compiler::compile("component Ring { slot ring-percent-value : number ; }")
                .expect("compile interface");
        let source = r#"
layout Ring {
  HostProgressRing [ ring-circle ] (
    value: slot: ring-percent-value
  )
}
"#;
        let output = compile(source, Some(&interface.descriptor_json))
            .expect("HostProgressRing must accept a slot-bound value prop");
        assert_eq!(output.def.root.tag, "HostProgressRing");
        assert_eq!(output.def.root.props.len(), 1);
    }

    #[test]
    fn host_progress_ring_with_literal_value_compiles() {
        let source = r#"
layout Ring {
  HostProgressRing [ ring-circle ] (
    value: 42
  )
}
"#;
        let output =
            compile(source, None).expect("HostProgressRing must accept a literal value prop");
        assert_eq!(output.def.root.tag, "HostProgressRing");
    }

    #[test]
    fn host_surface_with_node_slot_compiles() {
        let interface =
            mosmodel_compiler::compile("component Browser { slot content-surface : node ; }")
                .expect("compile node-slot interface");
        let source = r#"
          layout Browser {
            Column [ shell ] {
              HostSurface [ content-surface ] (
                content : slot: content-surface
              )
            }
          }
        "#;
        compile(source, Some(&interface.descriptor_json))
            .expect("HostSurface must accept a host-supplied node slot");
    }

    // =====================================================================
    // U29-G3 — `expr` non-terminal parse/compile tests
    // =====================================================================
    //
    // These pin down the new expression grammar (UI29 §3.3). The tests live
    // at the `compile()` level so the whole pipeline (lex → parse → analyze)
    // is exercised end-to-end. The shape we're checking is always the
    // resulting `LayoutPropValue`: for the four legacy primary forms it must
    // *still* be `SlotRef`/`Keyword`/`Number`/`String`; for anything that
    // uses an operator, member access, index access, or grouping it must
    // come back as `Expr(text)` with all the source tokens preserved.
    //
    // Operators excluded by UI29 §3.3 (arithmetic, ternary, function calls,
    // string concatenation) are NOT tested for parse-error here — they
    // simply never made it into the tokens file, so the lexer fails earlier
    // and that failure mode is not the contract this PR is pinning.

    /// Helper: pull the first prop value off the first child of the root.
    fn first_prop_value(src: &str) -> LayoutPropValue {
        let result = compile(src, None).expect("compile should succeed");
        let child = &result.def.root.children[0];
        child.props[0].value.clone()
    }

    /// G3-1: A comparison expression (`r == editRow`) round-trips through
    /// the parser into a `LayoutPropValue::Expr` carrying every source token.
    #[test]
    fn g3_comparison_expr_parses_as_expr() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: r == editRow ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => {
                assert!(text.contains("r"), "Expr text should include LHS: {text:?}");
                assert!(text.contains("=="), "Expr text should include ==: {text:?}");
                assert!(
                    text.contains("editRow"),
                    "Expr text should include RHS: {text:?}"
                );
            }
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// G3-2: A logical-AND expression (`editing && readonly`) lands as an Expr.
    #[test]
    fn g3_logical_and_expr_parses_as_expr() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: editing && readonly ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => {
                assert!(text.contains("&&"), "Expr should include &&: {text:?}");
                assert!(text.contains("editing") && text.contains("readonly"));
            }
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// G3-3: Field access (`col.editable`) lands as an Expr — the postfix
    /// `DOT NAME` form makes this non-trivial even with no top-level operator.
    #[test]
    fn g3_field_access_parses_as_expr() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: col.editable ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => {
                assert!(text.contains("col"), "Expr should mention base: {text:?}");
                assert!(text.contains("."), "Expr should include DOT: {text:?}");
                assert!(
                    text.contains("editable"),
                    "Expr should include field name: {text:?}"
                );
            }
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// A string literal inside an expression must keep its quotes.
    ///
    /// The lexer strips them (and resolves escapes) before storing a STRING token's
    /// value, so reconstructing from `token.value` verbatim silently rewrote
    /// `status == "done"` into `status == done` — a comparison against an undefined
    /// identifier. Every backend interpolates this text into generated source, so the
    /// bug reached all of them.
    #[test]
    fn expr_string_literal_keeps_its_quotes() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: ( status == "done" ) ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => assert!(
                text.contains("\"done\""),
                "the string literal lost its quotes: {text:?}"
            ),
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// A quote inside the string must come back escaped, so the reconstructed text
    /// can't terminate the literal early — which is also what stops a string's
    /// contents from contributing structural characters to the emitted source.
    #[test]
    fn expr_string_literal_reescapes_an_inner_quote() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: ( label == "he said \"hi\"" ) ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => {
                assert!(
                    text.contains("\\\""),
                    "inner quote not re-escaped: {text:?}"
                );
                // Exactly two unescaped quotes: the ones that delimit the literal.
                let bare = text
                    .char_indices()
                    .filter(|(i, c)| *c == '"' && (*i == 0 || text.as_bytes()[i - 1] != b'\\'))
                    .count();
                assert_eq!(bare, 2, "unbalanced delimiters in {text:?}");
            }
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// A non-string token is untouched — the fix must not start quoting identifiers.
    #[test]
    fn expr_non_string_tokens_are_unquoted() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: ( count > 3 ) ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => {
                assert!(!text.contains('"'), "identifiers got quoted: {text:?}");
                assert!(text.contains("count") && text.contains('3'), "{text:?}");
            }
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// G3-4: Index access (`row[c]`) lands as an Expr.
    #[test]
    fn g3_index_access_parses_as_expr() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: row[c] ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => {
                assert!(text.contains("row"), "Expr should include base: {text:?}");
                assert!(text.contains("["), "Expr should include LBRACKET: {text:?}");
                assert!(text.contains("c"), "Expr should include index: {text:?}");
                assert!(text.contains("]"), "Expr should include RBRACKET: {text:?}");
            }
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// G3-5: A nested expression mixing comparison + logical-AND parses cleanly.
    /// This is the canonical visicalc "this cell is the editing cell" predicate.
    #[test]
    fn g3_nested_expr_parses() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: r == editRow && c == editCol ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => {
                assert!(text.contains("=="), "should contain ==: {text:?}");
                assert!(text.contains("&&"), "should contain &&: {text:?}");
                assert!(text.contains("editRow"));
                assert!(text.contains("editCol"));
            }
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// G3-6: A parenthesised expression (`(a && b)`) parses as an Expr. The
    /// LPAREN ... RPAREN form is the `primary` alternative that always
    /// produces an Expr regardless of inner shape — even `(x)` is grouping
    /// and worth preserving as such.
    #[test]
    fn g3_parenthesised_expr_parses_as_expr() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: (a && b) ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => {
                assert!(text.contains("("), "should include LPAREN: {text:?}");
                assert!(text.contains("&&"));
                assert!(text.contains(")"), "should include RPAREN: {text:?}");
            }
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// G3-7: Prefix NOT (`!editing`) parses as an Expr.
    #[test]
    fn g3_not_operator_parses_as_expr() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: !editing ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        match first_prop_value(src) {
            LayoutPropValue::Expr(text) => {
                assert!(text.contains("!"), "Expr should include NOT: {text:?}");
                assert!(text.contains("editing"));
            }
            other => panic!("expected Expr, got {other:?}"),
        }
    }

    /// G3-8: `For` accepts an expression for `each:` — the canonical
    /// "iterate only the visible columns" use case from UI29 §3.1 examples.
    #[test]
    fn g3_for_each_accepts_expr() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: cols.visible, as: col ) {
                Text ( slot: col )
              }
            }
          }
        "#;
        let result = compile(src, None).expect("For with expr `each:` should compile");
        let for_node = &result.def.root.children[0];
        assert_eq!(for_node.tag, "For");
        assert_eq!(for_node.props[0].name, "each");
        assert!(
            matches!(for_node.props[0].value, LayoutPropValue::Expr(_)),
            "each: expression should land as Expr, got {:?}",
            for_node.props[0].value
        );
    }

    /// G3-9: `If` accepts an expression for `when:` — the comparison
    /// `r == editRow` is what U29-G3 was created to enable.
    #[test]
    fn g3_if_when_accepts_expr() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: r == editRow ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        let result = compile(src, None).expect("If with expr `when:` should compile");
        let if_node = &result.def.root.children[0];
        assert_eq!(if_node.tag, "If");
        assert_eq!(if_node.props[0].name, "when");
        assert!(
            matches!(if_node.props[0].value, LayoutPropValue::Expr(_)),
            "when: expression should land as Expr, got {:?}",
            if_node.props[0].value
        );
    }

    /// G3-10: Regression guard for G2 — `when: slot: editing` STILL parses
    /// as a `SlotRef`, not as an `Expr`. The grammar change must not break
    /// the legacy primary form.
    #[test]
    fn g3_if_when_slot_ref_still_slot_ref() {
        let src = r#"
          layout L {
            Column [ root ] {
              If ( when: slot: editing ) {
                Text ( slot: label )
              }
            }
          }
        "#;
        let result = compile(src, None).expect("legacy SlotRef `when:` still compiles");
        let if_node = &result.def.root.children[0];
        assert_eq!(
            if_node.props[0].value,
            LayoutPropValue::SlotRef("editing".to_string()),
            "when: slot: editing must still come back as SlotRef, not Expr"
        );
    }

    /// G3-11: Regression guard for G1 — `each: slot: rows` STILL parses
    /// as a `SlotRef`, not as an `Expr`.
    #[test]
    fn g3_for_each_slot_ref_still_slot_ref() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: row ) {
                Text ( slot: row )
              }
            }
          }
        "#;
        let result = compile(src, None).expect("legacy SlotRef `each:` still compiles");
        let for_node = &result.def.root.children[0];
        assert_eq!(
            for_node.props[0].value,
            LayoutPropValue::SlotRef("rows".to_string()),
            "each: slot: rows must still come back as SlotRef, not Expr"
        );
    }

    /// G3-12: Regression guard — bare NAME prop values (`direction: row`)
    /// must STILL parse as `Keyword("row")` and NOT as `Expr("row")`. The
    /// chain-rule descent must collapse cleanly through the precedence
    /// levels to `primary → NAME` for the no-operator case.
    #[test]
    fn g3_bare_name_prop_still_keyword() {
        let src = r#"
          layout L {
            Box [ root ] ( direction: row ) { }
          }
        "#;
        let result = compile(src, None).expect("direction: row still compiles");
        let root = &result.def.root;
        assert_eq!(root.props[0].name, "direction");
        assert_eq!(
            root.props[0].value,
            LayoutPropValue::Keyword("row".to_string()),
            "bare NAME values must stay as Keyword, not become Expr"
        );
    }

    // =====================================================================
    // UI29 §3.4 — For-loop binding scope
    //
    // These tests pin the scope-walker behaviour:
    //   1. Nested For with `each: <outer-as-binding>` is accepted
    //   2. Bare NAME that isn't bound anywhere is rejected with a helpful
    //      hint ("did you mean `slot: NAME`?")
    //   3. Outer For's `as:` is in scope for descendants
    //   4. Inner For's `as:` shadows outer's
    //   5. Sibling For's bindings don't leak across
    //   6. `index:` bindings are also in scope (not just `as:`)
    //
    // Required by mosaic-pkg-grid v0.2.0's Grid.mll, which nests
    // `For (each: slot: viewport-rows, as: row, index: r) {
    //    Row {
    //      For (each: row, as: cell, index: c) { Cell(...) }
    //    }
    //  }`.
    // =====================================================================

    #[test]
    fn g34_nested_for_with_outer_as_binding_compiles() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: row ) {
                Row {
                  For ( each: row, as: cell ) {
                    Text ( content: slot: cell )
                  }
                }
              }
            }
          }
        "#;
        // Should compile cleanly — the inner `each: row` resolves to
        // the outer For's `as: row` binding per UI29 §3.4.
        compile(src, None).expect("nested For over outer binding must compile");
    }

    #[test]
    fn g34_nested_for_with_outer_index_binding_compiles() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: r-data, index: r-idx ) {
                For ( each: r-idx, as: x ) {
                  Text ( content: slot: x )
                }
              }
            }
          }
        "#;
        // `each: r-idx` resolves to the outer's `index:` binding.
        // Inner For's `as: x` is also a Keyword that the inner For
        // happily declares.
        compile(src, None).expect("nested For over outer index binding must compile");
    }

    #[test]
    fn g34_unbound_bare_name_in_for_each_is_rejected_with_hint() {
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: rows, as: row ) {
                Text ( content: slot: row )
              }
            }
          }
        "#;
        // `rows` is a bare NAME with no enclosing For binding — should
        // be rejected with a hint to use `slot: rows`.
        let err = compile(src, None).expect_err("bare unbound NAME in each: must be rejected");
        let msg = format!("{:?}", err);
        assert!(
            msg.contains("rows") && msg.contains("slot:"),
            "expected error message to suggest `slot:` for bare NAME `rows`, got: {}",
            msg
        );
    }

    #[test]
    fn g34_sibling_for_bindings_do_not_leak() {
        // Two sibling Fors. The second cannot see the first's `as:`.
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: row ) { Text ( content: slot: row ) }
              For ( each: row, as: other ) { Text ( content: slot: other ) }
            }
          }
        "#;
        let err =
            compile(src, None).expect_err("sibling For cannot reference earlier sibling's binding");
        let msg = format!("{:?}", err);
        assert!(
            msg.contains("row"),
            "expected error message to mention the unbound `row`, got: {}",
            msg
        );
    }

    #[test]
    fn g34_three_deep_nested_for_resolves_through_multiple_scopes() {
        // Innermost For sees ALL enclosing bindings, not just immediate parent.
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: outer, as: a ) {
                For ( each: a, as: b ) {
                  For ( each: b, as: c ) {
                    Text ( content: slot: c )
                  }
                }
              }
            }
          }
        "#;
        compile(src, None).expect("three-deep nested For must compile");
    }

    #[test]
    fn g34_inner_for_can_still_shadow_outer_as_binding() {
        // Both Fors use `as: x`. Per UI29 §3.4 ("Nested Fors shadow"),
        // this is silently allowed. The inner's `each: x` resolves to
        // whichever For most-recently bound `x` — but since x is in
        // scope at all, the validator accepts.
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: x ) {
                For ( each: x, as: x ) {
                  Text ( content: slot: x )
                }
              }
            }
          }
        "#;
        compile(src, None).expect("shadowing inner `as: x` must compile per §3.4");
    }

    #[test]
    fn g34_for_each_slot_ref_still_works_after_scope_change() {
        // Regression guard — the §3.4 changes must NOT break the
        // pre-§3.4 happy path (each: slot: rows). Without this guard,
        // a future refactor of the validator could lose the SlotRef
        // branch silently.
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: row ) {
                Text ( content: slot: row )
              }
            }
          }
        "#;
        compile(src, None).expect("plain slot ref each: still works after §3.4");
    }

    #[test]
    fn g34_for_each_expr_still_works_after_scope_change() {
        // Same regression guard for the Expr branch.
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: cols.visible, as: col ) {
                Text ( content: slot: col )
              }
            }
          }
        "#;
        compile(src, None).expect("Expr each: still works after §3.4");
    }

    #[test]
    fn for_appears_in_the_primitive_list() {
        // Pins the `For` entry in PRIMITIVES so a future refactor that
        // accidentally drops it is caught at test time. (The validator
        // currently doesn't fire `UnknownPrimitive` at all — `is_primitive`
        // is wired up by a follow-up — but PRIMITIVES is the canonical
        // place backends and tooling look for the kernel surface.)
        assert!(
            PRIMITIVES.contains(&"For"),
            "`For` must be in PRIMITIVES (UI29 §2.1 kernel meta-primitive)"
        );
        let src = r#"
          layout L {
            Column [ root ] {
              For ( each: slot: rows, as: row ) {
                Text ( slot: row )
              }
            }
          }
        "#;
        let result = compile(src, None).expect("For must compile end-to-end");
        fn contains_for(n: &LayoutNode) -> bool {
            n.tag == "For" || n.children.iter().any(contains_for)
        }
        assert!(contains_for(&result.def.root));
    }

    // ── UI34 — pkg::P::C qualified references ─────────────────────────────

    /// `pkg::package-name::Component` parses and the analyzer stores it
    /// verbatim in the child node's `tag` field.
    #[test]
    fn ui34_qualified_tag_round_trips_into_tag_field() {
        let src = r#"
            layout Demo {
                Box [ root ] {
                    pkg::mosaic-pkg-grid::Grid { }
                }
            }
        "#;
        let def = parse_and_analyze(src);
        let child = &def.root.children[0];
        assert_eq!(child.tag, "pkg::mosaic-pkg-grid::Grid");
        assert_eq!(
            child.package_ref(),
            Some(("mosaic-pkg-grid", "Grid")),
            "package_ref() must split the canonical pkg::P::C form"
        );
        assert_eq!(child.component(), "Grid");
    }

    /// Unqualified tags don't accidentally look like qualified ones.
    #[test]
    fn ui34_unqualified_tag_has_no_package_ref() {
        let src = "layout Demo { Box [ root ] { HostTable { } } }";
        let def = parse_and_analyze(src);
        let child = &def.root.children[0];
        assert_eq!(child.tag, "HostTable");
        assert_eq!(child.package_ref(), None);
        assert_eq!(child.component(), "HostTable");
    }

    /// Qualified tag at the layout root works too — Grid.desktop.mll
    /// in the VisiCalc demo will use this exact shape once UI34 lands.
    #[test]
    fn ui34_qualified_root_node_with_props() {
        let src = r#"
            layout Grid {
                pkg::mosaic-pkg-grid::Grid (
                    viewport-rows:  slot: viewport-rows ,
                    column-headers: slot: column-headers ,
                    onNavigate:     emit: onNavigate
                )
            }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(def.root.tag, "pkg::mosaic-pkg-grid::Grid");
        let pkg = def.root.package_ref().expect("must be qualified");
        assert_eq!(pkg.0, "mosaic-pkg-grid");
        assert_eq!(pkg.1, "Grid");
        // Props pass through unchanged.
        assert_eq!(def.root.props.len(), 3);
        assert_eq!(def.root.props[0].name, "viewport-rows");
    }

    /// `package_ref()` is robust to malformed tags — it returns `None`
    /// rather than panicking or guessing.
    #[test]
    fn ui34_package_ref_rejects_malformed_tags() {
        // Missing component segment.
        let n = LayoutNode {
            tag: "pkg::mosaic-pkg-grid".to_string(),
            part_name: None,
            props: vec![],
            children: vec![],
        };
        assert_eq!(n.package_ref(), None);

        // Empty package.
        let n = LayoutNode {
            tag: "pkg::::Grid".to_string(),
            part_name: None,
            props: vec![],
            children: vec![],
        };
        assert_eq!(n.package_ref(), None);

        // Three segments after `pkg::` — the `Some` arm requires exactly
        // two — extra `::` rejected to keep round-trip exact.
        let n = LayoutNode {
            tag: "pkg::a::b::c".to_string(),
            part_name: None,
            props: vec![],
            children: vec![],
        };
        assert_eq!(n.package_ref(), None);
    }

    /// A qualified tag can be a child of another qualified tag —
    /// `mosaic-pkg-grid`'s Grid composes Cell, both qualified inside
    /// the package's own layout files.
    #[test]
    fn ui34_qualified_tags_nest() {
        let src = r#"
            layout Demo {
                pkg::mosaic-pkg-grid::Grid {
                    pkg::mosaic-pkg-grid::Cell ( slot: value )
                }
            }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(def.root.tag, "pkg::mosaic-pkg-grid::Grid");
        assert_eq!(def.root.children.len(), 1);
        assert_eq!(def.root.children[0].tag, "pkg::mosaic-pkg-grid::Cell");
    }
}

/// Regression tests for [`MAX_RULE_DEPTH`], one triple per independent
/// recursive shape (see that constant's doc comment).
#[cfg(test)]
mod depth_guard_tests {
    fn nested_node_source(n: usize) -> String {
        format!("layout L {{ {}{} }}", "N{".repeat(n), "}".repeat(n))
    }

    fn nested_not_source(n: usize) -> String {
        format!("layout L {{ N(f: {}x) }}", "!".repeat(n))
    }

    fn nested_paren_source(n: usize) -> String {
        format!("layout L {{ N(f: {}x{}) }}", "(".repeat(n), ")".repeat(n))
    }

    fn nested_bracket_source(n: usize) -> String {
        format!("layout L {{ N(f: x{}{}) }}", "[x".repeat(n), "]".repeat(n))
    }

    macro_rules! depth_guard_triple {
        ($mod_name:ident, $source_fn:ident, $up_to_cap:expr, $one_past_cap:expr) => {
            mod $mod_name {
                use super::$source_fn as nested_source;

                /// Deeply-nested input must produce a recoverable error, not
                /// overflow the native stack. Parses 5000 levels — far past
                /// `MAX_RULE_DEPTH` — on a worker thread with a generous
                /// 32 MiB stack, so the *guard* is what stops the
                /// recursion, not the stack running out.
                #[test]
                fn test_deeply_nested_input_returns_error_not_overflow() {
                    let handle = std::thread::Builder::new()
                        .name(
                            concat!(
                                "moslayout-depth-guard-",
                                stringify!($mod_name),
                                "-regression"
                            )
                            .to_string(),
                        )
                        .stack_size(32 * 1024 * 1024)
                        .spawn(|| {
                            let result = super::super::parse_layout(&nested_source(5000));
                            assert!(
                                result.is_err(),
                                "deeply-nested input must fail with an error, not parse or crash"
                            );
                        })
                        .expect("failed to spawn worker thread");
                    handle
                        .join()
                        .expect("depth guard must keep the worker thread from crashing");
                }

                /// Input that nests *exactly up to* `MAX_RULE_DEPTH` still
                /// parses cleanly, and one layer deeper cleanly trips the
                /// guard. These exact boundary counts were found
                /// empirically by binary-searching against increasing
                /// nesting counts at the production cap — see
                /// `MAX_RULE_DEPTH`'s doc comment.
                #[test]
                fn test_nesting_up_to_cap_still_parses() {
                    assert!(
                        super::super::parse_layout(&nested_source($up_to_cap)).is_ok(),
                        "{} levels must stay under the cap",
                        $up_to_cap
                    );
                    assert!(
                        super::super::parse_layout(&nested_source($one_past_cap)).is_err(),
                        "one nesting level past the cap's measured limit must fail"
                    );
                }

                /// A caller relying on `MAX_RULE_DEPTH` must have the guard
                /// trip *before* the native stack overflows on a
                /// default-stack thread — otherwise a production caller
                /// (e.g. the `mosaic` CLI, or `cargo test`'s own per-test
                /// thread) would still crash. Parses far-too-deep input on
                /// a worker thread with **no** `stack_size` override (the
                /// same default a thread gets in this environment,
                /// unmodified by any `RUST_MIN_STACK` override). A clean
                /// `Err` (not a `join()` failure from a crashed thread)
                /// proves `MAX_RULE_DEPTH` sits safely below the native
                /// overflow point on the default stack.
                #[test]
                fn test_opt_in_cap_trips_before_overflow_on_default_stack() {
                    let handle = std::thread::spawn(|| {
                        let result = super::super::parse_layout(&nested_source(5000));
                        assert!(result.is_err(), "deeply-nested input must error, not crash");
                    });
                    handle.join().expect(
                        "MAX_RULE_DEPTH must trip BEFORE native overflow on the default stack",
                    );
                }
            }
        };
    }

    depth_guard_triple!(node_shape, nested_node_source, 97, 98);
    depth_guard_triple!(not_shape, nested_not_source, 86, 87);
    depth_guard_triple!(paren_shape, nested_paren_source, 10, 11);
    depth_guard_triple!(bracket_shape, nested_bracket_source, 12, 13);
}

// ===========================================================================
// UI29 §3.4 — a bare name must be bound (backlog 6f1p)
// ===========================================================================

#[cfg(test)]
mod bare_name_tests {
    use super::*;

    /// A `Greeting` interface declaring `slots` (name only; type `text`).
    fn interface(slots: &[&str]) -> String {
        let slots: Vec<String> = slots
            .iter()
            .map(|s| format!(r#"{{ "name": "{s}", "type": "text" }}"#))
            .collect();
        format!(
            r#"{{ "component": "Greeting", "slots": [{}], "emits": [] }}"#,
            slots.join(", ")
        )
    }

    /// `layout Greeting { <body> }`, compiled against `slots`.
    fn check(body: &str, slots: &[&str]) -> Result<CompileOutput, Vec<CompileError>> {
        compile(
            &format!("layout Greeting {{\n{body}\n}}\n"),
            Some(&interface(slots)),
        )
    }

    fn unbound(errors: &[CompileError]) -> Vec<&CompileError> {
        errors
            .iter()
            .filter(|e| e.kind == ErrorKind::UnboundName)
            .collect()
    }

    /// The headline case, and the exact shape of the error: component, bare
    /// name, prop, node path, and the three fixes.
    #[test]
    fn an_unbound_bare_name_is_rejected_with_location_and_fixes() {
        let errors = check("Column [ root ] { Text ( content: hello ) }", &[])
            .expect_err("hello is bound by nothing");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, ErrorKind::UnboundName);
        assert_eq!(
            errors[0].to_string(),
            "UnboundName: `Greeting` layout: bare name `hello` in `Text ( content: hello )` \
             at Column[root] > Text#1 is not bound — no enclosing `For` binds it and \
             Greeting.mil declares no slot `hello`. Declare `slot hello : …` in Greeting.mil, \
             bind it with `For ( …, as: hello )`, or quote it as a string literal \"hello\""
        );
    }

    /// A layout full of unbound names reports at most MAX_UNBOUND_REPORTS of
    /// them plus one count, and long layout text is cut in the message, so a
    /// malformed dependency cannot turn its layout into gigabytes of errors.
    #[test]
    fn unbound_reports_are_capped_and_echoed_text_is_truncated() {
        let long = "x".repeat(MAX_ECHOED_CHARS * 4);
        let texts: String = (0..MAX_UNBOUND_REPORTS + 7)
            .map(|i| format!("  Text ( content: {long}{i} )\n"))
            .collect();
        let errors = check(&format!("Column [ {long} ] {{\n{texts}}}"), &[])
            .expect_err("every name is free");
        let unbound = unbound(&errors);
        assert_eq!(
            unbound.len(),
            MAX_UNBOUND_REPORTS + 1,
            "the cap plus one summary"
        );
        let summary = &unbound[MAX_UNBOUND_REPORTS].message;
        assert!(
            summary.contains("7 more unbound names omitted"),
            "{summary}"
        );
        let first = &unbound[0].message;
        assert!(!first.contains(&long), "long text is truncated: {first}");
        assert!(
            first.contains(&format!("{}…", &long[..MAX_ECHOED_CHARS])),
            "{first}"
        );
    }

    /// Every occurrence is reported, each at its own path, and a named part
    /// appears as `Tag[part]`.
    #[test]
    fn every_unbound_occurrence_is_reported_at_its_own_path() {
        let errors = check(
            "Column [ root ] {\n  Text [ title ] ( content: a )\n  Row { HostButton ( label: b ) }\n}",
            &[],
        )
        .expect_err("a and b are free");
        let messages: Vec<String> = unbound(&errors).iter().map(|e| e.message.clone()).collect();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(messages[0].contains("`Text ( content: a )` at Column[root] > Text[title]"));
        assert!(messages[1]
            .contains("`HostButton ( label: b )` at Column[root] > Row#2 > HostButton#1"));
    }

    #[test]
    fn a_for_as_binding_binds_its_body() {
        check(
            "Column { For ( each: slot: rows , as: row ) { Text ( content: row ) } }",
            &["rows"],
        )
        .expect("row is the loop variable");
    }

    #[test]
    fn a_for_index_binding_binds_its_body() {
        check(
            "Column { For ( each: slot: rows , as: row , index: i ) { Text ( content: i ) } }",
            &["rows"],
        )
        .expect("i is the loop index");
    }

    /// Nested loops see every enclosing binding, a kebab-case binder is
    /// matched as written, and the outer binding feeds the inner `each:`.
    #[test]
    fn nested_and_kebab_case_for_bindings_bind() {
        check(
            "Column { For ( each: slot: rows , as: row-item , index: r ) {\n  For ( each: row-item , as: cell ) {\n    Text ( content: cell )\n    Text ( content: row-item )\n    Text ( content: r )\n  }\n} }",
            &["rows"],
        )
        .expect("all three names are bound by enclosing loops");
    }

    /// A binding is visible only inside its own loop: not in a sibling, and
    /// not after the loop.
    #[test]
    fn a_for_binding_does_not_leak_out_of_its_body() {
        let errors = check(
            "Column {\n  For ( each: slot: rows , as: row ) { Text ( content: row ) }\n  Text ( content: row )\n}",
            &["rows"],
        )
        .expect_err("the second row is outside the loop");
        let unbound = unbound(&errors);
        assert_eq!(unbound.len(), 1, "{errors:?}");
        assert!(unbound[0].message.contains("at Column > Text#2"));
    }

    /// A `For` binder is matched exactly as written, as the resolver's
    /// `for_scope` matches it: `rowItem` does not name `as: row-item`.
    #[test]
    fn a_for_binding_is_matched_as_written() {
        let errors = check(
            "Column { For ( each: slot: rows , as: row-item ) { Text ( content: rowItem ) } }",
            &["rows"],
        )
        .expect_err("rowItem is not the binder's spelling");
        assert_eq!(unbound(&errors).len(), 1);
    }

    /// The component's own slot, in its declared kebab-case spelling or its
    /// camelCase form, the two the resolver's `slot_named` accepts.
    #[test]
    fn an_own_slot_binds_in_either_spelling() {
        check(
            "Column {\n  Text ( content: display-name )\n  Text ( content: displayName )\n  Text ( content: title )\n}",
            &["display-name", "title"],
        )
        .expect("both spellings name the slot");
    }

    /// For wins over a slot of the same name (UI29 §3.4); either way it is
    /// bound.
    #[test]
    fn a_for_binding_shadowing_a_slot_is_bound() {
        check(
            "Column { For ( each: slot: rows , as: entry ) { Text ( content: entry ) } }",
            &["rows", "entry"],
        )
        .expect("entry is bound twice over");
    }

    /// Every `KEYWORD_LITERAL_PROPS` position, and `true`/`false` anywhere,
    /// is a literal: never checked, even with no slot or loop of that name.
    #[test]
    fn literal_keyword_positions_are_exempt() {
        for &(tag, prop) in KEYWORD_LITERAL_PROPS {
            let node = LayoutNode {
                tag: tag.to_string(),
                part_name: None,
                props: vec![LayoutProp {
                    name: prop.to_string(),
                    value: LayoutPropValue::Keyword("anything".to_string()),
                }],
                children: vec![],
            };
            let def = LayoutDef {
                component_name: "Greeting".to_string(),
                root: LayoutNode {
                    tag: "Column".to_string(),
                    part_name: None,
                    props: vec![],
                    children: vec![node],
                },
            };
            let mut errors = Vec::new();
            check_names(&def, &HashSet::new(), &mut errors);
            assert!(errors.is_empty(), "{tag} {prop}: {errors:?}");
        }
        check(
            "Column {\n  HostInput ( disabled: true )\n  HostCheckbox ( checked: false )\n  Text ( content: \"x\" , a11y-role: heading )\n  HostScroll ( axis: horizontal ) { Text ( content: \"s\" ) }\n}",
            &[],
        )
        .expect("booleans and enum props are literals");
    }

    /// The table decides, not the word: the same word in a name-reference
    /// position on the same tag is checked.
    #[test]
    fn the_same_word_outside_a_literal_position_is_checked() {
        let errors = check(
            "Column { Text ( content: heading , a11y-role: heading ) }",
            &[],
        )
        .expect_err("content: heading reads a variable");
        let unbound = unbound(&errors);
        assert_eq!(unbound.len(), 1, "{errors:?}");
        assert!(unbound[0].message.contains("`Text ( content: heading )`"));
    }

    /// A call site's values are skipped: a bare value there may be one of the
    /// callee's `one-of` values, which only the callee's interface knows.
    /// The artifact builder's post-inlining validate pass and the resolver
    /// cover them.
    #[test]
    fn call_site_values_are_left_to_the_inlined_tree() {
        check(
            "Column {\n  pkg::mosaic-pkg-lib::Badge ( tone: loud , label: secret )\n  Badge ( tone: loud )\n}",
            &[],
        )
        .expect("call-site values are not checked here");
    }

    /// Once a call site is inlined its value sits in a primitive, and an
    /// unbound one is caught there, naming the inlined node.
    #[test]
    fn an_inlined_call_site_value_is_checked_as_a_primitive_prop() {
        // What the resolver leaves for `Badge ( label: secret )` when Badge's
        // layout is `Text [ badge ] ( content: slot: label )`.
        let def = LayoutDef {
            component_name: "Greeting".to_string(),
            root: LayoutNode {
                tag: "Text".to_string(),
                part_name: Some("badge".to_string()),
                props: vec![LayoutProp {
                    name: "content".to_string(),
                    value: LayoutPropValue::Keyword("secret".to_string()),
                }],
                children: vec![],
            },
        };
        let errors = validate(&def, Some(&interface(&[]))).expect_err("secret is free");
        assert_eq!(unbound(&errors).len(), 1);
        assert!(errors[0].message.contains("at Text[badge]"));
    }

    /// `For`, `If` and `Else` props are left to their own rules, so an
    /// unbound `each:` is reported once (by the `For` rule), not twice.
    #[test]
    fn control_flow_props_are_left_to_their_own_rules() {
        let errors = check(
            "Column { For ( each: rows , as: row ) { Text ( content: row ) } }",
            &[],
        )
        .expect_err("each: rows is unbound");
        assert!(unbound(&errors).is_empty(), "{errors:?}");
        assert!(errors
            .iter()
            .any(|e| e.kind == ErrorKind::InvalidPrimitiveUsage && e.message.contains("each:")));
    }

    /// Without an interface the slots are unknown, so the rule is skipped,
    /// as `UnknownSlot` is.
    #[test]
    fn without_an_interface_the_rule_is_skipped() {
        compile(
            "layout Greeting { Column { Text ( content: hello ) } }",
            None,
        )
        .expect("no interface, no slot knowledge, no check");
    }

    #[test]
    fn camel_case_matches_the_resolver_s_spelling() {
        assert_eq!(to_camel_case_first_lower("display-name"), "displayName");
        assert_eq!(to_camel_case_first_lower("Row"), "row");
        assert_eq!(to_camel_case_first_lower("a-b-c"), "aBC");
    }
}

//! # mosstyle-compiler — Compiling `.msl` component style files.
//!
//! `mosstyle` is the visual style language for the Mosaic UI stack.
//! A `.msl` file answers exactly one question: *what do the parts of this
//! component look like, in each of their possible states?*
//!
//! It assigns style properties (color, font, spacing, …) to named **parts**
//! exported by the companion `.mll` layout file, optionally overriding per
//! interaction state (hover, pressed, focused, disabled, selected, …).
//!
//! # Pipeline
//!
//! ```text
//! .msl source  +  part map JSON (.mll output)
//!       │
//!       ▼  tokenize()
//! Vec<Token>         (mosstyle.tokens grammar via GrammarLexer)
//!       │
//!       ▼  parse()
//! GrammarASTNode     (mosstyle.grammar via GrammarParser)
//!       │
//!       ▼  analyze()
//! StyleDef           (typed IR: component name + part styles)
//!       │
//!       ▼  validate()
//! ValidationResult   (part existence, property validity, token resolution)
//!       │
//!       ▼  emit_lattice()
//! String             (scoped Lattice source for web-capable backends)
//!       │
//!       └── emit_style_map_json()
//!           String   (backend-neutral style map for native emitters)
//! ```
//!
//! # Design tokens
//!
//! Token references (`$color-surface`, `$font-size-body`, …) are Lattice-
//! style variables. They resolve against a built-in **default dark palette**
//! that matches `UI15-mosstyle.md §1`, optionally overlaid by a versioned
//! application token palette.
//!
//! # Quick start
//!
//! ```no_run
//! use mosstyle_compiler::compile;
//!
//! let src = r#"
//!   style Grid {
//!     part root {
//!       background: #ffffff ;
//!     }
//!   }
//! "#;
//!
//! let result = compile(src, None).expect("compilation failed");
//! println!("{}", result.lattice);
//! ```

use lexer::grammar_lexer::GrammarLexer;
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode, GrammarParser};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

mod _grammar;
pub mod v2;

// ===========================================================================
// Style IR types
// ===========================================================================

/// The analyzed representation of a `.msl` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleDef {
    /// PascalCase component name (matches the `.mil` and `.mll` component name).
    // Renamed to "component" in JSON for consistency with mosmodel-compiler output.
    #[serde(rename = "component")]
    pub component_name: String,
    /// One block per named part.
    pub parts: Vec<PartStyle>,
}

/// Style declarations for a single named part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartStyle {
    /// The part name (e.g. `root`, `cell-grid`, `header-text`).
    pub name: String,
    /// Base-state properties (always applied).
    pub base: Vec<StyleProp>,
    /// Transitions that apply to every state change for this part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<StyleTransition>,
    /// Per-interaction-state overrides.
    pub states: Vec<StateStyle>,
}

/// A single style property declaration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleProp {
    /// Property name in kebab-case (e.g. `background`, `font-size`).
    pub name: String,
    /// The raw value string (after token resolution if applicable).
    pub value: String,
}

/// A transition applied when a style property changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleTransition {
    /// Property whose changes should be animated.
    pub property: String,
    /// Resolved duration, such as `80ms`.
    pub duration: String,
    /// Resolved easing curve, such as `ease-out`.
    pub easing: String,
}

/// Validated application token values overlaid on Mosaic's built-in palette.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenOverrides {
    values: HashMap<String, String>,
}

/// A token-palette document could not be parsed or validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenPaletteError {
    pub message: String,
}

impl std::fmt::Display for TokenPaletteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TokenPaletteError {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TokenPaletteDocument {
    schema_version: u32,
    #[serde(default)]
    tokens: HashMap<String, String>,
    #[serde(default)]
    backends: HashMap<String, HashMap<String, String>>,
}

/// Style overrides for one built-in or model-declared state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateStyle {
    /// State name: `hover`, `pressed`, `focused`, `disabled`, `selected`, etc.
    pub state: String,
    /// The slot that owns this state, when it is model-declared.
    ///
    /// Built-in interaction and structural states omit this field so their
    /// serialized IR remains byte-compatible with pre-UI49 output — unless
    /// the component declares a same-named `bool` slot, which binds them
    /// (UI57 §4.1) and sets [`StateStyle::slot_is_bool`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// Whether the owning slot activates this state by *truthiness* rather
    /// than by equality with the state's name (UI57 §4.2).
    ///
    /// Emitters must branch on this: the enum path emits
    /// `variant === "danger"`, and applying that shape to a bool slot would
    /// emit `disabled === "disabled"`, which is always false.
    ///
    /// Defaults to `false` and is skipped when serializing, so pre-UI57 IR
    /// round-trips byte-identically.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slot_is_bool: bool,
    /// Properties that override the base in this state.
    pub props: Vec<StyleProp>,
    /// Transitions used when entering this state.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<StyleTransition>,
}

// ===========================================================================
// Compiler output
// ===========================================================================

/// The result of a successful `compile()` call.
#[derive(Debug, Clone)]
pub struct CompileOutput {
    /// The analyzed style IR.
    pub def: StyleDef,
    /// Scoped Lattice source for web-capable Mosaic targets.
    ///
    /// Lattice is a CSS superset, so the first Mosaic emission path writes
    /// CSS-compatible selectors and declarations while keeping the artifact
    /// in the repo's homegrown style language.
    pub lattice: String,
    /// Resolved style map as JSON (backend-agnostic intermediate form).
    pub style_map_json: String,
}

/// One model slot whose closed-set values may be used as mosstyle states.
///
/// This small, model-neutral input keeps `mosstyle-compiler` independent from
/// `mosmodel-compiler`; package composition converts `one-of` slots into these
/// axes before compiling a stylesheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotStateAxis {
    /// The owning slot name, for example `variant` or `size`.
    pub slot: String,
    /// The legal state names declared by that slot. Empty for every kind
    /// except [`SlotStateAxisKind::Enum`], which is the only kind that
    /// selects a state by *value*.
    pub values: Vec<String>,
    /// How this slot selects a state.
    pub kind: SlotStateAxisKind,
}

/// How a slot selects a mosstyle state.
///
/// UI49 introduced the `Enum` case: a `one-of` slot whose values name states.
/// UI57 adds `Bool`, where the slot's *name* is the state and its *truth* is
/// the selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlotStateAxisKind {
    /// A `one-of` slot. Each entry in `values` is a state name, active when
    /// the slot equals it (UI49 §4.2).
    #[default]
    Enum,
    /// A `bool` slot whose name is a built-in state. That state is active
    /// when the slot is truthy (UI57 §4.2). `values` is empty — the state
    /// name is the slot name.
    Bool,
    /// A slot whose name is a built-in state but whose type is neither
    /// `one-of` nor `bool`, so it cannot activate anything. Carried so the
    /// compiler can report it instead of dropping the state silently
    /// (UI57 §4.1).
    Incompatible,
}

// ===========================================================================
// Compiler errors
// ===========================================================================

/// A structured compile error from the style compiler.
#[derive(Debug, Clone, PartialEq)]
pub struct CompileError {
    pub kind: ErrorKind,
    pub message: String,
}

/// Error kinds for the mosstyle compiler (§9 of UI15-mosstyle.md).
#[derive(Debug, Clone, PartialEq)]
pub enum ErrorKind {
    /// A `part` block names a part not in the layout's part map.
    UnknownPart,
    /// A property name is not in the known property table.
    UnknownProperty,
    /// A state name is not in the known states list.
    UnknownState,
    /// A model-declared state shadows a built-in state.
    SlotStateBuiltInCollision,
    /// A model-declared state value is owned by more than one slot.
    AmbiguousSlotState,
    /// A slot shares a built-in state's name but has a type that cannot
    /// activate it (UI57 §4.1) — only `bool` binds by name. Reported rather
    /// than silently leaving the state unwired, which is the failure mode
    /// that produced #14639.
    SlotStateTypeMismatch,
    /// A `$token-ref` has no definition in the token map.
    UnresolvedToken,
    /// A transition names a property that is not declared in the part's base style.
    TransitionPropertyNotDeclared,
    /// A property's value is not one of its restricted set of legal values
    /// (currently only `elevation`, issue #12028 item 1) — distinct from
    /// `UnknownProperty` (a bad property *name*), this is a bad *value* for
    /// a property this compiler otherwise recognizes.
    InvalidPropertyValue,
    /// The part map passed to [`validate`] is not a well-formed moslayout
    /// part map (#22282, UI15 §9). Nothing is checked against it.
    MalformedPartMap,
    /// A value carries platform markup. mosstyle is platform-neutral: nothing
    /// in a `.msl` may be written for one backend. A value starting with `{`
    /// is never valid CSS, and on XAML it is a markup extension
    /// (`{x:Bind …}`, `{ThemeResource …}`) that a string would otherwise
    /// smuggle into the generated page.
    PlatformValue,
    /// A value has the wrong type for its property: a unit on a length, a CSS
    /// function where a colour belongs, a word outside a closed set (UI90
    /// §3.2). Raised by the v2 checker, [`v2::check`].
    TypeMismatch,
    /// The AST has an unexpected shape (internal error).
    InternalError,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for CompileError {}

// ===========================================================================
// Default token palette (UI15-mosstyle.md §1)
// ===========================================================================
//
// These values implement the dark-mode base palette from the spec.

fn default_token_map() -> HashMap<String, String> {
    let mut m = HashMap::new();
    // Colors
    m.insert("color-surface".to_string(), "#1e1e1e".to_string());
    m.insert("color-surface-hover".to_string(), "#2e2e2e".to_string());
    m.insert("color-text-primary".to_string(), "#ffffff".to_string());
    m.insert(
        "color-text-muted".to_string(),
        "rgba(255,255,255,0.6)".to_string(),
    );
    m.insert("color-accent".to_string(), "#4a90d9".to_string());
    m.insert(
        "color-border".to_string(),
        "rgba(255,255,255,0.12)".to_string(),
    );
    m.insert("color-danger".to_string(), "#e53e3e".to_string());
    // Radii
    m.insert("radius-sm".to_string(), "4px".to_string());
    m.insert("radius-md".to_string(), "8px".to_string());
    m.insert("radius-lg".to_string(), "12px".to_string());
    // Spacing
    m.insert("spacing-xs".to_string(), "4px".to_string());
    m.insert("spacing-sm".to_string(), "8px".to_string());
    m.insert("spacing-md".to_string(), "16px".to_string());
    m.insert("spacing-lg".to_string(), "24px".to_string());
    // Typography
    m.insert(
        "font-family-body".to_string(),
        "\"Inter\", system-ui".to_string(),
    );
    m.insert("font-size-sm".to_string(), "12px".to_string());
    m.insert("font-size-body".to_string(), "14px".to_string());
    m.insert("font-size-lg".to_string(), "18px".to_string());
    m.insert("font-weight-normal".to_string(), "400".to_string());
    m.insert("font-weight-bold".to_string(), "600".to_string());
    // Durations
    m.insert("duration-fast".to_string(), "80ms".to_string());
    m.insert("duration-normal".to_string(), "150ms".to_string());
    m.insert("duration-slow".to_string(), "300ms".to_string());
    m.insert("easing-out".to_string(), "ease-out".to_string());
    // Opacity
    m.insert("opacity-disabled".to_string(), "0.4".to_string());
    m
}

/// Whether `name` is one of mosstyle's built-in state names.
///
/// Exposed so callers building [`SlotStateAxis`] values from a model can tell
/// which slots participate in UI57's name-based binding without duplicating
/// the list. Duplicating it is how the two would drift.
pub fn is_built_in_state(name: &str) -> bool {
    VALID_STATES.contains(&name)
}

/// Resolve a `$token-ref` to its concrete value.
///
/// `token_name` is the name without the `$` prefix, e.g. `color-surface`.
fn resolve_token(token_name: &str, extra: &TokenOverrides) -> Option<String> {
    resolve_token_inner(token_name, extra, &mut HashSet::new())
}

fn resolve_token_inner(
    token_name: &str,
    extra: &TokenOverrides,
    visiting: &mut HashSet<String>,
) -> Option<String> {
    if !visiting.insert(token_name.to_string()) {
        return None;
    }
    let value = extra
        .values
        .get(token_name)
        .cloned()
        .or_else(|| default_token_map().get(token_name).cloned())?;
    let resolved = match value.strip_prefix('$') {
        Some(reference) if is_valid_token_name(reference) => {
            resolve_token_inner(reference, extra, visiting)
        }
        _ => Some(value),
    };
    visiting.remove(token_name);
    resolved
}

fn is_valid_token_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn validate_token_map(
    tokens: &HashMap<String, String>,
    location: &str,
) -> Result<(), TokenPaletteError> {
    for (name, value) in tokens {
        if !is_valid_token_name(name) {
            return Err(TokenPaletteError {
                message: format!(
                    "invalid token name `{name}` in {location}; expected lowercase kebab-case"
                ),
            });
        }
        if value.is_empty()
            || value
                .chars()
                .any(|c| matches!(c, '{' | '}' | ';' | '\n' | '\r' | '\0'))
        {
            return Err(TokenPaletteError {
                message: format!(
                    "invalid value for token `{name}` in {location}; values must be non-empty single declarations"
                ),
            });
        }
        if let Some(reference) = value.strip_prefix('$') {
            if !is_valid_token_name(reference) {
                return Err(TokenPaletteError {
                    message: format!("invalid token reference `{value}` in {location}"),
                });
            }
        }
    }
    Ok(())
}

impl TokenOverrides {
    /// Validate a programmatically constructed global token map.
    pub fn try_from_values(values: HashMap<String, String>) -> Result<Self, TokenPaletteError> {
        validate_token_map(&values, "tokens")?;
        let overrides = Self { values };
        for name in overrides.values.keys() {
            if resolve_token(name, &overrides).is_none() {
                return Err(TokenPaletteError {
                    message: format!("token `{name}` contains a missing or circular reference"),
                });
            }
        }
        Ok(overrides)
    }

    /// Layer a higher-precedence palette over this palette.
    ///
    /// The merged map is validated again because replacing one side of an
    /// alias can introduce a cycle even when both input palettes were valid
    /// independently. This is the primitive used by package composition:
    /// dependency defaults are lower precedence than consuming-package
    /// defaults, which are lower precedence than explicit application input.
    pub fn overlay(&self, higher: &Self) -> Result<Self, TokenPaletteError> {
        let mut values = self.values.clone();
        values.extend(higher.values.clone());
        Self::try_from_values(values)
    }
}

/// Parse a versioned JSON token palette and select overrides for `backend`.
///
/// Global `tokens` are applied first, then the matching `backends` entry. A
/// value may alias another token with a single `$token-name` reference.
pub fn parse_token_palette(
    source: &str,
    backend: Option<&str>,
) -> Result<TokenOverrides, TokenPaletteError> {
    const BACKENDS: &[&str] = &[
        "react",
        "electron",
        "swiftui",
        "qt",
        "webcomponent",
        "html",
        "xaml",
        "flutter",
        "compose",
    ];
    let document: TokenPaletteDocument =
        serde_json::from_str(source).map_err(|error| TokenPaletteError {
            message: format!("invalid token palette JSON: {error}"),
        })?;
    if document.schema_version != 1 {
        return Err(TokenPaletteError {
            message: format!(
                "unsupported token palette schema_version {}; expected 1",
                document.schema_version
            ),
        });
    }
    validate_token_map(&document.tokens, "tokens")?;
    for (name, tokens) in &document.backends {
        if !BACKENDS.contains(&name.as_str()) {
            return Err(TokenPaletteError {
                message: format!(
                    "unknown token palette backend `{name}`; expected one of {}",
                    BACKENDS.join(", ")
                ),
            });
        }
        validate_token_map(tokens, &format!("backends.{name}"))?;
    }

    let mut selected = document.tokens;
    if let Some(tokens) = backend.and_then(|name| document.backends.get(name)) {
        selected.extend(tokens.clone());
    }
    TokenOverrides::try_from_values(selected)
}

// ===========================================================================
// Known states and properties
// ===========================================================================

const VALID_STATES: &[&str] = &[
    // Interaction states (UI15 §3.1) — visible at runtime via input devices.
    "hover", "pressed", "focused", "disabled", "selected", "editing", "error",
    // Structural states (UI27 §5) — visible at structural positions in a
    // primitive's child list. Used by Grid's `sheet/data-row` to declare
    // alternating row backgrounds (WA4) and similar list-position patterns
    // that other primitives may grow over time. They are not interaction
    // states; the emitter resolves them at index time (`r % 2 === 0`) rather
    // than from user input.
    "even", "odd",
];

/// UI41 (issue #12028 item 1) — the two legal values of the `elevation`
/// property, mosstyle's first typed/enum-restricted property. Every other
/// property is freeform (a plain CSS-shaped string this compiler doesn't
/// interpret); `elevation` expresses *intent* ("this part should look
/// raised off the surface, or float above everything else") rather than a
/// literal shadow shape, since native shadow primitives (WinUI's
/// `ThemeShadow`, Compose's `Modifier.shadow`, Qt's `MultiEffect`) don't
/// take CSS-style blur/spread/color parameters the way `box-shadow` does.
/// `raised` covers every real usage in this repo today (cards, selected
/// nav items, static panels); `overlay` has no current caller but is the
/// natural second tier for modals/popovers/tooltips/dropdowns, which don't
/// yet declare any shadow at all.
const VALID_ELEVATION_VALUES: &[&str] = &["raised", "overlay"];

// ===========================================================================
// Tokenizer
// ===========================================================================

/// Tokenize mosstyle source text into a flat `Vec<Token>`.
///
/// Returns `Err(CompileError)` rather than panicking if the lexer encounters
/// a character it cannot recognise.  Callers such as `parse_style` propagate
/// this error upward through the `compile` pipeline.
pub fn tokenize(source: &str) -> Result<Vec<Token>, CompileError> {
    let grammar = _grammar::token_grammar();
    let mut lexer = GrammarLexer::new(source, &grammar);
    lexer.tokenize().map_err(|e| CompileError {
        kind: ErrorKind::InternalError,
        message: format!("mosstyle tokenization failed: {e}"),
    })
}

// ===========================================================================
// Parser
// ===========================================================================

/// Recursion-depth cap for the mosstyle [`GrammarParser`] — see
/// [`GrammarParser::with_max_depth`] and
/// [`parser::grammar_parser::DEFAULT_MAX_RULE_DEPTH`] for why the underlying
/// guard exists at all.
///
/// Unlike its sibling crates in the mosaic family (`mosaic-parser`,
/// `mosmodel-compiler`, `moslayout-compiler`, each of which has at least
/// one grammar rule that can nest arbitrarily deep given adversarial
/// input), the mosstyle grammar has **no recursive shape at all**: tracing
/// every rule (`style_def -> part_def -> part_item -> {state_block |
/// property_decl} -> style_value`) shows `state_block` only reaches
/// `property_decl` (a terminal), never back to `part_def`/`state_block`/
/// `style_def`, and `part_path`'s `{SLASH NAME}` repeats a *token*, not a
/// rule. The maximum static call depth is fixed (~5 rule-frames)
/// regardless of input size, so there is no adversarial deep-nesting DoS
/// vector to calibrate against.
///
/// `MAX_RULE_DEPTH` is still set to the shared crate's generic
/// [`parser::grammar_parser::DEFAULT_MAX_RULE_DEPTH`] (128) for
/// defense-in-depth and consistency with the rest of the mosaic family —
/// at 25x the grammar's real maximum call depth, it can never reject a
/// legitimate mosstyle file.
const MAX_RULE_DEPTH: usize = parser::grammar_parser::DEFAULT_MAX_RULE_DEPTH;

/// Parse mosstyle source text into a grammar AST.
pub fn parse_style(source: &str) -> Result<GrammarASTNode, String> {
    let tokens = tokenize(source).map_err(|e| e.message)?;
    let grammar = _grammar::parser_grammar();
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| format!("parse error: {e}"))
}

// ===========================================================================
// Analyzer — GrammarASTNode → StyleDef
// ===========================================================================

/// Walk the raw grammar AST and produce a typed `StyleDef`.
pub fn analyze(ast: &GrammarASTNode) -> Result<StyleDef, CompileError> {
    analyze_with_tokens(ast, &TokenOverrides::default())
}

/// Analyze a style AST while resolving `$token` references through overrides.
pub fn analyze_with_tokens(
    ast: &GrammarASTNode,
    tokens: &TokenOverrides,
) -> Result<StyleDef, CompileError> {
    let style_node = find_rule(ast, "style_def").ok_or_else(|| CompileError {
        kind: ErrorKind::InternalError,
        message: "style_def rule not found in AST".to_string(),
    })?;

    let component_name = extract_style_name(style_node)?;
    let parts = extract_parts(style_node, tokens)?;

    Ok(StyleDef {
        component_name,
        parts,
    })
}

fn extract_style_name(style_def: &GrammarASTNode) -> Result<String, CompileError> {
    let mut saw_keyword = false;
    for child in &style_def.children {
        if let ASTNodeOrToken::Token(t) = child {
            if t.type_ == TokenType::Keyword && t.value == "style" {
                saw_keyword = true;
            } else if saw_keyword && t.type_ == TokenType::Name {
                return Ok(t.value.clone());
            }
        }
    }
    Err(CompileError {
        kind: ErrorKind::InternalError,
        message: "Could not extract component name from style_def".to_string(),
    })
}

fn extract_parts(
    style_def: &GrammarASTNode,
    tokens: &TokenOverrides,
) -> Result<Vec<PartStyle>, CompileError> {
    let mut parts = Vec::new();
    for child in &style_def.children {
        if let ASTNodeOrToken::Node(n) = child {
            if n.rule_name == "part_def" {
                parts.push(analyze_part(n, tokens)?);
            }
        }
    }
    Ok(parts)
}

fn analyze_part(
    part_def: &GrammarASTNode,
    tokens: &TokenOverrides,
) -> Result<PartStyle, CompileError> {
    // part_def = KEYWORD("part") part_path LBRACE { part_item } RBRACE
    //
    // part_path = NAME { SLASH NAME }
    //   Single-segment paths (sheet) address top-level parts; multi-
    //   segment paths (sheet/cell) address sub-parts the primitive
    //   emits internally. Per UI27 §3.1. The full slash-joined path
    //   becomes the PartStyle.name and gets matched at emit time.
    let mut name: Option<String> = None;
    let mut base: Vec<StyleProp> = Vec::new();
    let mut transitions: Vec<StyleTransition> = Vec::new();
    let mut states: Vec<StateStyle> = Vec::new();

    for child in &part_def.children {
        match child {
            ASTNodeOrToken::Token(_) => {
                // KEYWORD("part") and the structural punctuation tokens
                // are consumed by the grammar without contributing to
                // the analyzed result.
            }
            ASTNodeOrToken::Node(n) => match n.rule_name.as_str() {
                "part_path" => {
                    name = Some(analyze_part_path(n));
                }
                "part_item" => {
                    // part_item contains either state_block or property_decl.
                    for item_child in &n.children {
                        if let ASTNodeOrToken::Node(inner) = item_child {
                            match inner.rule_name.as_str() {
                                "property_decl" => {
                                    base.push(analyze_property(inner, tokens)?);
                                }
                                "transition_decl" => {
                                    transitions.push(analyze_transition(inner, tokens)?);
                                }
                                "state_block" => {
                                    states.push(analyze_state(inner, tokens)?);
                                }
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            },
        }
    }

    Ok(PartStyle {
        name: name.ok_or_else(|| CompileError {
            kind: ErrorKind::InternalError,
            message: "part_def missing name".to_string(),
        })?,
        base,
        transitions,
        states,
    })
}

/// Join the NAME tokens of a `part_path` AST node with `/`. The
/// SLASH tokens between them are dropped — they were structural
/// separators, not semantic content.
fn analyze_part_path(part_path: &GrammarASTNode) -> String {
    let mut segments: Vec<String> = Vec::new();
    for child in &part_path.children {
        if let ASTNodeOrToken::Token(t) = child {
            if t.type_ == TokenType::Name {
                segments.push(t.value.clone());
            }
        }
    }
    segments.join("/")
}

fn analyze_state(
    state_block: &GrammarASTNode,
    tokens: &TokenOverrides,
) -> Result<StateStyle, CompileError> {
    // state_block = KEYWORD("state") NAME LBRACE { state_item } RBRACE
    let mut saw_keyword = false;
    let mut state_name: Option<String> = None;
    let mut props: Vec<StyleProp> = Vec::new();
    let mut transitions: Vec<StyleTransition> = Vec::new();

    for child in &state_block.children {
        match child {
            ASTNodeOrToken::Token(t) => {
                if t.type_ == TokenType::Keyword && t.value == "state" {
                    saw_keyword = true;
                } else if saw_keyword && t.type_ == TokenType::Name && state_name.is_none() {
                    state_name = Some(t.value.clone());
                }
            }
            ASTNodeOrToken::Node(n) if n.rule_name == "state_item" => {
                for item_child in &n.children {
                    if let ASTNodeOrToken::Node(inner) = item_child {
                        match inner.rule_name.as_str() {
                            "property_decl" => props.push(analyze_property(inner, tokens)?),
                            "transition_decl" => {
                                transitions.push(analyze_transition(inner, tokens)?);
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }

    Ok(StateStyle {
        state: state_name.ok_or_else(|| CompileError {
            kind: ErrorKind::InternalError,
            message: "state_block missing state name".to_string(),
        })?,
        slot: None,
        slot_is_bool: false,
        props,
        transitions,
    })
}

fn analyze_transition(
    transition_decl: &GrammarASTNode,
    tokens: &TokenOverrides,
) -> Result<StyleTransition, CompileError> {
    // transition_decl = KEYWORD("transition") NAME style_value [ style_value ] SEMICOLON
    let mut saw_keyword = false;
    let mut property: Option<String> = None;
    let mut values: Vec<String> = Vec::new();

    for child in &transition_decl.children {
        match child {
            ASTNodeOrToken::Token(t) => {
                if t.type_ == TokenType::Keyword && t.value == "transition" {
                    saw_keyword = true;
                } else if saw_keyword && t.type_ == TokenType::Name && property.is_none() {
                    property = Some(t.value.clone());
                }
            }
            ASTNodeOrToken::Node(n) if n.rule_name == "style_value" => {
                values.push(extract_style_value(n, tokens)?);
            }
            _ => {}
        }
    }

    let duration = values.first().cloned().ok_or_else(|| CompileError {
        kind: ErrorKind::InternalError,
        message: "transition_decl missing duration".to_string(),
    })?;
    let easing = values.get(1).cloned().unwrap_or_else(|| {
        resolve_token("easing-out", tokens).unwrap_or_else(|| "ease-out".to_string())
    });

    Ok(StyleTransition {
        property: property.ok_or_else(|| CompileError {
            kind: ErrorKind::InternalError,
            message: "transition_decl missing property".to_string(),
        })?,
        duration,
        easing,
    })
}

fn analyze_property(
    prop_decl: &GrammarASTNode,
    tokens: &TokenOverrides,
) -> Result<StyleProp, CompileError> {
    // property_decl = NAME COLON style_value { style_value } SEMICOLON
    //
    // Multi-value shorthand (CSS-style):
    //   border : 1px solid #3f3f46 ;
    //   margin : 4px 8px ;
    //   font   : 12px monospace ;
    // The grammar permits one or more style_value children; we join
    // their resolved strings with single spaces to produce the final
    // property value. Backends consume the joined string verbatim.
    let mut prop_name: Option<String> = None;
    let mut values: Vec<String> = Vec::new();

    for child in &prop_decl.children {
        match child {
            ASTNodeOrToken::Token(t) if t.type_ == TokenType::Name && prop_name.is_none() => {
                prop_name = Some(t.value.clone());
            }
            ASTNodeOrToken::Node(n) if n.rule_name == "style_value" => {
                values.push(extract_style_value(n, tokens)?);
            }
            _ => {}
        }
    }

    if values.is_empty() {
        return Err(CompileError {
            kind: ErrorKind::InternalError,
            message: "property_decl missing value".to_string(),
        });
    }

    Ok(StyleProp {
        name: prop_name.ok_or_else(|| CompileError {
            kind: ErrorKind::InternalError,
            message: "property_decl missing name".to_string(),
        })?,
        value: values.join(" "),
    })
}

fn extract_style_value(
    sv_ast: &GrammarASTNode,
    tokens: &TokenOverrides,
) -> Result<String, CompileError> {
    // style_value = TOKEN_REF | HASH_COLOR | DIMENSION | NUMBER | STRING | NAME
    // The AST node has one child: the matched token.
    //
    // Custom token types (TOKEN_REF, HASH_COLOR, DIMENSION) are stored by the
    // GrammarLexer as TokenType::Name with type_name = Some("TOKEN_REF"), etc.
    // Plain NAME tokens have type_name = None.
    for child in &sv_ast.children {
        if let ASTNodeOrToken::Token(t) = child {
            return match t.type_name.as_deref() {
                Some("TOKEN_REF") => {
                    // Resolve $token-name → concrete value.
                    let name = t.value.trim_start_matches('$');
                    resolve_token(name, tokens).ok_or_else(|| CompileError {
                        kind: ErrorKind::UnresolvedToken,
                        message: format!("Token '{}' not found in token map", t.value),
                    })
                }
                // HASH_COLOR, DIMENSION, NUMBER, NAME — safe by grammar constraints:
                //   HASH_COLOR: #[0-9a-fA-F]{3,8} — only hex digits
                //   DIMENSION:  number + unit suffix — alphanumeric
                //   NUMBER:     [0-9]+(\.[0-9]+)?  — digits only
                //   NAME:       [a-zA-Z][a-zA-Z0-9-]* — alphanumeric + hyphen
                // None of these can contain '}' or ';' that would break CSS rule syntax.
                //
                // STRING: the token value does NOT include its delimiters --
                // the lexer strips them and decodes the escapes, so
                // `color : "#6fb489"` arrives here as `#6fb489`.
                //
                // #15222 -- this comment used to claim the opposite, and
                // concluded that "no CSS injection is possible via the
                // grammar's STRING tokens". Both halves were wrong.
                // Verified by compiling `color : "#fff; } .evil { x: y"`:
                // the value is stored delimiter-free and, interpolated
                // verbatim, closed its Lattice rule and opened another.
                //
                // The claim was load-bearing: a helper in
                // `mosaic-package-artifact-builder` was written against it
                // and had to be removed. Consumers must therefore escape
                // for their own target -- `emit_lattice` does so in
                // `lattice_value`, and each emitter validates or quotes at
                // its own sinks.
                _ => Ok(t.value.clone()),
            };
        }
    }
    Err(CompileError {
        kind: ErrorKind::InternalError,
        message: "style_value node has no token child".to_string(),
    })
}

// ===========================================================================
// Validation
// ===========================================================================

/// Validate a `StyleDef` against the layout's part map.
///
/// `part_map_json` is the JSON output of `moslayout_compiler::compile().part_map_json`.
/// Pass `None` to skip part-existence validation.
pub fn validate(def: &StyleDef, part_map_json: Option<&str>) -> Result<(), Vec<CompileError>> {
    validate_impl(def, part_map_json, true)
}

/// Bind and validate states declared by closed-set model slots.
///
/// On success, each model-declared [`StateStyle`] records its owning slot.
/// Built-in states retain no owner. The mutable input makes that ownership
/// explicit to callers that analyze and validate in separate steps.
pub fn validate_with_slot_states(
    def: &mut StyleDef,
    part_map_json: Option<&str>,
    axes: &[SlotStateAxis],
) -> Result<(), Vec<CompileError>> {
    bind_slot_states(def, axes)?;
    validate_impl(def, part_map_json, false)
}

fn validate_impl(
    def: &StyleDef,
    part_map_json: Option<&str>,
    validate_state_names: bool,
) -> Result<(), Vec<CompileError>> {
    let mut errors = Vec::new();

    let known_parts: HashSet<String> = if let Some(json) = part_map_json {
        // A corrupted hand-off is refused before anything is checked
        // against it (#22282): an empty part set would report every part
        // unknown, or pass a part-less stylesheet vacuously.
        parse_part_names(json).map_err(|message| {
            vec![CompileError {
                kind: ErrorKind::MalformedPartMap,
                message,
            }]
        })?
    } else {
        HashSet::new()
    };
    let has_part_map = part_map_json.is_some();

    for part in &def.parts {
        // Validate part existence.
        //
        // Sub-part paths (UI27 §3.1) contain a `/` separator —
        // `sheet/cell` addresses the `cell` sub-part of the top-level
        // `sheet` part. For validation we only require the top-level
        // segment (before the first `/`) to exist in the .mll's
        // part map. The sub-part name itself is validated by the
        // primitive's known sub-part vocabulary at emit time (Grid
        // exposes cell/header-cell/header-row/data-row/etc. per
        // UI27 §5; the mosstyle compiler is intentionally agnostic
        // here so it stays primitive-agnostic).
        let lookup_name = part.name.split('/').next().unwrap_or(&part.name);
        if has_part_map && !known_parts.contains(lookup_name) {
            errors.push(CompileError {
                kind: ErrorKind::UnknownPart,
                message: format!(
                    "Unknown part '{}' — not exported by the layout (.mll)",
                    part.name
                ),
            });
        }

        // Validate state names.
        for state in &part.states {
            if validate_state_names && !VALID_STATES.contains(&state.state.as_str()) {
                errors.push(CompileError {
                    kind: ErrorKind::UnknownState,
                    message: format!(
                        "Unknown state '{}' in part '{}' — valid states: {}",
                        state.state,
                        part.name,
                        VALID_STATES.join(", ")
                    ),
                });
            }
        }

        // mosstyle is platform-neutral (MOSAIC-BACKLOG X-4): a value is never
        // markup for one backend. A value that starts with `{` is not CSS on
        // any platform, and XAML would read it as a markup extension, so a
        // quoted `"{x:Bind Secret}"` would become a live binding. Checked after
        // token resolution, so a token palette cannot carry one in either.
        for prop in part
            .base
            .iter()
            .chain(part.states.iter().flat_map(|state| state.props.iter()))
        {
            if prop.value.trim_start().starts_with('{') {
                errors.push(CompileError {
                    kind: ErrorKind::PlatformValue,
                    message: format!(
                        "Property '{}' in part '{}' has the value '{}', which is platform markup; \
                         mosstyle values must be platform-neutral (a value may not start with '{{')",
                        prop.name, part.name, prop.value
                    ),
                });
            }
        }

        // Validate `elevation`'s restricted value set (UI41, #12028 item 1)
        // — the one property this compiler type-checks rather than passing
        // through as a freeform string. Checked in both the base style and
        // every state override, matching how every other per-part check
        // above scans the whole part.
        let elevation_props = part
            .base
            .iter()
            .chain(part.states.iter().flat_map(|state| state.props.iter()));
        for prop in elevation_props {
            if prop.name == "elevation" && !VALID_ELEVATION_VALUES.contains(&prop.value.as_str()) {
                errors.push(CompileError {
                    kind: ErrorKind::InvalidPropertyValue,
                    message: format!(
                        "Invalid elevation value '{}' in part '{}' — valid values: {}",
                        prop.value,
                        part.name,
                        VALID_ELEVATION_VALUES.join(", ")
                    ),
                });
            }
        }

        // A transition can only animate a property with a stable base value.
        // This keeps every backend's lowering deterministic and catches typos
        // before a platform silently drops the animation.
        let base_properties: HashSet<&str> =
            part.base.iter().map(|prop| prop.name.as_str()).collect();
        for transition in part.transitions.iter().chain(
            part.states
                .iter()
                .flat_map(|state| state.transitions.iter()),
        ) {
            if !base_properties.contains(transition.property.as_str()) {
                errors.push(CompileError {
                    kind: ErrorKind::TransitionPropertyNotDeclared,
                    message: format!(
                        "Transition on '{}' in part '{}' references a property not declared in the part's base style",
                        transition.property, part.name
                    ),
                });
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn bind_slot_states(def: &mut StyleDef, axes: &[SlotStateAxis]) -> Result<(), Vec<CompileError>> {
    let mut errors = Vec::new();
    let mut owners: HashMap<&str, &str> = HashMap::new();

    // UI57 — a bool slot binds the built-in state that shares its name, and a
    // slot of any other type sharing that name is an error rather than a
    // silent no-op.
    let mut bool_owners: HashSet<&str> = HashSet::new();
    let mut incompatible: HashSet<&str> = HashSet::new();
    for axis in axes {
        match axis.kind {
            SlotStateAxisKind::Bool => {
                bool_owners.insert(axis.slot.as_str());
                continue;
            }
            SlotStateAxisKind::Incompatible => {
                // Reported below, and only if a stylesheet actually declares
                // the state. Sharing a built-in's name is harmless on its own
                // -- `Field` carries `slot error : text` as the error MESSAGE
                // and styles nothing, which must keep compiling.
                incompatible.insert(axis.slot.as_str());
                continue;
            }
            SlotStateAxisKind::Enum => {}
        }
        for value in &axis.values {
            if VALID_STATES.contains(&value.as_str()) {
                errors.push(CompileError {
                    kind: ErrorKind::SlotStateBuiltInCollision,
                    message: format!(
                        "Slot '{}' declares state '{}' which collides with a built-in state",
                        axis.slot, value
                    ),
                });
                continue;
            }

            if let Some(previous_owner) = owners.insert(value, &axis.slot) {
                errors.push(CompileError {
                    kind: ErrorKind::AmbiguousSlotState,
                    message: format!(
                        "State '{}' is declared by both slot '{}' and slot '{}'; each mosstyle state must have exactly one owning slot",
                        value, previous_owner, axis.slot
                    ),
                });
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    let mut declared_states = owners.keys().copied().collect::<Vec<_>>();
    declared_states.sort_unstable();
    for part in &mut def.parts {
        for state in &mut part.states {
            if VALID_STATES.contains(&state.state.as_str()) {
                // UI57 §4.1 — a built-in state binds to a same-named bool
                // slot; with no such slot it keeps its pre-UI57 unwired
                // behavior, so no stylesheet changes meaning on its own.
                if bool_owners.contains(state.state.as_str()) {
                    state.slot = Some(state.state.clone());
                    state.slot_is_bool = true;
                } else {
                    if incompatible.contains(state.state.as_str()) {
                        // The author wrote a state block that can never
                        // activate: the slot that would drive it is the wrong
                        // type. Silence here is what produced #14639.
                        errors.push(CompileError {
                            kind: ErrorKind::SlotStateTypeMismatch,
                            message: format!(
                                "Part '{}' declares 'state {}', but slot '{}' is neither a `bool` nor a `one-of` slot, so nothing can activate it; declare the slot `bool` or remove the state block",
                                part.name, state.state, state.state
                            ),
                        });
                    }
                    state.slot = None;
                    state.slot_is_bool = false;
                }
            } else if let Some(owner) = owners.get(state.state.as_str()) {
                state.slot = Some((*owner).to_string());
            } else {
                let model_states = if declared_states.is_empty() {
                    "none".to_string()
                } else {
                    declared_states.join(", ")
                };
                errors.push(CompileError {
                    kind: ErrorKind::UnknownState,
                    message: format!(
                        "Unknown state '{}' in part '{}' — built-in states: {}; model-declared states: {}",
                        state.state,
                        part.name,
                        VALID_STATES.join(", "),
                        model_states
                    ),
                });
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Read the exported part names from a moslayout part map.
///
/// The map is `moslayout_compiler::compile().part_map_json`:
/// `{"component": …, "parts": [{"name": …, …}, …]}`. It is read into the
/// typed shape below, so the hand-off fails closed (#22282, UI15 §9
/// `MalformedPartMap`): not JSON, truncated, a missing `parts` array, a part
/// without a string `name`, or `parts` given twice is an error, never an
/// empty or partial set. Extra keys are ignored.
#[derive(Deserialize)]
struct PartMapDoc {
    parts: Vec<PartMapEntry>,
}

#[derive(Deserialize)]
struct PartMapEntry {
    name: String,
}

fn parse_part_names(json: &str) -> Result<HashSet<String>, String> {
    let doc: PartMapDoc = serde_json::from_str(json).map_err(|error| {
        // serde can quote the offending input, which may be huge or hold
        // control characters: cut it to 160 characters and print it with
        // `{:?}`, one bounded line that cannot forge another (CWE-117).
        let text = error.to_string();
        let cut: String = text.chars().take(160).collect();
        let more = if cut.len() < text.len() { "…" } else { "" };
        format!(
            "MalformedPartMap: the part map is not a valid moslayout part map \
             ({cut:?}{more}); refusing to validate against it"
        )
    })?;
    Ok(doc.parts.into_iter().map(|part| part.name).collect())
}

/// A style `part` block whose name doesn't EXACTLY match any part the layout
/// exports. See [`unmatched_parts`].
#[derive(Debug, Clone, PartialEq)]
pub struct UnmatchedPart {
    /// The part name exactly as written in the `.msl` (e.g. `sheet/cell`).
    pub name: String,
    /// If `name` is a sub-path `head/tail` whose `tail` IS itself an exported
    /// top-level part, the likely intended flat name — the classic stale-naming
    /// typo. `None` otherwise.
    pub suggestion: Option<String>,
}

/// Report style parts whose name is not an EXACT member of the layout's part
/// map.
///
/// This is deliberately stricter than [`validate`], which accepts a sub-path
/// `a/b` as long as its top-level `a` exists (so it stays primitive-agnostic
/// about sub-part vocabularies). That leniency is a sharp edge: a stylesheet
/// that writes `sheet/cell` when the resolved composition exports a FLAT `cell`
/// passes `validate` cleanly, yet the emitter — which looks up the flat part
/// name — finds no style and renders the element unstyled. That is exactly how
/// the VisiCalc light-theme grid lost its gridlines: `Grid.light.msl` used the
/// legacy `sheet/cell` naming that matched nothing the emitter styled, and
/// because the light theme was dead code until the web switcher rendered it,
/// nobody noticed. Callers use this to surface a build-time WARNING (or, under a
/// strict flag, an error) so the typo can't hide again.
///
/// Returns an empty vec when no part map is supplied (nothing to check against).
pub fn unmatched_parts(def: &StyleDef, part_map_json: Option<&str>) -> Vec<UnmatchedPart> {
    let json = match part_map_json {
        Some(j) => j,
        None => return Vec::new(),
    };
    // A map that cannot be read matches nothing, so every part is reported:
    // this helper has no error channel, and "none unmatched" would be a
    // silent pass (#22282). `validate` reports the malformed map itself.
    let known = parse_part_names(json).unwrap_or_default();
    let mut out = Vec::new();
    for part in &def.parts {
        if known.contains(&part.name) {
            continue; // exact match — the emitter will style it.
        }
        // Not an exact match. If this is a sub-path `head/tail` and `tail` is
        // itself an exported part, the author almost certainly meant the flat
        // `tail` (the post-U29-X1 naming) — surface that as a suggestion.
        let tail = part.name.rsplit('/').next().unwrap_or(&part.name);
        let suggestion = if tail != part.name && known.contains(tail) {
            Some(tail.to_string())
        } else {
            None
        };
        out.push(UnmatchedPart {
            name: part.name.clone(),
            suggestion,
        });
    }
    out
}

// ===========================================================================
// Full compile pipeline
// ===========================================================================

/// Compile a `.msl` source file into a `CompileOutput`.
///
/// `part_map_json` is the part map JSON produced by `moslayout_compiler`.
/// Pass `None` to skip part validation.
pub fn compile(
    source: &str,
    part_map_json: Option<&str>,
) -> Result<CompileOutput, Vec<CompileError>> {
    compile_with_tokens(source, part_map_json, &TokenOverrides::default())
}

/// Compile a `.msl` source file with application token overrides.
pub fn compile_with_tokens(
    source: &str,
    part_map_json: Option<&str>,
    tokens: &TokenOverrides,
) -> Result<CompileOutput, Vec<CompileError>> {
    let ast = parse_style(source).map_err(|e| {
        vec![CompileError {
            kind: ErrorKind::InternalError,
            message: e,
        }]
    })?;

    let def = analyze_with_tokens(&ast, tokens).map_err(|e| vec![e])?;
    validate(&def, part_map_json)?;

    let lattice = emit_lattice(&def);
    let style_map_json = emit_style_map_json(&def);

    Ok(CompileOutput {
        def,
        lattice,
        style_map_json,
    })
}

/// Compile a `.msl` source file with model-declared closed-set slot states.
pub fn compile_with_slot_states(
    source: &str,
    part_map_json: Option<&str>,
    axes: &[SlotStateAxis],
) -> Result<CompileOutput, Vec<CompileError>> {
    compile_with_tokens_and_slot_states(source, part_map_json, &TokenOverrides::default(), axes)
}

/// Compile a `.msl` source file with token overrides and model-declared states.
pub fn compile_with_tokens_and_slot_states(
    source: &str,
    part_map_json: Option<&str>,
    tokens: &TokenOverrides,
    axes: &[SlotStateAxis],
) -> Result<CompileOutput, Vec<CompileError>> {
    let ast = parse_style(source).map_err(|e| {
        vec![CompileError {
            kind: ErrorKind::InternalError,
            message: e,
        }]
    })?;

    let mut def = analyze_with_tokens(&ast, tokens).map_err(|e| vec![e])?;
    validate_with_slot_states(&mut def, part_map_json, axes)?;

    let lattice = emit_lattice(&def);
    let style_map_json = emit_style_map_json(&def);

    Ok(CompileOutput {
        def,
        lattice,
        style_map_json,
    })
}

// ===========================================================================
// Lattice emitter
// ===========================================================================

/// Emit scoped Lattice source for web-capable Mosaic backends.
///
/// This currently emits CSS-compatible Lattice. That makes the output
/// immediately consumable by the existing Lattice transpiler while keeping
/// Mosaic's authored style artifacts in Lattice instead of treating CSS as the
/// canonical style output.
/// Escape the characters that would let a style value break out of its
/// Lattice rule (#15222).
///
/// A quoted STRING in `.msl` reaches `StyleProp::value` with its delimiters
/// ALREADY STRIPPED and its escapes decoded -- `color : "#6fb489"` arrives
/// as `#6fb489`. So interpolating the value verbatim into
/// `  {name}: {value};` puts its contents into CSS structure. Authoring
///
/// ```text
///   color : "#fff; } .evil { x: y"
/// ```
///
/// emitted a rule that closes early and opens another:
///
/// ```text
///   .mos-X-p {
///     color: #fff; } .evil { x: y;
///     background: #abc;
///   }
/// ```
///
/// The comment that used to sit in `style_value` asserted the opposite --
/// that the delimiters were retained and no CSS injection was possible via
/// STRING tokens. It was wrong on both counts, and load-bearing: a helper
/// in `mosaic-package-artifact-builder` was written against it and had to
/// be removed.
///
/// Backslash escaping is CSS's own mechanism and keeps the value's text
/// intact, so a declaration that was going to be meaningless stays
/// meaningless instead of becoming structure. No authored value in the
/// corpus contains any of these characters -- 0 of 2,736 quoted values --
/// so this is hardening, not a change to any shipped stylesheet.
fn lattice_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' | ';' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            // A newline cannot be escaped into a CSS value; drop it rather
            // than emit a rule split across lines.
            '\n' | '\r' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

pub fn emit_lattice(def: &StyleDef) -> String {
    let blocks = emit_scoped_rule_blocks(def);
    if blocks.is_empty() {
        String::new()
    } else {
        format!(
            "/* Generated as Lattice by mosstyle-compiler for {}. Do not edit. */\n\n{}",
            def.component_name,
            blocks.join("\n\n")
        )
    }
}

fn emit_scoped_rule_blocks(def: &StyleDef) -> Vec<String> {
    let mut blocks: Vec<String> = Vec::new();
    let comp = &def.component_name;

    for part in &def.parts {
        let class = format!(".mos-{}-{}", comp, part.name);

        // Base styles.
        if !part.base.is_empty() || !part.transitions.is_empty() {
            let mut props: Vec<String> = part
                .base
                .iter()
                .map(|p| format!("  {}: {};", p.name, lattice_value(&p.value)))
                .collect();
            if let Some(transition) = format_transitions(&part.transitions) {
                props.push(format!("  transition: {transition};"));
            }
            blocks.push(format!("{} {{\n{}\n}}", class, props.join("\n")));
        }

        // State overrides.
        for state in &part.states {
            if state.props.is_empty() && state.transitions.is_empty() {
                continue;
            }
            let selector = match state.state.as_str() {
                "hover" => format!("{}:hover", class),
                "pressed" => format!("{}:active", class),
                "focused" => format!("{}:focus-visible", class),
                "disabled" => format!("{}.disabled", class),
                "selected" => format!("{}.selected", class),
                "editing" => format!("{}.editing", class),
                "error" => format!("{}.error", class),
                other => format!("{}.{}", class, other),
            };
            let mut props: Vec<String> = state
                .props
                .iter()
                .map(|p| format!("  {}: {};", p.name, lattice_value(&p.value)))
                .collect();
            if let Some(transition) = format_transitions(&state.transitions) {
                props.push(format!("  transition: {transition};"));
            }
            blocks.push(format!("{} {{\n{}\n}}", selector, props.join("\n")));
        }
    }

    blocks
}

fn format_transitions(transitions: &[StyleTransition]) -> Option<String> {
    if transitions.is_empty() {
        return None;
    }
    Some(
        transitions
            .iter()
            .map(|transition| {
                format!(
                    "{} {} {}",
                    transition.property, transition.duration, transition.easing
                )
            })
            .collect::<Vec<_>>()
            .join(", "),
    )
}

/// Emit the backend-agnostic style map as JSON.
pub fn emit_style_map_json(def: &StyleDef) -> String {
    // Use serde_json for serialisation so that all string values are
    // properly escaped.  Hand-rolling JSON with format!() is unsafe:
    // a prop value containing '"' or '\' would produce malformed JSON
    // that silently corrupts downstream consumers.
    //
    // StyleDef, PartStyle, StyleProp, and StateStyle all derive Serialize,
    // so no extra configuration is required.
    serde_json::to_string_pretty(def)
        .unwrap_or_else(|e| format!("{{\"error\": \"serialisation failed: {e}\"}}"))
}

// ===========================================================================
// AST walking helpers
// ===========================================================================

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

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    // ── Tokenizer ────────────────────────────────────────────────────────────

    #[test]
    fn test_tokenize_keywords() {
        let src = "style Grid { part root { } }";
        let tokens = tokenize(src).expect("tokenize failed");
        let values: Vec<_> = tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .map(|t| (t.value.as_str(), t.type_))
            .collect();
        // "style" and "part" should be Keyword tokens; "Grid" and "root" Name.
        assert_eq!(values[0], ("style", TokenType::Keyword));
        assert_eq!(values[1], ("Grid", TokenType::Name));
        assert_eq!(values[2], ("{", TokenType::LBrace));
        assert_eq!(values[3], ("part", TokenType::Keyword));
        assert_eq!(values[4], ("root", TokenType::Name));
    }

    #[test]
    fn test_tokenize_dimension() {
        let src = "border-width: 4px ;";
        let tokens = tokenize(src).expect("tokenize failed");
        let non_eof: Vec<_> = tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .collect();
        // "4px" should be tokenized as a custom DIMENSION token:
        //  type_ = Name (GrammarLexer uses Name for all custom types)
        //  type_name = Some("DIMENSION")
        assert_eq!(non_eof[2].value, "4px");
        assert_eq!(non_eof[2].type_, TokenType::Name);
        assert_eq!(non_eof[2].type_name.as_deref(), Some("DIMENSION"));
    }

    #[test]
    fn test_tokenize_hash_color() {
        let src = "background: #1e1e1e ;";
        let tokens = tokenize(src).expect("tokenize failed");
        let non_eof: Vec<_> = tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .collect();
        // "#1e1e1e" should be a HASH_COLOR token (type_name = Some("HASH_COLOR")).
        assert_eq!(non_eof[1].value, ":");
        assert_eq!(non_eof[2].value, "#1e1e1e");
        assert_eq!(non_eof[2].type_name.as_deref(), Some("HASH_COLOR"));
    }

    #[test]
    fn test_tokenize_token_ref() {
        let src = "background: $color-surface ;";
        let tokens = tokenize(src).expect("tokenize failed");
        let non_eof: Vec<_> = tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .collect();
        // "$color-surface" should be a TOKEN_REF token (type_name = Some("TOKEN_REF")).
        assert_eq!(non_eof[2].value, "$color-surface");
        assert_eq!(non_eof[2].type_name.as_deref(), Some("TOKEN_REF"));
    }

    // ── Parser + Analyzer ────────────────────────────────────────────────────

    fn parse_and_analyze(src: &str) -> StyleDef {
        let ast = parse_style(src).expect("parse failed");
        analyze(&ast).expect("analyze failed")
    }

    #[test]
    fn test_minimal_style() {
        let src = "style Grid { }";
        let def = parse_and_analyze(src);
        assert_eq!(def.component_name, "Grid");
        assert!(def.parts.is_empty());
    }

    #[test]
    fn test_part_with_property() {
        let src = r#"
          style Grid {
            part root {
              background: #ffffff ;
            }
          }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(def.parts.len(), 1);
        assert_eq!(def.parts[0].name, "root");
        assert_eq!(def.parts[0].base.len(), 1);
        assert_eq!(def.parts[0].base[0].name, "background");
        assert_eq!(def.parts[0].base[0].value, "#ffffff");
    }

    #[test]
    fn test_token_ref_resolves() {
        let src = r#"
          style Grid {
            part root {
              background: $color-surface ;
            }
          }
        "#;
        let def = parse_and_analyze(src);
        // Token $color-surface should resolve to the default palette value.
        assert_eq!(def.parts[0].base[0].value, "#1e1e1e");
    }

    #[test]
    fn test_state_block() {
        // Note: rgba() function calls require a v2 grammar extension.
        // v1 supports hex colors, dimensions, numbers, strings, and identifiers.
        let src = r#"
          style Grid {
            part cell {
              background: transparent ;
              state hover {
                background: #f5f5f5 ;
              }
            }
          }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(def.parts[0].states.len(), 1);
        assert_eq!(def.parts[0].states[0].state, "hover");
        assert_eq!(def.parts[0].states[0].props[0].name, "background");
    }

    #[test]
    fn test_transition_resolves_tokens() {
        let src = r#"
          style Button {
            part root {
              background: #1e1e1e ;
              transition background $duration-fast $easing-out ;
            }
          }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(
            def.parts[0].transitions,
            vec![StyleTransition {
                property: "background".to_string(),
                duration: "80ms".to_string(),
                easing: "ease-out".to_string(),
            }]
        );
    }

    #[test]
    fn test_transition_defaults_to_ease_out() {
        let src = r#"
          style Button {
            part root {
              opacity: 1 ;
              transition opacity $duration-normal ;
            }
          }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(def.parts[0].transitions[0].duration, "150ms");
        assert_eq!(def.parts[0].transitions[0].easing, "ease-out");
    }

    #[test]
    fn test_state_local_transition() {
        let src = r#"
          style Button {
            part root {
              background: #1e1e1e ;
              state hover {
                background: #2e2e2e ;
                transition background 150ms linear ;
              }
            }
          }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(
            def.parts[0].states[0].transitions,
            vec![StyleTransition {
                property: "background".to_string(),
                duration: "150ms".to_string(),
                easing: "linear".to_string(),
            }]
        );
    }

    #[test]
    fn test_dimension_value() {
        let src = r#"
          style Grid {
            part root { border-width: 1px ; }
          }
        "#;
        let def = parse_and_analyze(src);
        assert_eq!(def.parts[0].base[0].value, "1px");
    }

    #[test]
    fn viewport_dimensions_preserve_unit_adjacency() {
        for value in ["100vh", "50vw", "12.5vmin", "75vmax", "4px", "100%"] {
            let src = format!("style Grid {{ part root {{ min-height: {value}; }} }}");
            let def = parse_and_analyze(&src);
            assert_eq!(def.parts[0].base[0].value, value);
        }
    }

    // ── Lattice emitter ──────────────────────────────────────────────────────

    #[test]
    fn test_lattice_base_class() {
        let src = r#"
          style Button {
            part root {
              background: #1e1e1e ;
              border-radius: 4px ;
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        assert!(result.lattice.contains(".mos-Button-root"));
        assert!(result.lattice.contains("background: #1e1e1e"));
        assert!(result.lattice.contains("border-radius: 4px"));
    }

    #[test]
    fn test_lattice_hover_state() {
        let src = r#"
          style Button {
            part root {
              background: #1e1e1e ;
              state hover { background: #2e2e2e ; }
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        assert!(result.lattice.contains(".mos-Button-root:hover"));
        assert!(result.lattice.contains("background: #2e2e2e"));
    }

    #[test]
    fn test_lattice_emits_transitions_in_authored_order() {
        let src = r#"
          style Button {
            part root {
              background: #1e1e1e ;
              border-color: #333333 ;
              transition background $duration-fast $easing-out ;
              transition border-color $duration-normal linear ;
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        assert!(result
            .lattice
            .contains("transition: background 80ms ease-out, border-color 150ms linear;"));
    }

    #[test]
    fn test_state_local_transition_emits_in_state_rule() {
        let src = r#"
          style Button {
            part root {
              opacity: 1 ;
              state disabled {
                opacity: 0.4 ;
                transition opacity 300ms ease-in ;
              }
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        let disabled_rule = result
            .lattice
            .split(".mos-Button-root.disabled")
            .nth(1)
            .expect("disabled rule");
        assert!(disabled_rule.contains("transition: opacity 300ms ease-in;"));
    }

    #[test]
    fn test_lattice_disabled_class_selector() {
        let src = r#"
          style Button {
            part root {
              background: #1e1e1e ;
              state disabled { opacity: 0.4 ; }
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        // disabled emits a class selector so app state can drive it.
        assert!(result.lattice.contains(".mos-Button-root.disabled"));
    }

    #[test]
    fn test_lattice_has_preamble() {
        let src = "style Grid { part root { background: #1e1e1e ; } }";
        let result = compile(src, None).unwrap();
        assert!(result.lattice.starts_with("/* Generated as Lattice"));
    }

    #[test]
    fn test_lattice_output_is_first_class_artifact() {
        let src = r#"
          style Button {
            part root {
              background: #1e1e1e ;
              border-radius: 4px ;
              state hover { background: #2e2e2e ; }
            }
          }
        "#;
        let result = compile(src, None).unwrap();

        assert!(result.lattice.starts_with("/* Generated as Lattice"));
        assert!(result.lattice.contains(".mos-Button-root"));
        assert!(result.lattice.contains(".mos-Button-root:hover"));
        assert!(result.lattice.contains("background: #2e2e2e"));
    }

    #[test]
    fn test_lattice_output_transpiles_to_css() {
        let src = r#"
          style Button {
            part root {
              background: $color-surface ;
              border-radius: 4px ;
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        let css = coding_adventures_lattice_transpiler::transpile_lattice(&result.lattice)
            .expect("mosstyle Lattice output should compile through Lattice");

        assert!(css.contains(".mos-Button-root"));
        assert!(css.contains("background: #1e1e1e"));
        assert!(css.contains("border-radius: 4px"));
    }

    // ── Multi-value shorthand ────────────────────────────────────────────────

    /// `border: 1px solid #3f3f46 ;` joins three style_values with
    /// spaces into one property value. The backends (CSS / React
    /// inline style) accept the joined form verbatim.
    #[test]
    fn test_multivalue_shorthand_border() {
        let src = r#"
          style Grid {
            part root {
              border: 1px solid #3f3f46 ;
            }
          }
        "#;
        let result = compile(src, None).expect("shorthand should compile");
        let border_prop = result
            .def
            .parts
            .iter()
            .flat_map(|p| p.base.iter())
            .find(|p| p.name == "border")
            .expect("border prop exists");
        assert_eq!(border_prop.value, "1px solid #3f3f46");
    }

    /// `margin: 4px 8px ;` — two DIMENSION values.
    #[test]
    fn test_multivalue_margin_two_dimensions() {
        let src = r#"
          style Grid {
            part root { margin: 4px 8px ; }
          }
        "#;
        let result = compile(src, None).unwrap();
        let m = result.def.parts[0]
            .base
            .iter()
            .find(|p| p.name == "margin")
            .unwrap();
        assert_eq!(m.value, "4px 8px");
    }

    /// `font: 12px monospace ;` — DIMENSION + NAME mix.
    #[test]
    fn test_multivalue_font_mixed_kinds() {
        let src = r#"
          style Grid {
            part root { font: 12px monospace ; }
          }
        "#;
        let result = compile(src, None).unwrap();
        let f = result.def.parts[0]
            .base
            .iter()
            .find(|p| p.name == "font")
            .unwrap();
        assert_eq!(f.value, "12px monospace");
    }

    /// Single-value properties remain unchanged — the multi-value
    /// shorthand grammar is back-compatible because the repetition is
    /// zero-or-more.
    #[test]
    fn test_single_value_still_works() {
        let src = "style Grid { part root { color: #ffffff ; } }";
        let result = compile(src, None).unwrap();
        let color = result.def.parts[0]
            .base
            .iter()
            .find(|p| p.name == "color")
            .unwrap();
        assert_eq!(color.value, "#ffffff");
    }

    /// Token references mix freely with literals in a shorthand:
    /// `border: 1px solid $color-border ;` resolves the token before
    /// joining.
    #[test]
    fn test_multivalue_with_token_reference() {
        let src = r#"
          style Grid {
            part root {
              border: 1px solid $color-border ;
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        let b = result.def.parts[0]
            .base
            .iter()
            .find(|p| p.name == "border")
            .unwrap();
        // $color-border resolves to "rgba(255,255,255,0.12)" per the
        // default token palette.
        assert_eq!(b.value, "1px solid rgba(255,255,255,0.12)");
    }

    // ── Validation ───────────────────────────────────────────────────────────

    #[test]
    fn test_unknown_part_error() {
        let part_map = r#"{"component":"Grid","parts":[{"name":"root","primitive":"Column"}]}"#;
        let src = r#"
          style Grid {
            part nonexistent {
              background: #ffffff ;
            }
          }
        "#;
        let result = compile(src, Some(part_map));
        assert!(result.is_err());
        let errs = result.unwrap_err();
        assert!(errs.iter().any(|e| e.kind == ErrorKind::UnknownPart));
    }

    #[test]
    fn test_transition_property_must_exist_in_base_style() {
        let src = r#"
          style Button {
            part root {
              color: #ffffff ;
              transition background $duration-fast ;
            }
          }
        "#;
        let errs = compile(src, None).unwrap_err();
        assert!(errs
            .iter()
            .any(|e| e.kind == ErrorKind::TransitionPropertyNotDeclared));
    }

    #[test]
    fn test_state_transition_property_must_exist_in_base_style() {
        let src = r#"
          style Button {
            part root {
              color: #ffffff ;
              state hover {
                background: #1e1e1e ;
                transition background $duration-fast ;
              }
            }
          }
        "#;
        let errs = compile(src, None).unwrap_err();
        assert!(errs
            .iter()
            .any(|e| e.kind == ErrorKind::TransitionPropertyNotDeclared));
    }

    #[test]
    fn test_transition_unresolved_token_is_an_error() {
        let src = r#"
          style Button {
            part root {
              opacity: 1 ;
              transition opacity $duration-instant ;
            }
          }
        "#;
        let ast = parse_style(src).expect("parse failed");
        let error = analyze(&ast).expect_err("unknown transition token should fail");
        assert_eq!(error.kind, ErrorKind::UnresolvedToken);
    }

    #[test]
    fn test_style_map_json_contains_structured_transition() {
        let src = r#"
          style Button {
            part root {
              opacity: 1 ;
              transition opacity $duration-fast ;
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&result.style_map_json).expect("valid style JSON");
        assert_eq!(
            value["parts"][0]["transitions"][0],
            serde_json::json!({
                "property": "opacity",
                "duration": "80ms",
                "easing": "ease-out"
            })
        );
    }

    // ── Sub-parts (UI27 §3) ──────────────────────────────────────────────────

    /// Slash-separated `part sheet/cell` paths parse cleanly. The
    /// PartStyle.name carries the entire `sheet/cell` string so the
    /// emitter can match it at the synthesised-element level.
    #[test]
    fn test_parse_subpart_path() {
        // NB: we deliberately use longhand `border-width / border-style /
        // border-color` triplets instead of the CSS-shorthand
        // `border: 1px solid #color` form. The current mosstyle grammar
        // accepts only one style_value per property_decl; multi-value
        // shorthand is a separate future grammar extension.
        let src = r#"
          style Grid {
            part sheet {
              background: #1e1e1e ;
            }
            part sheet/cell {
              border-width: 1px ;
              border-style: solid ;
              border-color: #3f3f46 ;
            }
            part sheet/header-cell {
              background: #2d2d30 ;
              font-weight: bold ;
            }
          }
        "#;
        let result = compile(src, None).expect("sub-parts should compile");
        let names: Vec<&str> = result.def.parts.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"sheet"));
        assert!(names.contains(&"sheet/cell"));
        assert!(names.contains(&"sheet/header-cell"));
    }

    /// Validator only checks the TOP-LEVEL segment of a sub-part path
    /// against the .mll's part map. `sheet/cell` is OK if `sheet`
    /// exists; the sub-part name `cell` is the primitive's concern.
    #[test]
    fn test_subpart_passes_when_top_level_part_exists() {
        let part_map = r#"{"component":"Grid","parts":[{"name":"sheet","primitive":"Grid"}]}"#;
        let src = r#"
          style Grid {
            part sheet { background: #1e1e1e ; }
            part sheet/cell { border-color: #3f3f46 ; }
          }
        "#;
        let result = compile(src, Some(part_map));
        assert!(
            result.is_ok(),
            "sub-part of an exported top-level part should validate"
        );
    }

    /// Conversely, a sub-part whose top-level segment is NOT in the
    /// part map still triggers UnknownPart.
    #[test]
    fn test_subpart_unknown_top_level_errors() {
        let part_map = r#"{"component":"Grid","parts":[{"name":"sheet","primitive":"Grid"}]}"#;
        let src = r#"
          style Grid {
            part nonexistent/cell { border-color: #3f3f46 ; }
          }
        "#;
        let result = compile(src, Some(part_map));
        assert!(result.is_err());
        let errs = result.unwrap_err();
        assert!(errs.iter().any(|e| e.kind == ErrorKind::UnknownPart));
    }

    /// Triple-nested paths parse — `part sheet/header/cell` is a
    /// hypothetical future case; the grammar permits arbitrary depth.
    #[test]
    fn test_deep_subpart_path() {
        let src = r#"
          style Grid {
            part sheet/header/cell { background: #2d2d30 ; }
          }
        "#;
        let result = compile(src, None).expect("deep sub-paths should compile");
        assert_eq!(result.def.parts[0].name, "sheet/header/cell");
    }

    #[test]
    fn unmatched_parts_flags_stale_subpath_naming() {
        // A stylesheet that uses the legacy `sheet/cell` sub-path naming while
        // the resolved layout exposes a FLAT `cell` (post-U29-X1). `validate`
        // accepts it (the top-level `sheet` exists), but the emitter styles the
        // flat `cell`, so `sheet/cell` targets nothing — this is exactly how the
        // VisiCalc light-theme grid lost its gridlines.
        let src = r#"
          style Grid {
            part sheet { background: #ffffff ; }
            part sheet/cell { background: #000000 ; }
          }
        "#;
        let def = compile(src, None).expect("compiles").def;
        let part_map = r#"{"component":"Grid","parts":[{"name":"sheet"},{"name":"cell"}]}"#;

        let unmatched = unmatched_parts(&def, Some(part_map));
        assert_eq!(unmatched.len(), 1, "only sheet/cell is unmatched");
        assert_eq!(unmatched[0].name, "sheet/cell");
        assert_eq!(
            unmatched[0].suggestion.as_deref(),
            Some("cell"),
            "the flat tail `cell` is a known part, so it is suggested"
        );

        // A stylesheet whose parts all match the layout exactly reports nothing.
        let ok = r#"
          style Grid {
            part sheet { background: #ffffff ; }
            part cell { background: #000000 ; }
          }
        "#;
        let ok_def = compile(ok, None).expect("compiles").def;
        assert!(
            unmatched_parts(&ok_def, Some(part_map)).is_empty(),
            "exactly-matching parts produce no warnings"
        );

        // With no part map there is nothing to check against → empty.
        assert!(unmatched_parts(&def, None).is_empty());
    }

    #[test]
    fn test_unknown_state_error() {
        let src = r#"
          style Grid {
            part root {
              background: #1e1e1e ;
              state hovered {
                background: #2e2e2e ;
              }
            }
          }
        "#;
        let result = compile(src, None);
        assert!(result.is_err());
        let errs = result.unwrap_err();
        assert!(errs.iter().any(|e| e.kind == ErrorKind::UnknownState));
    }

    #[test]
    fn model_declared_state_records_its_owning_slot() {
        let src = r#"
          style Button {
            part root {
              background: #ffffff ;
              state danger { background: #ff0000 ; }
            }
          }
        "#;
        let result = compile_with_slot_states(
            src,
            None,
            &[SlotStateAxis {
                slot: "variant".to_string(),
                values: vec!["primary".to_string(), "danger".to_string()],
                kind: SlotStateAxisKind::Enum,
            }],
        )
        .expect("one-of state should compile");

        assert_eq!(
            result.def.parts[0].states[0].slot.as_deref(),
            Some("variant")
        );
        let json: serde_json::Value =
            serde_json::from_str(&result.style_map_json).expect("valid style JSON");
        assert_eq!(json["parts"][0]["states"][0]["slot"], "variant");
    }

    // ---- UI57: built-in states bound to a bool slot ----------------

    const BOOL_STATE_SRC: &str = r#"
          style Button {
            part root {
              opacity: 1 ;
              state disabled { opacity: 0.4 ; }
            }
          }
        "#;

    #[test]
    fn bool_slot_binds_the_built_in_state_sharing_its_name() {
        let result = compile_with_slot_states(
            BOOL_STATE_SRC,
            None,
            &[SlotStateAxis {
                slot: "disabled".to_string(),
                values: Vec::new(),
                kind: SlotStateAxisKind::Bool,
            }],
        )
        .expect("bool-bound state should compile");

        let state = &result.def.parts[0].states[0];
        assert_eq!(state.slot.as_deref(), Some("disabled"));
        assert!(
            state.slot_is_bool,
            "emitters branch on this to avoid emitting `disabled == \"disabled\"`"
        );
    }

    #[test]
    fn built_in_state_without_a_matching_bool_slot_stays_unwired() {
        // The pre-UI57 behavior, pinned: no stylesheet changes meaning just
        // because UI57 exists. It only changes when the component also
        // declares the matching bool slot.
        let result = compile_with_slot_states(
            BOOL_STATE_SRC,
            None,
            &[SlotStateAxis {
                slot: "variant".to_string(),
                values: vec!["primary".to_string()],
                kind: SlotStateAxisKind::Enum,
            }],
        )
        .expect("built-in state alone should still compile");

        let state = &result.def.parts[0].states[0];
        assert_eq!(state.slot, None);
        assert!(!state.slot_is_bool);
    }

    #[test]
    fn plain_compile_leaves_built_in_states_unwired() {
        // The no-axes path must behave identically -- this is what every
        // caller that has no model does.
        let result = compile(BOOL_STATE_SRC, None).expect("should compile");
        let state = &result.def.parts[0].states[0];
        assert_eq!(state.slot, None);
        assert!(!state.slot_is_bool);
    }

    #[test]
    fn a_same_named_slot_of_the_wrong_type_is_an_error_not_a_silent_drop() {
        let errs = compile_with_slot_states(
            BOOL_STATE_SRC,
            None,
            &[SlotStateAxis {
                slot: "disabled".to_string(),
                values: Vec::new(),
                kind: SlotStateAxisKind::Incompatible,
            }],
        )
        .expect_err("a non-bool slot named after a built-in state must be reported");

        assert!(errs
            .iter()
            .any(|e| e.kind == ErrorKind::SlotStateTypeMismatch));
        // The message must name the slot, since that is what the author edits.
        assert!(errs.iter().any(|e| e.message.contains("disabled")));
    }

    #[test]
    fn a_same_named_slot_of_the_wrong_type_is_fine_when_nothing_styles_it() {
        // The toolkit's `Field` carries `slot error : text` as the error
        // MESSAGE and styles nothing. Sharing a built-in state's name is
        // harmless on its own; only an unactivatable state BLOCK is a defect.
        let src = r#"
          style Field {
            part root { opacity: 1 ; }
          }
        "#;
        let result = compile_with_slot_states(
            src,
            None,
            &[SlotStateAxis {
                slot: "error".to_string(),
                values: Vec::new(),
                kind: SlotStateAxisKind::Incompatible,
            }],
        );
        assert!(result.is_ok(), "got: {:?}", result.err());
    }

    #[test]
    fn bool_binding_does_not_disturb_enum_binding_in_the_same_component() {
        let src = r#"
          style Button {
            part root {
              opacity: 1 ;
              state danger { background: #ff0000 ; }
              state disabled { opacity: 0.4 ; }
            }
          }
        "#;
        let result = compile_with_slot_states(
            src,
            None,
            &[
                SlotStateAxis {
                    slot: "variant".to_string(),
                    values: vec!["primary".to_string(), "danger".to_string()],
                    kind: SlotStateAxisKind::Enum,
                },
                SlotStateAxis {
                    slot: "disabled".to_string(),
                    values: Vec::new(),
                    kind: SlotStateAxisKind::Bool,
                },
            ],
        )
        .expect("both axes should compile");

        let states = &result.def.parts[0].states;
        let danger = states.iter().find(|s| s.state == "danger").unwrap();
        let disabled = states.iter().find(|s| s.state == "disabled").unwrap();
        assert_eq!(danger.slot.as_deref(), Some("variant"));
        assert!(!danger.slot_is_bool);
        assert_eq!(disabled.slot.as_deref(), Some("disabled"));
        assert!(disabled.slot_is_bool);
    }

    #[test]
    fn slot_is_bool_is_absent_from_serialized_ir_when_false() {
        // Pre-UI57 IR must round-trip byte-identically, or every consumer
        // that compares serialized style JSON sees spurious diffs.
        let result = compile_with_slot_states(
            BOOL_STATE_SRC,
            None,
            &[SlotStateAxis {
                slot: "variant".to_string(),
                values: vec!["primary".to_string()],
                kind: SlotStateAxisKind::Enum,
            }],
        )
        .expect("should compile");
        assert!(
            !result.style_map_json.contains("slot_is_bool"),
            "got:\n{}",
            result.style_map_json
        );
    }

    #[test]
    fn model_aware_compile_still_rejects_undeclared_states() {
        let src = r#"
          style Button {
            part root { state warning { color: #ff0000 ; } }
          }
        "#;
        let errs = compile_with_slot_states(
            src,
            None,
            &[SlotStateAxis {
                slot: "variant".to_string(),
                values: vec!["danger".to_string()],
                kind: SlotStateAxisKind::Enum,
            }],
        )
        .expect_err("undeclared state should fail");

        assert!(errs.iter().any(|error| {
            error.kind == ErrorKind::UnknownState
                && error.message.contains("warning")
                && error.message.contains("danger")
        }));
    }

    #[test]
    fn model_state_must_not_collide_with_a_builtin_state() {
        let errors = compile_with_slot_states(
            "style Button { part root { } }",
            None,
            &[SlotStateAxis {
                slot: "variant".to_string(),
                values: vec!["disabled".to_string()],
                kind: SlotStateAxisKind::Enum,
            }],
        )
        .expect_err("built-in collision should fail");

        assert!(errors.iter().any(|error| {
            error.kind == ErrorKind::SlotStateBuiltInCollision
                && error.message.contains("variant")
                && error.message.contains("disabled")
        }));
    }

    #[test]
    fn model_state_must_have_exactly_one_owning_slot() {
        let errors = compile_with_slot_states(
            "style Button { part root { } }",
            None,
            &[
                SlotStateAxis {
                    slot: "variant".to_string(),
                    values: vec!["compact".to_string()],
                    kind: SlotStateAxisKind::Enum,
                },
                SlotStateAxis {
                    slot: "size".to_string(),
                    values: vec!["compact".to_string()],
                    kind: SlotStateAxisKind::Enum,
                },
            ],
        )
        .expect_err("ambiguous state should fail");

        assert!(errors.iter().any(|error| {
            error.kind == ErrorKind::AmbiguousSlotState
                && error.message.contains("variant")
                && error.message.contains("size")
                && error.message.contains("compact")
        }));
    }

    #[test]
    fn built_in_state_json_omits_slot_owner() {
        let src = r#"
          style Button {
            part root { state hover { color: #ffffff ; } }
          }
        "#;
        let legacy = compile(src, None).expect("legacy compile should pass");
        let model_aware =
            compile_with_slot_states(src, None, &[]).expect("model-aware compile should pass");

        assert_eq!(legacy.style_map_json, model_aware.style_map_json);
        assert!(!legacy.style_map_json.contains("\"slot\""));
    }

    /// UI41 (#12028 item 1) — `elevation: raised;` and `elevation:
    /// overlay;` are the only two legal values, and compile cleanly.
    #[test]
    fn elevation_raised_and_overlay_are_valid() {
        let src = r#"
          style Card {
            part root {
              box-shadow: "0 1px 2px rgba(0,0,0,.15)" ;
              elevation: raised ;
            }
            part popover {
              elevation: overlay ;
            }
          }
        "#;
        let result = compile(src, None);
        assert!(result.is_ok(), "expected clean compile, got {result:?}");
    }

    /// mosstyle is platform-neutral: a value that is platform markup is
    /// refused, in the base style, in a state, and through a token.
    #[test]
    fn a_platform_markup_value_is_refused() {
        for src in [
            r#"style Card { part root { background: "{ThemeResource SystemAccentColor}" ; } }"#,
            r#"style Card { part root { state hover { color: "  {x:Bind Secret}" ; } } }"#,
        ] {
            let errs = compile(src, None).expect_err(src);
            assert!(
                errs.iter().any(|e| e.kind == ErrorKind::PlatformValue && e.message.contains("platform")),
                "{src}: {errs:?}"
            );
        }
        // Through a token: a palette value is resolved before validation, so
        // a token cannot carry markup in either (refused by the palette
        // itself, or by PlatformValue once resolved).
        let mut values = HashMap::new();
        values.insert("color-accent".to_string(), "{ThemeResource SystemAccentColor}".to_string());
        match TokenOverrides::try_from_values(values) {
            // The palette itself refused the value: markup never got in.
            Err(_) => {}
            Ok(tokens) => {
                let src = r#"style Card { part root { background: $color-accent ; } }"#;
                let errs = compile_with_tokens(src, None, &tokens).expect_err("token markup");
                assert!(errs.iter().any(|e| e.kind == ErrorKind::PlatformValue), "{errs:?}");
            }
        }
        // A brace anywhere but the start is not markup, and ordinary CSS passes.
        let ok = r##"style Card { part root { font-family: "a {b}" ; background: "#0d6efd" ; } }"##;
        assert!(compile(ok, None).is_ok());
    }

    #[test]
    fn elevation_invalid_value_is_a_clear_error() {
        let src = r#"
          style Card {
            part root {
              elevation: floating ;
            }
          }
        "#;
        let result = compile(src, None);
        assert!(result.is_err());
        let errs = result.unwrap_err();
        assert!(errs
            .iter()
            .any(|e| e.kind == ErrorKind::InvalidPropertyValue));
        assert!(errs.iter().any(|e| e.message.contains("floating")
            && e.message.contains("raised")
            && e.message.contains("overlay")));
    }

    /// A part with no `elevation` declared at all is unaffected — this is
    /// today's behavior for every part in the codebase and must stay a
    /// no-op, not an implicit default.
    #[test]
    fn elevation_absent_is_not_an_error() {
        let src = r#"
          style Card {
            part root {
              background: #ffffff ;
            }
          }
        "#;
        let result = compile(src, None);
        assert!(result.is_ok(), "expected clean compile, got {result:?}");
    }

    /// `elevation` is checked in state overrides too, not just the base
    /// style — the same "scan base + every state" shape every other
    /// per-part check in `validate` already uses.
    #[test]
    fn elevation_is_validated_inside_state_overrides_too() {
        let ok = r#"
          style Card {
            part root {
              background: #ffffff ;
              state hover {
                elevation: overlay ;
              }
            }
          }
        "#;
        assert!(compile(ok, None).is_ok());

        let bad = r#"
          style Card {
            part root {
              background: #ffffff ;
              state hover {
                elevation: sky-high ;
              }
            }
          }
        "#;
        let result = compile(bad, None);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .iter()
            .any(|e| e.kind == ErrorKind::InvalidPropertyValue));
    }

    #[test]
    fn test_grid_style() {
        // rgba() is v2; use hex literals only in v1 tests.
        let src = r#"
          style Grid {
            part root {
              background: #ffffff ;
              border-color: #e0e0e0 ;
              border-width: 1px ;
            }
            part cell-grid {
              background: #1e1e1e ;
              border-color: #1a1a2e ;
              border-width: 1px ;
            }
          }
        "#;
        let result = compile(src, None).unwrap();
        let lattice = &result.lattice;
        assert!(lattice.contains(".mos-Grid-root"));
        assert!(lattice.contains(".mos-Grid-cell-grid"));
        assert!(lattice.contains("border-width: 1px"));
    }

    #[test]
    fn test_style_map_json() {
        let src = r#"
          style Grid {
            part root { background: #ffffff ; }
          }
        "#;
        let result = compile(src, None).unwrap();
        assert!(result.style_map_json.contains("\"component\": \"Grid\""));
        assert!(result.style_map_json.contains("\"root\""));
        assert!(result.style_map_json.contains("\"background\""));
    }

    #[test]
    fn token_palette_applies_global_then_backend_overrides() {
        let palette = parse_token_palette(
            r##"{
              "schema_version": 1,
              "tokens": {
                "brand-accent": "#123456",
                "button-accent": "$brand-accent"
              },
              "backends": {
                "swiftui": { "brand-accent": "#abcdef" }
              }
            }"##,
            Some("swiftui"),
        )
        .expect("valid palette");
        let src = r#"
          style Button {
            part root { background: $button-accent ; }
          }
        "#;
        let result = compile_with_tokens(src, None, &palette).expect("style compiles");
        assert_eq!(result.def.parts[0].base[0].value, "#abcdef");
    }

    #[test]
    fn token_palette_overlay_uses_higher_precedence_and_reresolves_aliases() {
        let defaults = parse_token_palette(
            r##"{
              "schema_version": 1,
              "tokens": {
                "brand-accent": "#123456",
                "button-accent": "$brand-accent"
              }
            }"##,
            None,
        )
        .unwrap();
        let app = parse_token_palette(
            r##"{
              "schema_version": 1,
              "tokens": { "brand-accent": "#abcdef" }
            }"##,
            None,
        )
        .unwrap();
        let layered = defaults.overlay(&app).expect("palettes layer");
        let output = compile_with_tokens(
            "style Button { part root { background: $button-accent ; } }",
            None,
            &layered,
        )
        .unwrap();
        assert_eq!(output.def.parts[0].base[0].value, "#abcdef");

        let higher_cycle = parse_token_palette(
            r##"{
              "schema_version": 1,
              "tokens": { "brand-accent": "$button-accent" }
            }"##,
            None,
        )
        .unwrap_err();
        assert!(higher_cycle.message.contains("missing or circular"));
    }

    #[test]
    fn token_palette_rejects_unknown_versions_backends_and_cycles() {
        let wrong_version = r#"{"schema_version":2,"tokens":{}}"#;
        assert!(parse_token_palette(wrong_version, None)
            .unwrap_err()
            .message
            .contains("expected 1"));

        let unknown_backend = r##"{
          "schema_version":1,
          "backends":{"swifuti":{"color-accent":"#ffffff"}}
        }"##;
        assert!(parse_token_palette(unknown_backend, Some("swiftui"))
            .unwrap_err()
            .message
            .contains("unknown token palette backend"));

        let cycle = r#"{
          "schema_version":1,
          "tokens":{"brand-a":"$brand-b","brand-b":"$brand-a"}
        }"#;
        assert!(parse_token_palette(cycle, None)
            .unwrap_err()
            .message
            .contains("circular"));
    }

    #[test]
    fn token_palette_rejects_declaration_injection() {
        let source = r#"{
          "schema_version":1,
          "tokens":{"color-accent":"red; display: none"}
        }"#;
        assert!(parse_token_palette(source, None)
            .unwrap_err()
            .message
            .contains("single declarations"));
    }

    /// `MAX_RULE_DEPTH` (the shared [`super::MAX_RULE_DEPTH`], set to the
    /// generic [`parser::grammar_parser::DEFAULT_MAX_RULE_DEPTH`] for
    /// defense-in-depth — see that constant's doc comment for why this
    /// grammar has no real recursive shape to calibrate against) must not
    /// reject a legitimate style file with many flat, non-nested parts and
    /// properties. Repetition (`{part_def}`, `{property_decl}`) loops
    /// rather than recurses, so breadth here costs no extra rule-frame
    /// depth regardless of count.
    #[test]
    fn many_flat_parts_and_properties_still_parse_under_the_default_cap() {
        let mut src = String::from("style Wide {\n");
        for i in 0..200 {
            src.push_str(&format!("  part p{i} {{ background: #ffffff; }}\n"));
        }
        src.push_str("}\n");
        let def = parse_and_analyze(&src);
        assert_eq!(def.parts.len(), 200);
    }
}

// =====================================================================
// #15222 -- a style value cannot break out of its Lattice rule
//
// A quoted STRING in `.msl` reaches `StyleProp::value` with its delimiters
// ALREADY STRIPPED and its escapes decoded, so interpolating it verbatim
// into `  {name}: {value};` puts its contents into CSS structure.
//
// The comment in `style_value` used to assert the opposite -- that the
// delimiters were retained, and therefore that "no CSS injection is
// possible via the grammar's STRING tokens". Both halves were wrong, and
// the claim was load-bearing: a helper in mosaic-package-artifact-builder
// was written against it and had to be removed.
// =====================================================================
#[cfg(test)]
mod lattice_escaping_tests {
    use super::*;

    fn lattice_of(msl: &str) -> String {
        compile(msl, None).expect("compiles").lattice
    }

    /// The reproduction from the issue: a value carrying `;` and braces
    /// closed its rule and opened another.
    #[test]
    fn a_value_cannot_close_its_rule_and_open_another() {
        let lattice = lattice_of(
            "style X {\n  part p { color : \"#fff; } .evil { x: y\" ; background : \"#abc\" ; }\n}\n",
        );
        assert!(
            !lattice.contains(".evil {"),
            "a value opened a new rule: {lattice}"
        );
        // The declaration that followed must still be INSIDE the rule.
        // Escaped characters are removed FIRST -- they are value text, not
        // structure, and a naive split on `}` cuts at the escaped one.
        let structural = lattice
            .replace("\\;", "")
            .replace("\\{", "")
            .replace("\\}", "");
        let rule = structural
            .split(".mos-X-p {")
            .nth(1)
            .and_then(|r| r.split('}').next())
            .expect("the rule body");
        assert!(
            rule.contains("background: #abc;"),
            "the next declaration fell outside the rule: {rule}"
        );
        // and exactly one rule was opened
        assert_eq!(
            structural.matches('{').count(),
            1,
            "a value opened an extra rule: {structural}"
        );
    }

    /// Each structural character is escaped rather than dropped, so a
    /// declaration that was going to be meaningless stays meaningless
    /// instead of becoming structure.
    #[test]
    fn structural_characters_are_escaped_not_dropped() {
        assert_eq!(lattice_value("a;b"), "a\\;b");
        assert_eq!(lattice_value("a{b}c"), "a\\{b\\}c");
        assert_eq!(lattice_value("a\\b"), "a\\\\b");
        // a newline cannot be escaped into a CSS value
        assert_eq!(lattice_value("a\nb"), "a b");
    }

    /// Ordinary values are untouched -- including the comma-bearing font
    /// stacks and `rgba()` colours the corpus actually authors.
    #[test]
    fn ordinary_values_are_untouched() {
        for value in [
            "#6fb489",
            "currentColor",
            "rgba(255,255,255,0.12)",
            "-apple-system, Segoe UI, system-ui, Helvetica Neue, Arial, sans-serif",
            "1px solid #32463b",
            "100vh",
        ] {
            assert_eq!(lattice_value(value), value, "`{value}` must be untouched");
        }
    }
}

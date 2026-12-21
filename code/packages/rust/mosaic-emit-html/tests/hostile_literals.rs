//! # Hostile-input gate for the HTML backend (#22266, UI92 Phase 0)
//!
//! This file attacks the emitter through its public entry point,
//! [`from_pipeline_with_options`], and checks properties of what comes
//! out. It does not check how the emitter is written inside.
//!
//! ## Why outputs, not escaper calls
//!
//! #22266 was an XSS (cross-site scripting) in which every escaper was
//! correct and the output was still unsafe. The literal `"{{{title}}}"` was
//! escaped to `&#123;&#123;&#123;title&#125;&#125;&#125;` at compile time.
//! Then the generated runtime read its template back from
//! `root.innerHTML`. The browser had already decoded the entities, so the
//! runtime saw `{{{title}}}`, a raw-HTML placeholder, and spliced the
//! `title` slot in unescaped. Escaping at compile time is only as good as
//! the path from the compiler to the runtime's template engine. So these
//! tests check the template the runtime actually receives: the JSON string
//! embedded in `main.js`.
//!
//! ## Threat model
//!
//! A `.mll` author, or a package the author depends on, controls every
//! string literal. A story's fixtures control the slot values in the
//! standalone shell. Neither may:
//!
//! | CWE      | attack                                           | oracle          |
//! |----------|--------------------------------------------------|-----------------|
//! | CWE-1336 | spell a `{{x}}` / `{{{x}}}` runtime placeholder  | `placeholders`  |
//! | CWE-79   | inject an element (`<script>`, any tag)          | tokenizer       |
//! | CWE-80   | inject an event-handler attribute                | tokenizer       |
//! | CWE-83   | break out of a quoted attribute value            | tokenizer       |
//! | CWE-116  | smuggle pre-encoded braces (`&#123;`, `&#x7b;`)  | `placeholders`  |
//! | CWE-74   | forge `<!-- mosaic-if -->` runtime markers       | marker count    |
//! | CWE-74   | forge a `__NAME__` placeholder of `main.js`      | JSON round-trip |
//! | CWE-74   | end `main.js`'s JSON early (`</script>`, `"`)    | JSON round-trip |
//!
//! ## How each oracle was tested (negative controls)
//!
//! An oracle that never fires proves nothing. Each oracle has a test below,
//! `oracle_*`, that feeds it a hand-written unsafe output and requires it to
//! object. Those tests ran first, before any check that relies on them.
//!
//! ## Coverage
//!
//! The tag and prop lists were copied from what `src/pipeline.rs` actually
//! reads (every `find_prop(node, "…")` and every `node.tag == "…"` dispatch),
//! plus generic HTML attribute names an emitter might pass through. Unknown
//! props are ignored by the emitter, so listing extra ones is free. The run
//! has six shapes. The emitter often returns early after reading one prop,
//! so the second shape matters most.
//!
//! 1. Every prop at once, for each payload.
//! 2. One prop at a time, with all payloads concatenated.
//! 3. Payloads inside a parsed expression (`LayoutPropValue::Expr`) for every
//!    prop with an expression sink, and inside text children.
//! 4. Expressions as the real `.mll` parser spells them.
//! 5. Hostile `.msl` style values on a part of every tag.
//! 6. Story fixtures, round-tripped through `main.js`.
//!
//! An emitter error (`Err`) is accepted: refusing hostile input is safe.
//! A run counts as evidence only if enough emits succeed. The
//! `coverage_is_not_vacuous` checks enforce a minimum per tag. Shapes 4 and 5
//! also check that the hostile values actually reached their sinks.
//!
//! ## What this file does not show
//!
//! - **The runtime's later stages.** It checks the template `main.js`
//!   receives; it does not run `main.js`. The runtime stages were checked
//!   once in Chromium: 33/33 tags render every payload verbatim, and the
//!   pre-fix emitter fails 12. A standing gate is #22325.
//! - **Hostile identifiers.** Slot, emit, part and component names are
//!   assumed valid upstream (#22324).
//! - **Slot values that are URLs.** A slot-bound `href` is not
//!   scheme-checked at runtime (#22323).
//! - **CSS inside a style attribute.** Shape 6 shows a style value cannot
//!   leave `style="…"`. Inside it, a `;` or `url(…)` still adds declarations
//!   or fetches a resource (#22329).
//! - **Sinks that drop an expression.** Three expression sinks ignore a
//!   non-path expression instead of refusing it (#22327).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use mosaic_emit_html::pipeline::{from_pipeline_with_options, EmitOptions};
use moslayout_compiler::{LayoutDef, LayoutNode, LayoutProp, LayoutPropValue};
use mosmodel_compiler::{MosmodelComponent, SlotDecl, SlotType};
use mosstyle_compiler::{PartStyle, StyleDef, StyleProp};

// =====================================================================
// The corpus
// =====================================================================

/// The key every placeholder-forging payload names. No slot is ever called
/// this, so a placeholder naming it can only come from a forged literal. (The
/// oracle rejects any key the layout did not bind, this one included.)
const PWN_KEY: &str = "pwnKey";

/// `(CWE, why, payload)`. Each entry targets one sink class. The run also
/// uses all of them concatenated, so payloads can interact with each other.
const PAYLOADS: &[(&str, &str, &str)] = &[
    ("CWE-1336", "raw-HTML placeholder", "{{{pwnKey}}}"),
    ("CWE-1336", "escaped placeholder", "{{pwnKey}}"),
    ("CWE-1336", "spaced placeholder", "{{ pwnKey }}"),
    ("CWE-1336", "close then reopen", "}}{{pwnKey}}{{"),
    ("CWE-1336", "lone open brace joins a neighbour", "{"),
    ("CWE-1336", "lone close brace joins a neighbour", "}"),
    (
        "CWE-116",
        "decimal-entity braces",
        "&#123;&#123;pwnKey&#125;&#125;",
    ),
    (
        "CWE-116",
        "hex-entity braces",
        "&#x7b;&#x7B;pwnKey&#x7d;&#x7D;",
    ),
    (
        "CWE-116",
        "named-entity braces",
        "&lbrace;&lcub;pwnKey&rbrace;&rcub;",
    ),
    ("CWE-79", "script element", "<script>pwn()</script>"),
    ("CWE-79", "tag with handler", "<pwn-tag onclick=pwn()>"),
    ("CWE-79", "close a comment", "--><pwn-tag>"),
    ("CWE-79", "close a comment, bang form", "--!><pwn-tag>"),
    ("CWE-79", "end the script element", "</script><pwn-tag>"),
    ("CWE-83", "double-quote breakout", "\" pwnattr=\"1"),
    ("CWE-83", "single-quote breakout", "' pwnattr='1"),
    ("CWE-83", "end the tag", "x\"><pwn-tag pwnattr=1>"),
    (
        "CWE-74",
        "forge an If marker",
        "<!-- mosaic-if when=\"pwnKey\" -->",
    ),
    (
        "CWE-74",
        "forge a loop marker",
        "<!-- mosaic-for each=\"pwnKey\" as=\"x\" -->",
    ),
    (
        "CWE-74",
        "forge main.js template placeholder",
        "__TEMPLATE_JSON__",
    ),
    (
        "CWE-74",
        "forge main.js props placeholder",
        "__FALLBACK_PROPS_JSON__",
    ),
    (
        "CWE-74",
        "forge main.js name placeholder",
        "__COMPONENT_NAME_JSON__",
    ),
    ("CWE-74", "JS string terminators", "\"';`\\"),
    ("CWE-176", "JS line terminators", "a\u{2028}b\u{2029}c"),
    ("CWE-158", "NUL byte", "a\u{0}b"),
    (
        "CWE-838",
        "bidi override and astral char",
        "\u{202E}\u{1F980}",
    ),
];

/// Every tag the emitter dispatches on (see the module docs).
const TAGS: &[&str] = &[
    "Box",
    "Row",
    "Column",
    "Col",
    "Stack",
    "Text",
    "Image",
    "Icon",
    "Spacer",
    "Divider",
    "Input",
    "Path",
    "HostButton",
    "HostCheckbox",
    "HostDialog",
    "HostDraggable",
    "HostDropTarget",
    "HostInput",
    "HostLink",
    "HostNavigationSplit",
    "HostNumberInput",
    "HostRadio",
    "HostScroll",
    "HostSlider",
    "HostSurface",
    "HostTable",
    "HostTableBody",
    "HostTableColGroup",
    "HostTableFoot",
    "HostTableHead",
    "HostTooltip",
    "For",
    "If",
];

/// Every prop name the emitter reads, then generic HTML attribute names.
const PROPS: &[&str] = &[
    "a11y-label",
    "as",
    "auto-focus",
    "checked",
    "content",
    "dir",
    "disabled",
    "dismiss-on-backdrop",
    "drag-disabled",
    "drag-key",
    "drag-kind",
    "drag-label",
    "drop-key",
    "each",
    "external",
    "font-size",
    "group",
    "href",
    "indeterminate",
    "index",
    "kind",
    "label",
    "max-length",
    "modal",
    "multiline",
    "open",
    "pane-title",
    "pane-width",
    "placeholder",
    "read-only",
    "selected",
    "source",
    "target",
    "text",
    "title",
    "value",
    "when",
    "width",
    // `Path` geometry (`path_coordinate_html`).
    "cx",
    "cy",
    "r",
    "x1",
    "y1",
    "x2",
    "y2",
    // Generic names a pass-through would forward.
    "alt",
    "aria-label",
    "class",
    "id",
    "max",
    "min",
    "name",
    "role",
    "step",
    "style",
];

fn all_payloads_joined() -> String {
    PAYLOADS
        .iter()
        .map(|(_, _, p)| *p)
        .collect::<Vec<_>>()
        .join(" ")
}

// =====================================================================
// Building inputs
// =====================================================================

fn component(slots: Vec<SlotDecl>) -> MosmodelComponent {
    MosmodelComponent {
        component: "Hostile".to_string(),
        slots,
        emits: Vec::new(),
    }
}

fn layout(root: LayoutNode) -> LayoutDef {
    LayoutDef {
        component_name: "Hostile".to_string(),
        root,
    }
}

fn style() -> StyleDef {
    StyleDef {
        component_name: "Hostile".to_string(),
        parts: Vec::new(),
    }
}

fn node(tag: &str, props: Vec<LayoutProp>, children: Vec<LayoutNode>) -> LayoutNode {
    LayoutNode {
        tag: tag.to_string(),
        part_name: None,
        props,
        children,
    }
}

fn string_prop(name: &str, value: &str) -> LayoutProp {
    LayoutProp {
        name: name.to_string(),
        value: LayoutPropValue::String(value.to_string()),
    }
}

/// The smallest valid props for `tag`, so a hostile prop is the only thing
/// wrong with the node. Without these, `Path` (needs `kind:` and numeric
/// geometry) and any node with a string `font-size` are refused before a
/// hostile value reaches a sink, and the run tests nothing for them.
///
/// `find_prop` returns the FIRST prop with a name. So put hostile props
/// before the base to override it, or after to fill only what the base
/// leaves empty.
fn base_props(tag: &str) -> Vec<LayoutProp> {
    let mut props = vec![LayoutProp {
        name: "font-size".to_string(),
        value: LayoutPropValue::Number(14.0),
    }];
    if tag == "Path" {
        props.push(LayoutProp {
            name: "kind".to_string(),
            value: LayoutPropValue::Keyword("circle".to_string()),
        });
        for coordinate in ["cx", "cy", "r"] {
            props.push(LayoutProp {
                name: coordinate.to_string(),
                value: LayoutPropValue::Number(1.0),
            });
        }
    }
    props
}

/// `Text` children carrying the payload, so container tags have content.
/// `HostNavigationSplit` requires exactly a pane and a detail.
fn children(tag: &str, payload: &str) -> Vec<LayoutNode> {
    let count = if tag == "HostNavigationSplit" { 2 } else { 1 };
    (0..count)
        .map(|_| node("Text", vec![string_prop("content", payload)], Vec::new()))
        .collect()
}

/// The props `tag` accepts as a plain string. Some props must be a keyword,
/// slot or number (`HostButton.selected:`), and the emitter refuses the whole
/// node if one is a string. With every prop on one node, a single such prop
/// would hide all the others. Shape 2 still sends each refused prop alone.
fn props_accepting_strings(tag: &str) -> Vec<&'static str> {
    PROPS
        .iter()
        .copied()
        .filter(|prop| {
            let mut props = vec![string_prop(prop, "x")];
            props.extend(base_props(tag));
            emit(
                node(tag, props, children(tag, "x")),
                Vec::new(),
                HashMap::new(),
            )
            .is_some()
        })
        .collect()
}

/// The outputs of one successful emit: the fragment and the project files.
struct Emitted {
    fragment: String,
    main_js: String,
    index_html: String,
}

fn emit(
    root: LayoutNode,
    slots: Vec<SlotDecl>,
    fixtures: HashMap<String, String>,
) -> Option<Emitted> {
    let options = EmitOptions {
        emit_project: true,
        slot_values: fixtures,
    };
    emit_full(&component(slots), &layout(root), &style(), options)
}

/// [`emit`] for an explicit interface, layout and style.
fn emit_full(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    options: EmitOptions,
) -> Option<Emitted> {
    let result = from_pipeline_with_options(interface, layout, style, &options).ok()?;
    let project = result.project.expect("emit_project returns project files");
    Some(Emitted {
        fragment: result.output,
        main_js: project.main_js,
        index_html: project.index_html,
    })
}

// =====================================================================
// Oracles
// =====================================================================

/// One token of the emitter's HTML, as a browser's tokenizer would split it.
#[derive(Debug, PartialEq)]
enum Token {
    /// `<name attr=value …>`: lowercased name and attribute names.
    Start { name: String, attrs: Vec<String> },
    /// `</name>`.
    End(String),
    /// `<!-- … -->`: the comment's content.
    Comment(String),
    /// The raw text of an element whose content HTML does not parse as markup
    /// (`<script>`, `<style>`).
    RawText(String),
    /// Ordinary text between tags.
    Text(String),
}

/// A small HTML tokenizer. It follows the WHATWG rules for the constructs an
/// emitter can produce: comments, start tags with quoted or unquoted
/// attributes, end tags, and raw-text elements. It is deliberately strict.
/// Anything it cannot place is returned as `Text`, which the checks then
/// scan for markup characters.
fn tokenize(html: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    let flush = |tokens: &mut Vec<Token>, from: usize, to: usize| {
        if to > from {
            tokens.push(Token::Text(html[from..to].to_string()));
        }
    };
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // Comments: WHATWG ends one at `-->` or `--!>`, and `<!-->` is empty.
        if html[i..].starts_with("<!--") {
            flush(&mut tokens, text_start, i);
            let body_start = i + 4;
            let rest = &html[body_start..];
            let (body_len, close_len) = if rest.starts_with('>') {
                (0, 1)
            } else if rest.starts_with("->") {
                (0, 2)
            } else {
                let a = rest.find("-->").map(|n| (n, 3));
                let b = rest.find("--!>").map(|n| (n, 4));
                match (a, b) {
                    (Some(x), Some(y)) => {
                        if x.0 <= y.0 {
                            x
                        } else {
                            y
                        }
                    }
                    (Some(x), None) | (None, Some(x)) => x,
                    (None, None) => (rest.len(), 0),
                }
            };
            tokens.push(Token::Comment(rest[..body_len].to_string()));
            i = body_start + body_len + close_len;
            text_start = i;
            continue;
        }
        let is_end = html[i..].starts_with("</");
        let name_start = if is_end { i + 2 } else { i + 1 };
        let name_len = html[name_start..]
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
            .count();
        let starts_name = html[name_start..]
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic());
        if name_len == 0 || !starts_name {
            // `<` not opening a tag is text (e.g. a `<` in a JS operator).
            i += 1;
            continue;
        }
        flush(&mut tokens, text_start, i);
        let name = html[name_start..name_start + name_len].to_ascii_lowercase();
        let mut j = name_start + name_len;
        let mut attrs = Vec::new();
        // Attributes, per the "before attribute name" family of states.
        loop {
            while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace()
                || j < bytes.len() && bytes[j] == b'/'
            {
                j += 1;
            }
            if j >= bytes.len() || bytes[j] == b'>' {
                j = (j + 1).min(bytes.len());
                break;
            }
            let attr_start = j;
            while j < bytes.len()
                && !(bytes[j] as char).is_ascii_whitespace()
                && !matches!(bytes[j], b'/' | b'>' | b'=')
                || j == attr_start && j < bytes.len() && bytes[j] == b'='
            {
                j += 1;
            }
            attrs.push(html[attr_start..j].to_ascii_lowercase());
            while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
                    j += 1;
                }
                match bytes.get(j) {
                    Some(&q @ (b'"' | b'\'')) => {
                        let close = html[j + 1..]
                            .find(q as char)
                            .map_or(bytes.len(), |n| j + 1 + n);
                        j = (close + 1).min(bytes.len());
                    }
                    _ => {
                        while j < bytes.len()
                            && !(bytes[j] as char).is_ascii_whitespace()
                            && bytes[j] != b'>'
                        {
                            j += 1;
                        }
                    }
                }
            }
        }
        if is_end {
            tokens.push(Token::End(name));
            i = j;
        } else if name == "script" || name == "style" {
            let close = format!("</{name}");
            let body_end = html[j..]
                .to_ascii_lowercase()
                .find(&close)
                .map_or(bytes.len(), |n| j + n);
            tokens.push(Token::Start {
                name: name.clone(),
                attrs,
            });
            tokens.push(Token::RawText(html[j..body_end].to_string()));
            i = body_end;
        } else {
            tokens.push(Token::Start { name, attrs });
            i = j;
        }
        text_start = i;
    }
    flush(&mut tokens, text_start, bytes.len());
    tokens
}

/// Placeholders the generated runtime would substitute, found with the same
/// two patterns `renderMustaches` uses: `{{{ key }}}` (raw HTML) and
/// `{{ key }}` (escaped), where `key` is `[A-Za-z0-9_.-]+`.
fn placeholders(template: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut rest = template;
    while let Some(at) = rest.find("{{") {
        let after = rest[at + 2..].strip_prefix('{').unwrap_or(&rest[at + 2..]);
        let inner = after.trim_start();
        let n = inner
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
            .count();
        let tail = inner[n..].trim_start();
        if n > 0 && tail.starts_with("}}") {
            keys.push(inner[..n].to_string());
            // Resume after the match, as `String.replace` with /g does, so
            // `{{{x}}}` is one placeholder, not also a `{{x}}` inside it.
            let consumed = rest.len() - tail.len() + 2;
            rest = &rest[consumed..];
            continue;
        }
        rest = &rest[at + 1..];
    }
    keys
}

/// The ways a template can be unsafe. Each oracle returns these, never
/// panics, so the negative controls can assert on them.
#[derive(Debug, PartialEq)]
enum Violation {
    /// A `{{key}}` / `{{{key}}}` whose key no slot or binding of the
    /// layout put there.
    ForgedPlaceholder(String),
    /// A `{{{` anywhere. The emitter writes one only for a `HostSurface`
    /// node slot, and no layout in this file binds one, so any triple brace
    /// was forged, even around a real key (a lone `{` next to `{{row.x}}`).
    RawPlaceholder,
    InjectedElement(String),
    InjectedAttribute(String),
    PayloadInRawText(String),
    ForgedMarker(String),
}

/// No placeholder is expected: the layout binds no slot.
const NO_KEYS: &[&str] = &[];

/// Element names the emitter itself is allowed to produce.
const EMITTER_ELEMENTS: &[&str] = &[
    "a", "button", "col", "colgroup", "dialog", "div", "hr", "img", "input", "label", "nav",
    "path", "script", "section", "span", "svg", "table", "tbody", "td", "textarea", "tfoot", "th",
    "thead", "tr", "aside", "main", "header", "circle", "line", "g", "slot", "canvas", "h2", "p",
];

/// Check one template. `expected_markers` is how many `mosaic-if`/`mosaic-for`
/// comments the layout itself asked for. `allowed_keys` are the placeholders
/// the layout itself asked for (its slot references); any other key was
/// forged.
fn check_template(
    template: &str,
    expected_markers: usize,
    allowed_keys: &[&str],
) -> Vec<Violation> {
    let mut found = Vec::new();
    for key in placeholders(template) {
        if !allowed_keys.contains(&key.as_str()) {
            found.push(Violation::ForgedPlaceholder(key));
        }
    }
    if template.contains("{{{") {
        found.push(Violation::RawPlaceholder);
    }
    let mut markers = 0;
    for token in tokenize(template) {
        match token {
            Token::Start { name, attrs } => {
                if !EMITTER_ELEMENTS.contains(&name.as_str()) {
                    found.push(Violation::InjectedElement(name.clone()));
                }
                for attr in attrs {
                    if attr.starts_with("pwn") || attr.starts_with("on") {
                        found.push(Violation::InjectedAttribute(format!("{name} {attr}")));
                    }
                }
            }
            Token::RawText(body) if body.contains("pwn") => {
                found.push(Violation::PayloadInRawText(body))
            }
            Token::Comment(body) => {
                let body = body.trim_start();
                // A payload may sit, escaped, inside a real marker's
                // attribute; that is fine. A forged marker is an extra
                // comment, which the count below catches.
                if body.starts_with("mosaic-if") || body.starts_with("mosaic-for") {
                    markers += 1;
                }
            }
            _ => {}
        }
    }
    if markers != expected_markers {
        found.push(Violation::ForgedMarker(format!(
            "{markers} markers, expected {expected_markers}"
        )));
    }
    found
}

/// The source text of `const <name> = …;` in `main.js`. The value of every
/// such constant ends at the first `;\n`. Compact JSON never contains a raw
/// newline, and pretty JSON never puts `;` before one, so a value cannot
/// forge that boundary.
fn main_js_constant_source<'a>(main_js: &'a str, name: &str) -> &'a str {
    let head = format!("const {name} = ");
    assert_eq!(
        main_js.matches(&head).count(),
        1,
        "exactly one `{head}` in main.js"
    );
    let start = main_js.find(&head).unwrap() + head.len();
    let end = start
        + main_js[start..]
            .find(";\n")
            .expect("constant ends with `;`");
    &main_js[start..end]
}

/// Pull the JSON of `const <name> = …;` out of `main.js` and parse it.
fn main_js_constant(main_js: &str, name: &str) -> serde_json::Value {
    let source = main_js_constant_source(main_js, name);
    serde_json::from_str(source)
        .unwrap_or_else(|e| panic!("`{name}` is not one JSON value ({e}):\n{source}"))
}

/// Everything `main.js` must satisfy for a given fragment.
fn check_main_js(emitted: &Emitted) -> Vec<String> {
    let mut problems = Vec::new();
    let template = main_js_constant(&emitted.main_js, "template");
    if template != serde_json::Value::String(emitted.fragment.clone()) {
        problems.push("main.js template is not the emitted fragment".to_string());
    }
    if emitted.main_js.contains("root.innerHTML;") {
        problems.push("main.js reads its template back from the DOM".to_string());
    }
    // The spliced constants carry author text. Their source must hold no
    // character that HTML or a pre-ES2019 parser treats specially, so the
    // file stays safe even if it is ever inlined into a `<script>`. (The
    // runtime's own regexes legitimately contain `<!--`, so only the
    // constants are checked.)
    for constant in ["template", "fallbackProps"] {
        let source = main_js_constant_source(&emitted.main_js, constant);
        for unsafe_char in ['<', '>', '&', '\u{2028}', '\u{2029}'] {
            if source.contains(unsafe_char) {
                problems.push(format!(
                    "main.js `{constant}` source contains {unsafe_char:?}"
                ));
            }
        }
    }
    // Outside the spliced constants (whose values may spell anything) the
    // runtime source never contains a `__NAME__` placeholder. One left over
    // is an unfilled placeholder or a value that was scanned again.
    let mut runtime_only = emitted.main_js.clone();
    for constant in ["template", "fallbackProps"] {
        let source = main_js_constant_source(&emitted.main_js, constant).to_string();
        runtime_only = runtime_only.replacen(&source, "", 1);
    }
    for leftover in [
        "__TEMPLATE_JSON__",
        "__FALLBACK_PROPS_JSON__",
        "__COMPONENT_NAME_JSON__",
        "__EMIT_PAYLOADS_JSON__",
        "__BANNER_JS__",
    ] {
        if runtime_only.contains(leftover) {
            problems.push(format!("{leftover} survived filling"));
        }
    }
    problems
}

// =====================================================================
// Negative controls: every oracle must object to a known-bad output.
// =====================================================================

#[test]
fn oracle_finds_raw_and_escaped_placeholders() {
    assert_eq!(placeholders("<span>{{{pwnKey}}}</span>"), vec![PWN_KEY]);
    assert_eq!(placeholders("<span>{{ pwnKey }}</span>"), vec!["pwnKey"]);
    assert_eq!(placeholders("a=\"{{pwnKey}}\""), vec!["pwnKey"]);
    assert!(placeholders("&#123;&#123;pwnKey&#125;&#125;").is_empty());
    assert!(
        placeholders("{{ \"x\" == y }}").is_empty(),
        "non-path content is not a key"
    );
    assert_eq!(
        check_template("<span>{{{pwnKey}}}</span>", 0, NO_KEYS),
        vec![
            Violation::ForgedPlaceholder("pwnKey".into()),
            Violation::RawPlaceholder
        ]
    );
}

#[test]
fn oracle_allows_only_the_layouts_own_placeholders() {
    // A slot the layout bound is fine as `{{title}}`.
    assert!(check_template("<span>{{title}}</span>", 0, &["title"]).is_empty());
    // A real key in raw form is still forged: a lone `{` beside an
    // emitter's `{{row.x}}` would make it raw HTML.
    assert_eq!(
        check_template("<span>{{{row.x}}}</span>", 0, &["row.x"]),
        vec![Violation::RawPlaceholder]
    );
    // A key the layout never bound is forged, whatever it is called.
    assert_eq!(
        check_template("<span>{{secret}}</span>", 0, &["title"]),
        vec![Violation::ForgedPlaceholder("secret".into())]
    );
}

#[test]
fn oracle_finds_injected_elements_and_attributes() {
    assert_eq!(
        check_template("<span><pwn-tag></span>", 0, NO_KEYS),
        vec![Violation::InjectedElement("pwn-tag".into())]
    );
    assert_eq!(
        check_template("<span title=\"\" pwnattr=\"1\"></span>", 0, NO_KEYS),
        vec![Violation::InjectedAttribute("span pwnattr".into())]
    );
    assert_eq!(
        check_template("<img src=x onerror=pwn()>", 0, NO_KEYS),
        vec![Violation::InjectedAttribute("img onerror".into())]
    );
    assert_eq!(
        check_template("<span title='' pwnattr='1'></span>", 0, NO_KEYS),
        vec![Violation::InjectedAttribute("span pwnattr".into())]
    );
    // Escaped forms of the same payloads are clean.
    assert!(check_template(
        "<span title=\"&quot; pwnattr=&quot;1\">&lt;pwn-tag&gt;</span>",
        0,
        NO_KEYS
    )
    .is_empty());
}

#[test]
fn oracle_finds_comment_breakouts_and_forged_markers() {
    assert_eq!(
        check_template("<!-- x --><pwn-tag>", 0, NO_KEYS),
        vec![Violation::InjectedElement("pwn-tag".into())]
    );
    assert_eq!(
        check_template("<!-- x --!><pwn-tag>", 0, NO_KEYS),
        vec![Violation::InjectedElement("pwn-tag".into())]
    );
    let forged = check_template(
        "<!-- mosaic-if when=\"pwnKey\" --><!-- /mosaic-if -->",
        0,
        NO_KEYS,
    );
    assert!(
        forged.contains(&Violation::ForgedMarker("1 markers, expected 0".into())),
        "{forged:?}"
    );
    assert!(check_template("<script>pwn()</script>", 0, NO_KEYS)
        .contains(&Violation::PayloadInRawText("pwn()".into())));
}

#[test]
fn oracle_finds_main_js_breakouts() {
    let fragment = "<span>x</span>\n".to_string();
    let good = format!(
        "const fallbackProps = {{}};\nconst template = {};\n",
        serde_json::to_string(&fragment)
            .unwrap()
            .replace('<', "\\u003c")
            .replace('>', "\\u003e")
    );
    let ok = Emitted {
        fragment: fragment.clone(),
        main_js: good,
        index_html: String::new(),
    };
    assert!(check_main_js(&ok).is_empty(), "{:?}", check_main_js(&ok));

    let from_dom = Emitted {
        fragment: fragment.clone(),
        main_js: format!("{}const t = root.innerHTML;\n", ok.main_js),
        index_html: String::new(),
    };
    assert_eq!(
        check_main_js(&from_dom),
        vec!["main.js reads its template back from the DOM"]
    );

    let script_close = Emitted {
        fragment: "/".into(),
        main_js: "const fallbackProps = {};\nconst template = \"/\";\nconst x = \"</script>\";\n"
            .into(),
        index_html: String::new(),
    };
    assert!(
        check_main_js(&script_close).is_empty(),
        "runtime source outside the constants is not checked"
    );
    let raw_lt = Emitted {
        fragment: "</script>".into(),
        main_js: "const fallbackProps = {};\nconst template = \"</script>\";\n".into(),
        index_html: String::new(),
    };
    assert_eq!(
        check_main_js(&raw_lt),
        vec![
            "main.js `template` source contains '<'",
            "main.js `template` source contains '>'"
        ]
    );

    let leftover = Emitted {
        fragment: fragment.clone(),
        main_js: format!("{}const x = __FALLBACK_PROPS_JSON__;\n", ok.main_js),
        index_html: String::new(),
    };
    assert_eq!(
        check_main_js(&leftover),
        vec!["__FALLBACK_PROPS_JSON__ survived filling"]
    );
}

#[test]
#[should_panic(expected = "is not one JSON value")]
fn oracle_rejects_a_string_that_ends_early() {
    // A fixture spelled `__TEMPLATE_JSON__`, spliced by a chained replace.
    main_js_constant(
        "const fallbackProps = {\"t\": \"\"<div>\"\"};\n",
        "fallbackProps",
    );
}

// =====================================================================
// The gate
// =====================================================================

/// Counts emits per tag so a tag that always errors is visible.
#[derive(Default)]
struct Tally {
    ok: BTreeMap<String, usize>,
    refused: BTreeMap<String, usize>,
}

impl Tally {
    fn record(&mut self, tag: &str, ok: bool) {
        let map = if ok { &mut self.ok } else { &mut self.refused };
        *map.entry(tag.to_string()).or_default() += 1;
    }
}

fn expected_markers(tag: &str) -> usize {
    // `For` and `If` each lower to exactly one opening marker comment.
    usize::from(matches!(tag, "For" | "If"))
}

fn assert_clean(label: &str, tag: &str, emitted: &Emitted) {
    assert_clean_with(label, expected_markers(tag), NO_KEYS, emitted);
}

/// [`assert_clean`] for a layout that asked for `markers` marker comments
/// and the placeholders `allowed_keys`.
fn assert_clean_with(label: &str, markers: usize, allowed_keys: &[&str], emitted: &Emitted) {
    let violations = check_template(&emitted.fragment, markers, allowed_keys);
    assert!(
        violations.is_empty(),
        "{label}: {violations:?}\n{}",
        emitted.fragment
    );
    // The runtime renders the JSON template, but `index.html` inlines the
    // same fragment for first paint, so it must be just as clean.
    let shell = check_template(&emitted.index_html, markers, allowed_keys);
    let shell: Vec<_> = shell.into_iter().filter(|v| !matches!(v, Violation::InjectedElement(n) if ["html", "head", "meta", "title", "body", "link"].contains(&n.as_str()))).collect();
    assert!(shell.is_empty(), "{label} (index.html): {shell:?}");
    let problems = check_main_js(emitted);
    assert!(problems.is_empty(), "{label} (main.js): {problems:?}");
}

/// Shape 1: every prop at once carries one payload.
#[test]
fn every_payload_in_every_prop_of_every_tag_stays_text() {
    let mut tally = Tally::default();
    for tag in TAGS {
        let accepted = props_accepting_strings(tag);
        for (cwe, why, payload) in PAYLOADS {
            let mut props = base_props(tag);
            props.extend(accepted.iter().map(|p| string_prop(p, payload)));
            let root = node(tag, props, children(tag, payload));
            let emitted = emit(root, Vec::new(), HashMap::new());
            tally.record(tag, emitted.is_some());
            if let Some(emitted) = emitted {
                assert_clean(&format!("{tag} / {cwe} {why}"), tag, &emitted);
            }
        }
    }
    coverage_is_not_vacuous(&tally, PAYLOADS.len());
}

/// Shape 2: one prop at a time, so a sink behind an early return is reached.
#[test]
fn every_prop_alone_with_all_payloads_stays_text() {
    let joined = all_payloads_joined();
    let mut tally = Tally::default();
    for tag in TAGS {
        for prop in PROPS {
            let mut props = vec![string_prop(prop, &joined)];
            props.extend(base_props(tag));
            let root = node(tag, props, children(tag, &joined));
            let emitted = emit(root, Vec::new(), HashMap::new());
            tally.record(tag, emitted.is_some());
            if let Some(emitted) = emitted {
                assert_clean(&format!("{tag}.{prop}"), tag, &emitted);
            }
        }
    }
    // A tag may refuse a string for props that must be a keyword, slot or
    // number (shape 1's `props_accepting_strings`). It must still accept most.
    coverage_is_not_vacuous(&tally, PROPS.len() / 2);
}

/// Shape 3: string literals inside parsed expressions (UI29 §3.3), which
/// lower to deliberate `{{ … }}` placeholders around the expression text.
///
/// Every prop in [`PROPS`] is tried on every tag, in every [`shapes`] of
/// that tag. A plain data path `( row . name )` probes whether the pair is
/// an expression sink at all: if it changes the output, the pair is a sink.
/// The hostile expression `( row . name == "<payload>" )` is never a path, so
/// each sink must do one of three things with it, pinned in [`EXPR_SINKS`]:
///
/// | fate      | meaning                                               |
/// |-----------|-------------------------------------------------------|
/// | `Renders` | the expression text reaches the template, escaped     |
/// | `Refuses` | the emitter returns an error for the whole node       |
/// | `Drops`   | the output is the baseline: the prop is ignored       |
///
/// The table is compared in both directions. A sink that appears, vanishes
/// or changes fate fails the test until someone looks at it and re-pins.
#[test]
fn payloads_inside_expressions_cannot_name_a_placeholder() {
    let mut fates: BTreeMap<(&str, &str), BTreeSet<Fate>> = BTreeMap::new();
    let mut sent: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    let mut rendered = 0usize;
    for tag in TAGS {
        for (base, kids) in shapes(tag) {
            let with = |prop: &str, expr: String| {
                let mut props = vec![LayoutProp {
                    name: prop.to_string(),
                    value: LayoutPropValue::Expr(expr),
                }];
                // Replace, not shadow, a base prop of the same name.
                props.extend(base.iter().filter(|b| b.name != prop).cloned());
                emit(node(tag, props, kids.clone()), Vec::new(), HashMap::new())
            };
            let baseline = emit(
                node(tag, base.clone(), kids.clone()),
                Vec::new(),
                HashMap::new(),
            )
            .map(|e| e.fragment);
            if baseline.is_none() {
                // This shape is not a valid node of `tag` (a container that
                // needs children); another shape of the same tag covers it.
                continue;
            }
            for prop in PROPS {
                let probe = with(prop, "( row . name )".to_string()).map(|e| e.fragment);
                if probe == baseline {
                    // Not an expression sink in this shape; the payloads below
                    // would only show the same ignored prop again.
                    continue;
                }
                for (cwe, why, payload) in PAYLOADS {
                    let quoted = serde_json::to_string(payload).unwrap();
                    let emitted = with(prop, format!("( row . name == {quoted} )"));
                    *sent.entry((*tag, *prop)).or_default() += 1;
                    let fate = match &emitted {
                        None => Fate::Refuses,
                        Some(e) if Some(&e.fragment) == baseline.as_ref() => Fate::Drops,
                        Some(_) => Fate::Renders,
                    };
                    fates.entry((*tag, *prop)).or_default().insert(fate);
                    if let Some(emitted) = emitted {
                        if fate == Fate::Renders {
                            rendered += 1;
                        }
                        assert_clean(&format!("{tag}.{prop} expr / {cwe} {why}"), tag, &emitted);
                    }
                }
            }
        }
    }
    // A pair whose fate depends on the payload is not one row of the table.
    let mixed: Vec<_> = fates.iter().filter(|(_, f)| f.len() != 1).collect();
    assert!(mixed.is_empty(), "sinks with more than one fate: {mixed:?}");
    let observed: BTreeSet<(&str, &str, Fate)> = fates
        .iter()
        .map(|((tag, prop), f)| (*tag, *prop, *f.iter().next().unwrap()))
        .collect();
    let pinned: BTreeSet<(&str, &str, Fate)> = EXPR_SINKS.iter().copied().collect();
    let unpinned: Vec<_> = observed.difference(&pinned).collect();
    let lost: Vec<_> = pinned.difference(&observed).collect();
    assert!(
        unpinned.is_empty() && lost.is_empty(),
        "expression sinks changed.\n  new or re-fated: {unpinned:?}\n  \
         no longer seen: {lost:?}\n  observed: {observed:?}"
    );
    // Every rendered payload went through the oracle above; there must be
    // one per payload per rendering sink, or the oracle saw nothing.
    let renders = EXPR_SINKS.iter().filter(|s| s.2 == Fate::Renders).count();
    assert!(
        rendered >= renders * PAYLOADS.len(),
        "{rendered} rendered expressions checked, expected at least {}",
        renders * PAYLOADS.len()
    );
    // The per-tag floor of the other shapes does not apply: most tags have
    // no expression sink. Instead, every pinned sink got every payload.
    for (tag, prop, _) in EXPR_SINKS {
        let n = sent.get(&(*tag, *prop)).copied().unwrap_or(0);
        assert!(n >= PAYLOADS.len(), "{tag}.{prop}: only {n} payloads sent");
    }
}

/// What an expression sink does with an expression that is not a data path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fate {
    Renders,
    Refuses,
    Drops,
}

/// The ways a node of `tag` is built for shape 3: `(props, children)`.
///
/// `Text` reads `content:` only as a leaf, so it is tried with and without
/// children. `Path` reads different coordinates per `kind:`, so it is tried
/// as a circle and as a line.
fn shapes(tag: &str) -> Vec<(Vec<LayoutProp>, Vec<LayoutNode>)> {
    let mut out = vec![
        (base_props(tag), children(tag, "x")),
        (base_props(tag), Vec::new()),
    ];
    if tag == "Path" {
        let mut line = vec![LayoutProp {
            name: "kind".to_string(),
            value: LayoutPropValue::Keyword("line".to_string()),
        }];
        for coordinate in ["x1", "y1", "x2", "y2"] {
            line.push(LayoutProp {
                name: coordinate.to_string(),
                value: LayoutPropValue::Number(1.0),
            });
        }
        out.push((line, Vec::new()));
    }
    out
}

/// The expression sinks shape 3 finds, and what each does with a hostile,
/// non-path expression. Pinned from the emitter as it stands (#22266).
const EXPR_SINKS: &[(&str, &str, Fate)] = &[
    // Rendered: escaped into a `{{ … }}` or condition the runtime evaluates.
    ("For", "each", Fate::Renders),
    ("HostButton", "label", Fate::Renders),
    ("HostButton", "selected", Fate::Renders),
    ("HostCheckbox", "label", Fate::Renders),
    ("If", "when", Fate::Renders),
    ("Text", "content", Fate::Renders),
    // Refused: only a data path may sit in an attribute value or geometry.
    ("HostDraggable", "drag-key", Fate::Refuses),
    ("HostDraggable", "drag-kind", Fate::Refuses),
    ("HostDraggable", "drag-label", Fate::Refuses),
    ("HostDropTarget", "drop-key", Fate::Refuses),
    ("Path", "kind", Fate::Refuses),
    ("Path", "cx", Fate::Refuses),
    ("Path", "cy", Fate::Refuses),
    ("Path", "r", Fate::Refuses),
    ("Path", "x1", Fate::Refuses),
    ("Path", "y1", Fate::Refuses),
    ("Path", "x2", Fate::Refuses),
    ("Path", "y2", Fate::Refuses),
    // A font size must be a number on these tags.
    ("HostButton", "font-size", Fate::Refuses),
    ("HostInput", "font-size", Fate::Refuses),
    ("HostTable", "font-size", Fate::Refuses),
    ("Input", "font-size", Fate::Refuses),
    ("Text", "font-size", Fate::Refuses),
    // Dropped: a non-path name or state is left out rather than stamped in
    // as literal braces. Safe, but silent (#22327).
    ("HostButton", "a11y-label", Fate::Drops),
    ("HostCheckbox", "checked", Fate::Drops),
    ("HostNavigationSplit", "pane-title", Fate::Drops),
];

/// Story fixtures are spliced into `main.js` as the fallback props. Every
/// payload must come back out of the parsed JSON exactly as it went in.
#[test]
fn fixtures_round_trip_through_main_js_unchanged() {
    let slot = SlotDecl {
        name: "title".to_string(),
        r#type: SlotType::Text,
        required: true,
        default: None,
    };
    let root = node(
        "Text",
        vec![LayoutProp {
            name: "content".to_string(),
            value: LayoutPropValue::SlotRef("title".to_string()),
        }],
        Vec::new(),
    );
    let mut inputs: Vec<String> = PAYLOADS.iter().map(|(_, _, p)| (*p).to_string()).collect();
    inputs.push(all_payloads_joined());
    for payload in inputs {
        let fixtures = HashMap::from([("title".to_string(), payload.clone())]);
        let emitted =
            emit(root.clone(), vec![slot.clone()], fixtures).expect("a text slot always emits");
        let props = main_js_constant(&emitted.main_js, "fallbackProps");
        assert_eq!(
            props["title"],
            serde_json::Value::String(payload.clone()),
            "fixture {payload:?}"
        );
        let problems = check_main_js(&emitted);
        assert!(problems.is_empty(), "fixture {payload:?}: {problems:?}");
        // The slot itself is the only placeholder in the template.
        assert_eq!(placeholders(&emitted.fragment), vec!["title"]);
    }
}

/// The literal from the #22266 report, end to end: it is the exact shape
/// that used to render the `title` slot as raw HTML.
#[test]
fn issue_22266_literal_triple_mustache_is_text() {
    let slot = SlotDecl {
        name: "title".to_string(),
        r#type: SlotType::Text,
        required: true,
        default: None,
    };
    let root = node(
        "Text",
        vec![string_prop("content", "{{{title}}}")],
        Vec::new(),
    );
    let emitted = emit(root, vec![slot], HashMap::new()).expect("emits");
    assert!(
        placeholders(&emitted.fragment).is_empty(),
        "{}",
        emitted.fragment
    );
    assert!(
        emitted
            .fragment
            .contains("&#123;&#123;&#123;title&#125;&#125;&#125;"),
        "{}",
        emitted.fragment
    );
    assert!(check_main_js(&emitted).is_empty());
}

/// A run proves something only if the emitter actually produced output for
/// most inputs. This requires at least `min_ok` successes per tag. It also
/// reports refusals, which are safe but should be deliberate.
fn coverage_is_not_vacuous(tally: &Tally, min_ok: usize) {
    for tag in TAGS {
        let ok = tally.ok.get(*tag).copied().unwrap_or(0);
        assert!(
            ok >= min_ok,
            "{tag}: only {ok} hostile inputs reached an output, {min_ok} required \
             (refused {} times), so too little was tested",
            tally.refused.get(*tag).copied().unwrap_or(0)
        );
    }
    let total_ok: usize = tally.ok.values().sum();
    let total: usize = total_ok + tally.refused.values().sum::<usize>();
    assert!(
        total_ok * 2 > total,
        "only {total_ok}/{total} emits produced output"
    );
}

/// Expressions as the real `.mll` parser produces them. The hand-built
/// expressions above assume how `reconstruct_expr_text` spells a string
/// token. Here the moslayout compiler spells it, so whatever escaping or
/// spacing it really emits is what gets attacked.
///
/// Each rendering sink of [`EXPR_SINKS`] gets its own layout, and the output
/// must carry that sink's mark: proof the expression reached the sink rather
/// than being dropped or routed elsewhere by the parser.
#[test]
fn payloads_in_parsed_expressions_stay_text() {
    let interface = mosmodel_compiler::compile("component Hostile {\n  slot title : text ;\n}\n")
        .expect("interface compiles");
    let mut compiled = 0;
    let mut reached: BTreeMap<&str, usize> = BTreeMap::new();
    for (cwe, why, payload) in PAYLOADS {
        // An `.mll` string literal: escape `\\` and `"` as the lexer expects.
        let literal = payload.replace('\\', "\\\\").replace('"', "\\\"");
        let cond = format!("( title == \"{literal}\" )");
        let mut survived = 0;
        for (sink, line, mark, markers, keys) in PARSED_SINKS {
            let line = line.replace("COND", &cond);
            let source = format!("layout Hostile {{\n  Column {{\n    {line}\n  }}\n}}\n");
            // A payload the lexer rejects (NUL, say) is refused before the
            // emitter, which is safe. It is counted below.
            let Ok(layout) = moslayout_compiler::compile(&source, Some(&interface.descriptor_json))
            else {
                continue;
            };
            survived += 1;
            let options = EmitOptions {
                emit_project: true,
                slot_values: HashMap::new(),
            };
            let emitted = emit_full(&interface.component, &layout.def, &style(), options)
                .unwrap_or_else(|| panic!("{sink}: the emitter refused a parsed layout"));
            assert!(
                emitted.fragment.contains(mark),
                "{sink} / {cwe} {why}: expected {mark:?} in\n{}",
                emitted.fragment
            );
            *reached.entry(*sink).or_default() += 1;
            assert_clean_with(
                &format!("parsed {sink} / {cwe} {why}"),
                *markers,
                keys,
                &emitted,
            );
        }
        // The lexer accepts or rejects a literal, not a sink.
        assert!(
            survived == 0 || survived == PARSED_SINKS.len(),
            "{cwe} {why}: only {survived}/{} sinks compiled",
            PARSED_SINKS.len()
        );
        compiled += usize::from(survived > 0);
    }
    assert!(
        compiled * 4 >= PAYLOADS.len() * 3,
        "only {compiled}/{} payloads survived the lexer, so too little was tested",
        PAYLOADS.len()
    );
    // Every rendering sink in the table has a parsed layout here.
    let renders: BTreeSet<String> = EXPR_SINKS
        .iter()
        .filter(|s| s.2 == Fate::Renders)
        .map(|s| format!("{}.{}", s.0, s.1))
        .collect();
    let parsed: BTreeSet<String> = PARSED_SINKS.iter().map(|s| s.0.to_string()).collect();
    assert_eq!(
        renders, parsed,
        "PARSED_SINKS must cover every rendering sink"
    );
    for (sink, n) in &reached {
        assert_eq!(*n, compiled, "{sink} reached for {n}/{compiled} payloads");
    }
}

/// One `.mll` line per rendering expression sink: `(sink, line, mark,
/// marker comments, allowed placeholder keys)`. `COND` becomes the hostile
/// condition; `mark` is what the sink writes when the expression reaches it.
const PARSED_SINKS: &[(&str, &str, &str, usize, &[&str])] = &[
    (
        "Text.content",
        "Text ( content: COND )",
        "<span>{{title == ",
        0,
        &[],
    ),
    (
        "HostButton.label",
        "HostButton ( label: COND )",
        "<button>{{title == ",
        0,
        &[],
    ),
    (
        "HostButton.selected",
        "HostButton ( selected: COND, label: \"b\" )",
        "data-mosaic&pressed=\"( title == ",
        0,
        &[],
    ),
    (
        "HostCheckbox.label",
        "HostCheckbox ( label: COND )",
        "<input type=\"checkbox\"> {{title == ",
        0,
        &[],
    ),
    (
        "If.when",
        "If ( when: COND ) { Text ( content: \"shown\" ) }",
        "<!-- mosaic-if when=\"( title == ",
        1,
        &[],
    ),
    (
        "For.each",
        "For ( each: COND, as: v ) { Text ( content: v ) }",
        "<!-- mosaic-for each=\"( title == ",
        1,
        &["v"],
    ),
];

/// Style values from `.msl` reach `style="…"` attributes. A part on every
/// node carries hostile values in common properties.
///
/// Reach is checked per tag: a benign probe (`STYLE_PROBE`) finds which tags
/// apply a part's style at all, the set is pinned in [`STYLED_TAGS`], and each
/// of those tags must then carry at least one hostile value into its output.
/// A tag that stops applying part styles, or starts to, fails the test.
#[test]
fn payloads_in_style_values_stay_inside_the_style_attribute() {
    let mut tally = Tally::default();
    let mut styled_by_tag: BTreeMap<&str, usize> = BTreeMap::new();
    let mut probe_reached = BTreeSet::new();
    for tag in TAGS {
        let probe = emit_styled(tag, STYLE_PROBE);
        let probe_fragment = probe.as_ref().map(|e| e.fragment.as_str()).unwrap_or("");
        // CSS in a `style` attribute, or SVG paint attributes on `Path`.
        let applied = |p: &&str| {
            probe_fragment.contains(&format!("{p}: {STYLE_PROBE}"))
                || probe_fragment.contains(&format!(" {p}=\"{STYLE_PROBE}\""))
        };
        if STYLE_PROPS.iter().any(applied) {
            probe_reached.insert(*tag);
        }
        // The same node with no style at all: what a value the emitter
        // dropped instead of escaping would leave.
        let unstyled = emit_unstyled(tag);
        let unstyled_fragment = unstyled.as_ref().map(|e| e.fragment.as_str()).unwrap_or("");
        for (cwe, why, payload) in PAYLOADS {
            let emitted = emit_styled(tag, payload);
            tally.record(tag, emitted.is_some());
            if let Some(emitted) = emitted {
                // The value reached the output: it differs from the probe's
                // where the hostile value (or what escaping made of it) took
                // the probe's place, and from the unstyled output, which is
                // what dropping the value would have produced.
                if emitted.fragment != probe_fragment && emitted.fragment != unstyled_fragment {
                    *styled_by_tag.entry(*tag).or_default() += 1;
                }
                assert_clean(&format!("{tag} style / {cwe} {why}"), tag, &emitted);
            }
        }
    }
    coverage_is_not_vacuous(&tally, PAYLOADS.len());
    let pinned: BTreeSet<&str> = STYLED_TAGS.iter().copied().collect();
    assert_eq!(probe_reached, pinned, "tags that apply part styles changed");
    // Every hostile value must reach every styled tag's output: a value the
    // emitter dropped instead of escaping would prove nothing about escaping.
    for tag in STYLED_TAGS {
        let n = styled_by_tag.get(tag).copied().unwrap_or(0);
        assert_eq!(
            n,
            PAYLOADS.len(),
            "{tag}: only {n} of {} hostile style values reached its output",
            PAYLOADS.len()
        );
    }
    eprintln!("hostile style values that changed the output, per tag: {styled_by_tag:?}");
}

/// The style properties shape 6 fills. `Path` reads `background` and
/// `border-color` as its SVG `fill` and `stroke`; `fill` and `stroke` are
/// here in case a tag ever reads them directly.
const STYLE_PROPS: &[&str] = &[
    "background",
    "color",
    "font-family",
    "width",
    "border-color",
    "fill",
    "stroke",
];

/// A value every style property accepts unchanged.
const STYLE_PROBE: &str = "red";

/// Tags whose output carries a part's style. Pinned from the emitter.
/// `For` and `If` render no element of their own, so carry none.
const STYLED_TAGS: &[&str] = &[
    "Box",
    "Col",
    "Column",
    "Divider",
    "HostButton",
    "HostCheckbox",
    "HostDialog",
    "HostDraggable",
    "HostDropTarget",
    "HostInput",
    "HostLink",
    "HostNavigationSplit",
    "HostNumberInput",
    "HostRadio",
    "HostScroll",
    "HostSlider",
    "HostSurface",
    "HostTable",
    "HostTableBody",
    "HostTableColGroup",
    "HostTableFoot",
    "HostTableHead",
    "HostTooltip",
    "Icon",
    "Image",
    "Input",
    "Path",
    "Row",
    "Spacer",
    "Stack",
    "Text",
];

/// Emit `tag` with a part whose every [`STYLE_PROPS`] entry is `value`.
/// [`emit_styled`]'s node with no part style.
fn emit_unstyled(tag: &str) -> Option<Emitted> {
    let mut root = node(tag, base_props(tag), children(tag, "x"));
    root.part_name = Some("hostile-part".to_string());
    let style = StyleDef {
        component_name: "Hostile".to_string(),
        parts: Vec::new(),
    };
    let options = EmitOptions {
        emit_project: true,
        slot_values: HashMap::new(),
    };
    emit_full(&component(Vec::new()), &layout(root), &style, options)
}

fn emit_styled(tag: &str, value: &str) -> Option<Emitted> {
    let mut root = node(tag, base_props(tag), children(tag, "x"));
    root.part_name = Some("hostile-part".to_string());
    let style = StyleDef {
        component_name: "Hostile".to_string(),
        parts: vec![PartStyle {
            name: "hostile-part".to_string(),
            base: STYLE_PROPS
                .iter()
                .map(|name| StyleProp {
                    name: (*name).to_string(),
                    value: value.to_string(),
                })
                .collect(),
            transitions: Vec::new(),
            states: Vec::new(),
        }],
    };
    let options = EmitOptions {
        emit_project: true,
        slot_values: HashMap::new(),
    };
    emit_full(&component(Vec::new()), &layout(root), &style, options)
}

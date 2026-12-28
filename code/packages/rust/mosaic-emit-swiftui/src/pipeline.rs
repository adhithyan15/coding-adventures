//! # Three-file pipeline entry point for the SwiftUI backend.
//!
//! Mirrors the structural layout of `mosaic-emit-react`'s
//! [`pipeline`](https://docs.rs/mosaic-emit-react) module — same public
//! function shape (`from_pipeline`), same error variants, same section
//! emitters (event union, props/struct interface, function body, JSX/View
//! tree walker). Read alongside that crate's source if you need a side-by-
//! side comparison of how the same IR lowers to React TSX vs Swift.
//!
//! ## Why these structural choices
//!
//! - **SwiftUI uses Swift `struct`s, not closures.** The React backend
//!   emits an `export function Name({ ... }: NameProps) { return (<jsx/>); }`
//!   closure. SwiftUI's idiomatic form is a `struct NameView: View` whose
//!   stored properties are the inputs and whose `var body: some View`
//!   produces the tree. We follow that convention exactly.
//!
//! - **Slots become `let` properties.** Swift's `let` denotes an immutable
//!   stored property — a perfect match for slot semantics (the host owns
//!   the value, the component does not mutate it). For `Bool`/`Int`/`Double`
//!   primitives this is also the most efficient form (value types pass by
//!   copy, no reference counting).
//!
//! - **Event enum, not protocol or struct hierarchy.** SwiftUI events
//!   collapse cleanly into a single Swift `enum` with one `case` per emit.
//!   `case navigate(row: Int, col: Int)` matches the discriminated-union
//!   shape the React backend emits as
//!   `{ type: "navigate"; row: number; col: number }` exactly.
//!
//! - **`dispatch` is a closure property.** `let dispatch: (NameEvent) -> Void`
//!   makes the dispatch site as obvious in Swift as it is in TSX: the host
//!   provides a closure, the body invokes `dispatch(.tap)`. No delegate
//!   protocols, no `@ObservedObject` ceremony.
//!
//! ## What is NOT in this first pass
//!
//! - **`Cell` / `Column` (UI28 v3) / `Grid` v3.** Per UI28 §4.4 the
//!   SwiftUI lowering plan is `Grid → SwiftUI.Table { TableColumn(...) }`
//!   with each `Column` becoming a `TableColumn` definition and the `Cell`
//!   template becoming the row-builder closure. That entire stack is
//!   tracked as a separate follow-up PR — see the TODO at the top of
//!   `lib.rs`.
//!
//! - **Style inlining (`mosstyle::StyleDef`).** Accepted in the signature
//!   so callers can build against the stable interface, but not yet
//!   inlined into `View` modifier chains (`.background(...)`,
//!   `.padding(...)`, etc.). A future PR will read the `part` blocks and
//!   emit a modifier per CSS property using the same map shape the React
//!   backend already builds.
//!
//! - **`connects` wiring + payload-carrying emits.** Emit refs on layout
//!   nodes (`Box (onTap: emit: onTap)`) aren't yet attached to SwiftUI
//!   gesture modifiers — the `dispatch` closure is generated, but no
//!   `.onTapGesture { dispatch(.tap) }` modifier lands until the follow-up
//!   PR. Payload-carrying emits work for the *enum case shape* (so the
//!   host's switch is exhaustive) but dispatch sites still pass nothing.
//!
//! - **`Grid` (v2) primitive.** It still lowers to an
//!   `UnknownPrimitive` error today. `Stack`, `HostScroll`, `HostInput`,
//!   `HostButton`, and `Icon` have native SwiftUI lowerings; Grid gets a
//!   dedicated emitter in a follow-up.
//!
//! ## UI29 kernel partial (v0.2.0 / v0.3.0 / v0.4.0)
//!
//! All UI29 kernel primitives now have a SwiftUI lowering. The two
//! meta-primitives (`For`, `If`/`Else`) land in v0.4.0 (U29-K-swiftui)
//! via [`emit_for_swift`] and [`emit_if_swift`].
//!
//! | UI29 primitive | SwiftUI lowering                                |
//! |----------------|-------------------------------------------------|
//! | `Stack`        | `ZStack { ... }` (z-axis / overlay container)   |
//! | `HostScroll`   | `ScrollView { ... }`                            |
//! | `HostInput`    | `TextField(placeholder, text: .constant(value))` |
//! | `HostButton`   | `Button(action:) { Text(label) }`               |
//! | `HostTable`    | canonical dynamic Grid shapes use native `SwiftUI.Table`; other shapes keep the structural fallback |
//! | `For`          | `ForEach(...) { ... }` (see [`emit_for_swift`]) |
//! | `If` / `Else`  | `if cond { ... } else { ... }` (see [`emit_if_swift`]) |
//!
//! ### `HostInput` binding choice
//!
//! SwiftUI `TextField` requires a `Binding<String>`, not a plain `String`.
//! Mosaic components receive slots as immutable `let`s, so we have two
//! options:
//!
//! - **(a) `.constant(value)` wrapper** — emit `.constant(value)` and rely
//!   on the host's flux dispatch loop to push new text back through the
//!   slot. The user-visible cost is that inline typing doesn't echo
//!   character-by-character — only `onSubmit` (Enter) carries the new
//!   buffer. UI24's dispatch-driven update pattern already matches this
//!   shape.
//! - **(b) Local `@State` proxy** — wrap the body in a `@State` buffer
//!   that initialises from the slot and dispatches `onChange` per keystroke.
//!   More complex generated code; deferred.
//!
//! This PR ships option (a). Option (b) is a future enhancement.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use moslayout_compiler::{LayoutDef, LayoutNode, LayoutPropValue, ScrollAxis};
use mosmodel_compiler::{
    EmitDecl, EmitPayloadType, ListInnerType, MosmodelComponent, SlotDecl, SlotDefault, SlotType,
};
use mosstyle_compiler::{StyleDef, StyleProp, StyleTransition};

// =====================================================================
// Public API
// =====================================================================

/// The result of compiling a three-file pipeline triple to a SwiftUI
/// `.swift` file.
///
/// Mirrors `mosaic_emit_react::pipeline::PipelineEmitResult` so callers can
/// treat both backends uniformly through generic adapters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineEmitResult {
    /// The complete Swift source. UTF-8, terminated by a trailing newline.
    pub output: String,
    /// The component's PascalCase name (matches the source `.mil` / `.mll`
    /// component name; the generated Swift `View` struct is named
    /// `{component_name}View`).
    pub component_name: String,
}

#[cfg(test)]
mod letter_spacing_tests {
    use super::*;

    #[test]
    fn css_em_tracking_lowers_to_swiftui_points() {
        let props = vec![
            StyleProp {
                name: "font-size".into(),
                value: "22px".into(),
            },
            StyleProp {
                name: "letter-spacing".into(),
                value: "-0.02em".into(),
            },
        ];

        let (chain, dropped) =
            swiftui_modifier_chain_with_drops(&props, &[], &[], 0, None);

        assert!(chain.contains(".tracking(-0.44)"), "{chain}");
        assert!(dropped.is_empty(), "{dropped:?}");
    }

    #[test]
    fn uppercase_text_transform_lowers_to_text_case() {
        let props = vec![StyleProp {
            name: "text-transform".into(),
            value: "uppercase".into(),
        }];

        let (chain, dropped) =
            swiftui_modifier_chain_with_drops(&props, &[], &[], 0, None);

        assert!(chain.contains(".textCase(.uppercase)"), "{chain}");
        assert!(dropped.is_empty(), "{dropped:?}");

        let unsupported = vec![StyleProp {
            name: "text-transform".into(),
            value: "capitalize".into(),
        }];
        let (_, dropped) =
            swiftui_modifier_chain_with_drops(&unsupported, &[], &[], 0, None);
        assert_eq!(dropped, unsupported);
    }
}

#[derive(Clone, Copy)]
struct ForPayloadScope<'a> {
    item: &'a str,
    index: Option<&'a str>,
}

/// Errors the SwiftUI pipeline emitter can return.
///
/// These mirror the React backend's variants verbatim so a generic CLI can
/// print them with the same code path. Each variant carries the offending
/// identifier so the caller can include it in user-visible diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineEmitError {
    /// The mosmodel component name and the moslayout component name disagree.
    ComponentNameMismatch { mosmodel: String, moslayout: String },
    /// A slot name fails the safe-Swift-identifier check after camelCase
    /// conversion. Should never happen given the kebab-case grammar, but we
    /// double check defensively (mirrors UI24 §8 in the React backend).
    UnsafeSlotName(String),
    /// An emit name fails the same safe-Swift-identifier check.
    UnsafeEmitName(String),
    /// A moslayout primitive tag is not recognised by the SwiftUI backend.
    /// First-pass limitations: see the module-level "What is NOT in this
    /// first pass" section.
    UnknownPrimitive(String),
    /// #13052: a `HostLink.href` literal uses a URI scheme outside the
    /// `http`/`https`/`mailto` allowlist. `Link(destination:)` hands
    /// the URL to the OS on tap, so an unvalidated scheme (`file:`, a
    /// custom protocol handler, ...) would open arbitrary local
    /// content rather than a web link. Rejected rather than escaped --
    /// no escaping makes an unsafe scheme safe.
    UnsafeUriScheme(String),
    InvalidTypography(String),
    /// A layout variant name that cannot become part of a Swift type name
    /// (UI48 ENV2: `touch` → `…TouchView`).
    UnsafeVariantName(String),
}

impl std::fmt::Display for PipelineEmitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTypography(reason) => write!(f, "invalid SwiftUI typography: {reason}"),
            Self::UnsafeVariantName(variant) => write!(
                f,
                "layout variant `{variant}` cannot name a SwiftUI view (letters, digits and single `-` only)"
            ),
            PipelineEmitError::ComponentNameMismatch {
                mosmodel,
                moslayout,
            } => write!(
                f,
                "component name mismatch: mosmodel says '{mosmodel}', moslayout says '{moslayout}'"
            ),
            PipelineEmitError::UnsafeSlotName(n) => {
                write!(f, "unsafe slot name '{n}' (post camelCase conversion)")
            }
            PipelineEmitError::UnsafeEmitName(n) => {
                write!(f, "unsafe emit name '{n}' (post conversion)")
            }
            PipelineEmitError::UnknownPrimitive(t) => write!(
                f,
                "moslayout primitive '{t}' is not yet supported by the SwiftUI emitter"
            ),
            PipelineEmitError::UnsafeUriScheme(href) => write!(
                f,
                "HostLink href {href:?} does not use an allowed URI scheme (http, https, mailto)"
            ),
        }
    }
}

impl std::error::Error for PipelineEmitError {}

// =====================================================================
// UI32-K-swiftui — `--emit-project` Swift Package Manager shell
//
// L7 of UI32. Mirrors L2 (React #4297), L3 (HTML #4309),
// L4 (WebComponent #4315), L5 (Flutter #4319), L6 (Qt #4325):
// EmitOptions / ProjectFiles / from_pipeline_with_options.
//
// When `--emit-project` is on, emits a SwiftPM-shaped scaffold
// alongside the component .swift. Author runs `swift run` to see
// the component on macOS (the v1 target — iOS/Android need
// xcrun + a separate iOS shell, deferred).
// =====================================================================

/// Options controlling the SwiftUI emitter's behaviour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmitOptions {
    /// Also emit `Package.swift`, `Sources/App/App.swift`,
    /// `README.md` alongside the component `.swift`. Default `false`.
    pub emit_project: bool,

    /// Require the generated project shell to load Mosaic's standard Rust
    /// application runtime and receive its initial props before mounting the
    /// component. Default `false` preserves the preview/sample shell.
    pub require_runtime: bool,

    /// Pinned `swift-tools-version` for `Package.swift`. UI32 spec
    /// §3.6.3 requires exact pinning. Default `"5.10"` — a
    /// known-good Swift 5.10 LTS that supports macOS 14 SwiftUI.
    pub pinned_swift_tools: String,

    /// Pinned macOS deployment target. Default `".v13"` — the
    /// lowest macOS that supports modern SwiftUI (`@Observable`,
    /// the v3 `Sheet` API, etc.). Lower targets miss APIs.
    pub pinned_macos_min: String,

    /// Pinned iOS deployment target. Default `".v16"` keeps the
    /// generated component compatible with emitted tooltip/help
    /// modifiers while still covering currently supported devices.
    pub pinned_ios_min: String,

    /// Author-supplied slot values — a story's fixtures (#14459).
    ///
    /// The generated SwiftUI app reads its values from the host at runtime and
    /// falls back to a generated sample when the host supplies nothing.
    /// Fixtures replace that fallback, which is what a demo app or a component
    /// page actually shows before any host is attached.
    pub slot_values: HashMap<String, String>,

    /// The root component's layout variants the app can switch between at
    /// run time, in rule order (UI48 §7.2, ENV3). Empty — the default —
    /// mounts the default layout only and leaves the shell byte-for-byte as
    /// before. Each variant's view must be in the app (see
    /// [`from_pipeline_variant`]).
    pub layout_variants: Vec<LayoutChoice>,
}

/// One run-time layout choice: show `variant` when every condition holds.
/// Conditions are UI48 axis keys and values (`("size-class", "compact")`),
/// validated by the package manifest and checked again here before they are
/// written into Swift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutChoice {
    pub variant: String,
    pub conditions: Vec<(String, String)>,
}

impl Default for EmitOptions {
    fn default() -> Self {
        Self {
            slot_values: HashMap::new(),
            emit_project: false,
            require_runtime: false,
            pinned_swift_tools: "5.10".to_string(),
            pinned_macos_min: ".v13".to_string(),
            pinned_ios_min: ".v16".to_string(),
            layout_variants: Vec::new(),
        }
    }
}

/// Project-shaped artifacts emitted when `EmitOptions::emit_project`
/// is on. Three files — enough for `swift run` to launch a SwiftUI
/// macOS app that mounts the component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFiles {
    /// `Package.swift` — pinned `swift-tools-version`, single
    /// executable target named `App` that depends on the component
    /// source.
    pub package_swift: String,
    /// `Sources/App/App.swift` — SwiftUI `@main App` + `WindowGroup`
    /// shell that mounts `{Component}View(...)` as the root view.
    /// Imports the component sibling-relative (via SwiftPM target
    /// dependency or `#include`-equivalent — for v1, the component
    /// .swift sits in the same `Sources/App/` directory).
    pub app_swift: String,
    /// `README.md` — prereqs (Swift 5.10+, Xcode CLT or full
    /// Xcode), `swift run` recipe, file map.
    pub readme: String,
}

/// Error shapes specific to the SwiftUI project-shell emission path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectShellError {
    /// The component name collides with a Swift reserved keyword.
    /// Per UI32 spec §3.6.2 SwiftUI row: Swift keywords (`Class`,
    /// `Protocol`, `Actor`, `Self`, etc.) must be backtick-quoted
    /// or avoided. We choose to reject them outright with a
    /// fail-loud error rather than emit backtick-quoted Swift
    /// (which compiles but is non-idiomatic).
    SwiftKeywordCollision(String),

    /// The component name is not a valid Swift identifier (e.g.
    /// contains a hyphen — the mosmodel `NAME` grammar regex
    /// permits hyphens, but Swift identifier syntax does not).
    /// Without this guard, a name like `Foo-Bar` would produce
    /// `Foo-BarView()` which `swift build` rejects with a
    /// confusing "expected ')'" diagnostic. Defense-in-depth
    /// flagged in L7's security review.
    InvalidSwiftIdentifier(String),
}

impl std::fmt::Display for ProjectShellError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectShellError::SwiftKeywordCollision(n) => write!(
                f,
                "component name '{n}' collides with a Swift reserved keyword; rename the component to avoid backtick-quoting"
            ),
            ProjectShellError::InvalidSwiftIdentifier(n) => write!(
                f,
                "component name '{n}' is not a valid Swift identifier (Swift identifier shape is [A-Za-z_][A-Za-z0-9_]*; the mosmodel grammar permits hyphens but Swift does not)"
            ),
        }
    }
}

impl std::error::Error for ProjectShellError {}

impl From<ProjectShellError> for PipelineEmitError {
    fn from(e: ProjectShellError) -> Self {
        PipelineEmitError::UnsafeSlotName(e.to_string())
    }
}

/// Extended pipeline result — carries the optional `ProjectFiles`
/// when `emit_project` is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineEmitResultWithProject {
    pub output: String,
    pub component_name: String,
    pub project: Option<ProjectFiles>,
}

/// Compile a three-file Mosaic pipeline triple to SwiftUI with
/// explicit emit options.
pub fn from_pipeline_with_options(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    options: &EmitOptions,
) -> Result<PipelineEmitResultWithProject, PipelineEmitError> {
    let component = from_pipeline(interface, layout, style)?;

    let project = if options.emit_project {
        Some(build_swiftui_project_files(interface, options)?)
    } else {
        None
    };

    Ok(PipelineEmitResultWithProject {
        output: component.output,
        component_name: component.component_name,
        project,
    })
}

/// Build the three SwiftUI app-shell side files for a single
/// component.
///
/// UI32 spec §3.6.2 SwiftUI row contract: Swift keywords (`Class`,
/// `Protocol`, `Actor`, `Self`, `Any`, `Type`, etc.) must be
/// rejected to avoid backtick-quoting in identifier positions.
fn build_swiftui_project_files(
    interface: &MosmodelComponent,
    options: &EmitOptions,
) -> Result<ProjectFiles, ProjectShellError> {
    let name = &interface.component;
    if !is_safe_swift_identifier(name) {
        return Err(ProjectShellError::InvalidSwiftIdentifier(name.to_string()));
    }
    if is_swift_keyword(name) {
        return Err(ProjectShellError::SwiftKeywordCollision(name.to_string()));
    }

    for choice in &options.layout_variants {
        let safe = |text: &str| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|character| character.is_ascii_lowercase() || character == '-')
        };
        if variant_view_type(name, &choice.variant).is_none()
            || !choice
                .conditions
                .iter()
                .all(|(axis, value)| safe(axis) && safe(value))
        {
            return Err(ProjectShellError::InvalidSwiftIdentifier(format!(
                "layout variant `{}`",
                choice.variant
            )));
        }
    }

    Ok(ProjectFiles {
        package_swift: build_package_swift(options),
        app_swift: build_app_swift(
            name,
            &interface.slots,
            options.require_runtime,
            &options.slot_values,
            &options.layout_variants,
        ),
        readme: build_swiftui_platform_readme(name, options.require_runtime),
    })
}

/// Swift reserved keyword reject-list — the subset that's plausibly
/// PascalCase (so we don't false-fire on lowercase keywords like
/// `if`, `let`, `var` that the upstream validator already rejects
/// at the first-char-must-be-uppercase check).
///
/// Sources: https://docs.swift.org/swift-book/documentation/the-swift-programming-language/lexicalstructure
/// — declaration keywords + type keywords that collide with the
/// PascalCase namespace. We err on the strict side; the upstream
/// validator already gates `[A-Z][A-Za-z0-9_]*` shape, so any
/// remaining keyword collisions are these PascalCase names.
const SWIFT_RESERVED_KEYWORDS: &[&str] = &[
    "Any",
    "AnyObject",
    "Class",
    "Protocol",
    "Actor",
    "Self",
    "Type",
    "Module",
    "Package",
    "Import",
    "Throws",
    "Rethrows",
    "True",
    "False",
];

fn is_swift_keyword(s: &str) -> bool {
    SWIFT_RESERVED_KEYWORDS.contains(&s)
}

const BANNER_SWIFT: &str = "// AUTO-GENERATED by mosaic-compile --emit-project. Edits will be overwritten on next emit.\n// Fork the file (remove this banner) to customise.\n";
const BANNER_MD: &str = "<!-- AUTO-GENERATED by mosaic-compile in emit-project mode. Edits will be overwritten on next emit. -->\n<!-- Fork the file (remove this banner) to customise. -->\n";

fn build_package_swift(options: &EmitOptions) -> String {
    format!(
        "// swift-tools-version: {}\n{BANNER_SWIFT}import PackageDescription\n\nlet package = Package(\n  name: \"App\",\n  platforms: [.macOS({}), .iOS({})],\n  targets: [\n    .executableTarget(\n      name: \"App\",\n      path: \"Sources/App\"\n    ),\n  ]\n)\n",
        options.pinned_swift_tools, options.pinned_macos_min, options.pinned_ios_min,
    )
}

fn build_app_swift(
    component_name: &str,
    slots: &[SlotDecl],
    require_runtime: bool,
    slot_values: &HashMap<String, String>,
    layout_variants: &[LayoutChoice],
) -> String {
    // The Mosaic SwiftUI emitter produces a `View` struct named
    // `{component_name}View` (per pipeline.rs:120 doc comment), so
    // mount that here.
    let view = |view_type: &str| {
        build_root_view_initializer(
            view_type,
            slots,
            "host.props",
            "host",
            require_runtime,
            slot_values,
        )
    };
    // UI48: a runtime-backed shell observes the environment to tell the
    // runtime (ENV4); a shell with layout variants observes it to choose one
    // (ENV3). A sample-props shell with one layout has no use for it.
    let observes = require_runtime || !layout_variants.is_empty();
    let root_view = if !observes {
        view(&format!("{component_name}View"))
    } else {
        let mut reader = String::from("MosaicEnvironmentReader { environment in\n        Group {\n");
        if layout_variants.is_empty() {
            writeln!(reader, "      {}", view(&format!("{component_name}View"))).unwrap();
        } else {
            // UI48 ENV3: every variant takes the same arguments (the interface
            // is shared), so the choice is a switch over the selector's answer.
            reader.push_str("        switch MosaicLayoutSelector.variant(environment) {\n");
            for choice in layout_variants {
                let view_type = variant_view_type(component_name, &choice.variant)
                    .expect("validated in build_swiftui_project_files");
                writeln!(reader, "        case \"{}\":", choice.variant).unwrap();
                writeln!(reader, "      {}", view(&view_type)).unwrap();
            }
            reader.push_str("        default:\n");
            writeln!(reader, "      {}", view(&format!("{component_name}View"))).unwrap();
            reader.push_str("        }\n");
        }
        reader.push_str("        }\n");
        if require_runtime {
            // UI48 ENV4: `.task(id:)` runs when the window first appears and
            // again only when one of the six values changes, so a resize
            // reports nothing until it crosses a size-class threshold.
            reader.push_str(
                "        .task(id: environment.report) {\n          host.reportEnvironment(environment)\n        }\n",
            );
        }
        reader.push_str("      }");
        reader
    };
    let mut out = String::new();
    write!(
        out,
        "{BANNER_SWIFT}import Combine\nimport Foundation\nimport SwiftUI\n#if os(macOS)\nimport AppKit\n#elseif os(iOS)\nimport UIKit\n#endif\n\n"
    )
    .unwrap();
    writeln!(out, "@main").unwrap();
    writeln!(out, "struct MosaicApp: App {{").unwrap();
    writeln!(out, "  @StateObject private var host = MosaicHostState()").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "  var body: some Scene {{").unwrap();
    writeln!(out, "    WindowGroup(\"{component_name}\") {{").unwrap();
    if require_runtime {
        writeln!(out, "      MosaicStartupView(host: host) {{").unwrap();
        writeln!(out, "        {root_view}").unwrap();
        writeln!(out, "      }}").unwrap();
    } else {
        writeln!(out, "      {root_view}").unwrap();
        writeln!(out, "      .onAppear {{").unwrap();
        writeln!(out, "        host.runInteractionAcceptanceIfRequested()").unwrap();
        writeln!(out, "      }}").unwrap();
    }
    writeln!(out, "    }}").unwrap();
    writeln!(out, "  }}").unwrap();
    writeln!(out, "}}").unwrap();
    writeln!(out).unwrap();
    if require_runtime {
        out.push_str(&build_runtime_required_mosaic_host_state(component_name));
    } else {
        out.push_str(&build_mosaic_host_state(component_name));
    }
    if observes {
        out.push_str(ENVIRONMENT_READER_SWIFT);
    }
    if !layout_variants.is_empty() {
        out.push_str(&build_layout_selector_swift(layout_variants));
    }
    out.replace("__COMPONENT_NAME__", component_name)
}

/// The environment observer every observing shell carries (UI48 ENV3, ENV4).
///
/// Size class comes from the window's width with UI48's default thresholds
/// (compact below 600 points, regular below 1024, expanded above), measured
/// the same way on iPhone, iPad split view and a macOS window.
/// `horizontalSizeClass` would say `regular` for a narrow Mac window and
/// does not exist there at all.
const ENVIRONMENT_READER_SWIFT: &str = r#"
/// The host environment as UI48 describes it, observed from SwiftUI.
struct MosaicObservedEnvironment {
  let width: CGFloat
  let height: CGFloat
  let colorScheme: ColorScheme
  let reduceMotion: Bool

  func value(_ axis: String) -> String {
    switch axis {
    case "size-class":
      return width < 600 ? "compact" : (width < 1024 ? "regular" : "expanded")
    case "pointer":
      #if os(iOS)
      return "coarse"
      #else
      return "fine"
      #endif
    case "hover":
      #if os(iOS)
      return "none"
      #else
      return "hover"
      #endif
    case "orientation":
      return height > width ? "portrait" : "landscape"
    case "color-scheme":
      return colorScheme == .dark ? "dark" : "light"
    case "reduced-motion":
      return reduceMotion ? "reduce" : "no-preference"
    default:
      return ""
    }
  }

  /// The six UI48 values under `mosaic-app-runtime`'s wire names: the
  /// `environmentChanged` payload, and the key `.task(id:)` watches, so it
  /// changes only when a bucket does.
  var report: [String: String] {
    [
      "colorScheme": value("color-scheme"),
      "sizeClass": value("size-class"),
      "pointer": value("pointer"),
      "hover": value("hover"),
      "orientation": value("orientation"),
      "reducedMotion": value("reduced-motion"),
    ]
  }
}

/// Measures the window and hands the environment to its content, which
/// fills the window as the root view did before.
struct MosaicEnvironmentReader<Content: View>: View {
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  private let content: (MosaicObservedEnvironment) -> Content

  init(@ViewBuilder content: @escaping (MosaicObservedEnvironment) -> Content) {
    self.content = content
  }

  var body: some View {
    GeometryReader { geometry in
      content(
        MosaicObservedEnvironment(
          width: geometry.size.width,
          height: geometry.size.height,
          colorScheme: colorScheme,
          reduceMotion: reduceMotion
        )
      )
      .frame(width: geometry.size.width, height: geometry.size.height)
    }
  }
}

"#;

/// The run-time half of UI48 ENV3 for SwiftUI: pick a layout from the
/// observed environment ([`ENVIRONMENT_READER_SWIFT`]) with the package's
/// rules. The rules are the manifest's, in order; first match wins, and no
/// match is the default layout.
fn build_layout_selector_swift(layout_variants: &[LayoutChoice]) -> String {
    let mut rules = String::new();
    for choice in layout_variants {
        let test = if choice.conditions.is_empty() {
            "true".to_string()
        } else {
            choice
                .conditions
                .iter()
                .map(|(axis, value)| format!("environment.value(\"{axis}\") == \"{value}\""))
                .collect::<Vec<_>>()
                .join(" && ")
        };
        writeln!(rules, "    if {test} {{ return \"{}\" }}", choice.variant).unwrap();
    }
    format!(
        r#"
/// The package's `[[app.layouts]]` rules (UI48 §7.2), generated.
enum MosaicLayoutSelector {{
  static func variant(_ environment: MosaicObservedEnvironment) -> String? {{
{rules}    return nil
  }}
}}
"#
    )
}

fn build_root_view_initializer(
    view_type: &str,
    slots: &[SlotDecl],
    props_expr: &str,
    host_expr: &str,
    require_runtime: bool,
    slot_values: &HashMap<String, String>,
) -> String {
    let mut out = format!("{view_type}(\n");
    for slot in slots {
        let field = to_camel_case_first_lower(&slot.name);
        let value = host_value_for_slot(slot, props_expr, host_expr, require_runtime, slot_values);
        writeln!(out, "        {field}: {value},").unwrap();
    }
    out.push_str("        dispatch: { event in\n");
    out.push_str("          host.dispatch(event)\n");
    out.push_str("        }\n");
    out.push_str("      )");
    out
}

fn host_value_for_slot(
    slot: &SlotDecl,
    props_expr: &str,
    host_expr: &str,
    require_runtime: bool,
    slot_values: &HashMap<String, String>,
) -> String {
    if require_runtime {
        return runtime_required_host_value_for_slot(slot, props_expr, host_expr);
    }
    let key = escape_swift_string(&slot.name);
    // A fixture wins over the generated sample. Without this a story that sets
    // `variant: danger` shows the sample's `primary` until a host attaches,
    // which is what a demo app or component page displays (#14459).
    let fallback = match slot_values.get(&slot.name) {
        Some(fixture) => swift_literal_for_fixture(&slot.r#type, fixture),
        None => sample_value_for_slot(slot),
    };
    match &slot.r#type {
        SlotType::Text | SlotType::Image | SlotType::Color | SlotType::OneOf(_) => {
            format!("MosaicHostValue.string({props_expr}, \"{key}\", fallback: {fallback})")
        }
        SlotType::Number => {
            format!("MosaicHostValue.double({props_expr}, \"{key}\", fallback: {fallback})")
        }
        SlotType::Bool => {
            format!("MosaicHostValue.bool({props_expr}, \"{key}\", fallback: {fallback})")
        }
        SlotType::List(inner) => match inner.as_ref() {
            ListInnerType::Text | ListInnerType::Image | ListInnerType::Color => {
                format!("MosaicHostValue.stringList({props_expr}, \"{key}\", fallback: {fallback})")
            }
            ListInnerType::Number => {
                format!("MosaicHostValue.doubleList({props_expr}, \"{key}\", fallback: {fallback})")
            }
            ListInnerType::Bool => {
                format!("MosaicHostValue.boolList({props_expr}, \"{key}\", fallback: {fallback})")
            }
            // A list of rows, which is how every table slot is modelled.
            // Without this it fell through to `fallback` -- a CONSTANT -- so
            // the shell showed an empty table whatever the host sent.
            ListInnerType::List(inner)
                if matches!(
                    inner.as_ref(),
                    ListInnerType::Text | ListInnerType::Image | ListInnerType::Color
                ) =>
            {
                format!("MosaicHostValue.stringListList({props_expr}, \"{key}\", fallback: {fallback})")
            }
            ListInnerType::Node | ListInnerType::Component(_) | ListInnerType::List(_) => fallback,
        },
        SlotType::Node | SlotType::Component(_) => {
            format!("{host_expr}.node(named: \"{key}\")")
        }
    }
}

fn runtime_required_host_value_for_slot(
    slot: &SlotDecl,
    props_expr: &str,
    host_expr: &str,
) -> String {
    let key = escape_swift_string(&slot.name);
    if let Some(default) = &slot.default {
        return match default {
            SlotDefault::Text(value) => format!(
                "MosaicHostValue.optionalString({props_expr}, \"{key}\") ?? \"{}\"",
                escape_swift_string(value)
            ),
            SlotDefault::Number(value) if value.is_finite() => {
                format!("MosaicHostValue.optionalDouble({props_expr}, \"{key}\") ?? {value}")
            }
            SlotDefault::Number(_) => {
                format!("MosaicHostValue.optionalDouble({props_expr}, \"{key}\") ?? 0")
            }
            SlotDefault::Bool(value) => {
                format!("MosaicHostValue.optionalBool({props_expr}, \"{key}\") ?? {value}")
            }
        };
    }

    if !slot.required {
        return match &slot.r#type {
            SlotType::Text | SlotType::Image | SlotType::Color | SlotType::OneOf(_) => {
                format!("MosaicHostValue.optionalString({props_expr}, \"{key}\")")
            }
            SlotType::Number => {
                format!("MosaicHostValue.optionalDouble({props_expr}, \"{key}\")")
            }
            SlotType::Bool => {
                format!("MosaicHostValue.optionalBool({props_expr}, \"{key}\")")
            }
            SlotType::List(inner) => match inner.as_ref() {
                ListInnerType::Text | ListInnerType::Image | ListInnerType::Color => {
                    format!("MosaicHostValue.optionalStringList({props_expr}, \"{key}\")")
                }
                ListInnerType::Number => {
                    format!("MosaicHostValue.optionalDoubleList({props_expr}, \"{key}\")")
                }
                ListInnerType::Bool => {
                    format!("MosaicHostValue.optionalBoolList({props_expr}, \"{key}\")")
                }
                _ => format!("MosaicHostValue.optionalValue({props_expr}, \"{key}\")"),
            },
            SlotType::Node | SlotType::Component(_) => {
                format!("{host_expr}.optionalNode(named: \"{key}\")")
            }
        };
    }

    match &slot.r#type {
        SlotType::Text | SlotType::Image | SlotType::Color | SlotType::OneOf(_) => {
            format!("MosaicHostValue.requiredString({props_expr}, \"{key}\")")
        }
        SlotType::Number => {
            format!("MosaicHostValue.requiredDouble({props_expr}, \"{key}\")")
        }
        SlotType::Bool => {
            format!("MosaicHostValue.requiredBool({props_expr}, \"{key}\")")
        }
        SlotType::List(inner) => match inner.as_ref() {
            ListInnerType::Text | ListInnerType::Image | ListInnerType::Color => {
                format!("MosaicHostValue.requiredStringList({props_expr}, \"{key}\")")
            }
            ListInnerType::Number => {
                format!("MosaicHostValue.requiredDoubleList({props_expr}, \"{key}\")")
            }
            ListInnerType::Bool => {
                format!("MosaicHostValue.requiredBoolList({props_expr}, \"{key}\")")
            }
            _ => format!("MosaicHostValue.requiredValue({props_expr}, \"{key}\")"),
        },
        SlotType::Node | SlotType::Component(_) => {
            format!("{host_expr}.requiredNode(named: \"{key}\")")
        }
    }
}

fn build_mosaic_host_state(component_name: &str) -> String {
    let state = format!(
        "private final class MosaicHostState: ObservableObject {{\n  @Published var props: [String: Any] = [:]\n  @Published var lastHostIntent: [String: Any]? = nil\n  private let bridge: MosaicHostBridgeObject?\n\n  init() {{\n    self.bridge = MosaicHostBridge.load()\n    bridge?.setPropsChangedHandler? {{ [weak self] in\n      DispatchQueue.main.async {{\n        self?.refreshProps()\n      }}\n    }}\n    refreshProps()\n  }}\n\n  func node(named name: String) -> AnyView {{\n    guard let object = bridge?.node?(named: name as NSString) else {{\n      return AnyView(EmptyView())\n    }}\n#if os(macOS)\n    guard let view = object as? NSView else {{ return AnyView(EmptyView()) }}\n    return AnyView(MosaicHostPlatformView(view: view))\n#elseif os(iOS)\n    guard let view = object as? UIView else {{ return AnyView(EmptyView()) }}\n    return AnyView(MosaicHostPlatformView(view: view))\n#else\n    return AnyView(EmptyView())\n#endif\n  }}\n\n  func dispatch(_ event: {component_name}Event) {{\n    guard let bridge else {{\n      print(\"Mosaic dispatch: \\(event.mosaicEnvelope)\")\n      return\n    }}\n    applyHostResponse(bridge.handleEvent(event.mosaicEnvelope as NSDictionary, name: event.mosaicName as NSString) as? [String: Any])\n  }}\n\n  private func refreshProps() {{\n    applyHostResponse(bridge?.applyProps() as? [String: Any])\n  }}\n\n  private func applyHostResponse(_ response: [String: Any]?) {{\n    guard let response else {{ return }}\n    if let intent = response[\"hostIntent\"] as? [String: Any] {{\n      self.lastHostIntent = intent\n    }}\n    if let next = response[\"props\"] as? [String: Any] {{\n      self.props = next\n      return\n    }}\n    if response[\"hostIntent\"] != nil || response[\"error\"] != nil {{\n      return\n    }}\n    self.props = response\n  }}\n}}\n\n@objc protocol MosaicHostBridgeObject {{\n  func applyProps() -> NSDictionary?\n  func handleEvent(_ envelope: NSDictionary, name: NSString) -> NSDictionary?\n  @objc optional func node(named name: NSString) -> NSObject?\n  @objc optional func setPropsChangedHandler(_ handler: @escaping () -> Void)\n}}\n\n#if os(macOS)\nprivate struct MosaicHostPlatformView: NSViewRepresentable {{\n  let view: NSView\n  func makeNSView(context: Context) -> NSView {{ view }}\n  func updateNSView(_ nsView: NSView, context: Context) {{}}\n}}\n#elseif os(iOS)\nprivate struct MosaicHostPlatformView: UIViewRepresentable {{\n  let view: UIView\n  func makeUIView(context: Context) -> UIView {{ view }}\n  func updateUIView(_ uiView: UIView, context: Context) {{}}\n}}\n#endif\n\nprivate enum MosaicHostBridge {{\n  static func load() -> MosaicHostBridgeObject? {{\n    for className in [\"App.MosaicHost\", \"MosaicHost\"] {{\n      guard let hostType = NSClassFromString(className) as? NSObject.Type else {{\n        continue\n      }}\n      if let bridge = hostType.init() as? MosaicHostBridgeObject {{\n        return bridge\n      }}\n    }}\n    return nil\n  }}\n}}\n\nprivate enum MosaicHostValue {{\n  static func string(_ props: [String: Any], _ key: String, fallback: String) -> String {{\n    if let value = props[key] as? String {{ return value }}\n    if let value = props[key] {{ return String(describing: value) }}\n    return fallback\n  }}\n\n  static func double(_ props: [String: Any], _ key: String, fallback: Double) -> Double {{\n    if let value = props[key] as? Double {{ return value }}\n    if let value = props[key] as? NSNumber {{ return value.doubleValue }}\n    if let value = props[key] as? String, let parsed = Double(value) {{ return parsed }}\n    return fallback\n  }}\n\n  static func bool(_ props: [String: Any], _ key: String, fallback: Bool) -> Bool {{\n    if let value = props[key] as? Bool {{ return value }}\n    if let value = props[key] as? NSNumber {{ return value.boolValue }}\n    if let value = props[key] as? String, let parsed = Bool(value) {{ return parsed }}\n    return fallback\n  }}\n\n  static func stringList(_ props: [String: Any], _ key: String, fallback: [String]) -> [String] {{\n    if let value = props[key] as? [String] {{ return value }}\n    if let value = props[key] as? [Any] {{ return value.map {{ String(describing: $0) }} }}\n    return fallback\n  }}\n\n  static func stringListList(_ props: [String: Any], _ key: String, fallback: [[String]]) -> [[String]] {{\n    if let value = props[key] as? [[String]] {{ return value }}\n    if let rows = props[key] as? [Any] {{\n      return rows.map {{ row in\n        if let row = row as? [String] {{ return row }}\n        if let row = row as? [Any] {{ return row.map {{ String(describing: $0) }} }}\n        return []\n      }}\n    }}\n    return fallback\n  }}\n\n  static func doubleList(_ props: [String: Any], _ key: String, fallback: [Double]) -> [Double] {{\n    if let value = props[key] as? [Double] {{ return value }}\n    if let value = props[key] as? [NSNumber] {{ return value.map {{ $0.doubleValue }} }}\n    return fallback\n  }}\n\n  static func boolList(_ props: [String: Any], _ key: String, fallback: [Bool]) -> [Bool] {{\n    if let value = props[key] as? [Bool] {{ return value }}\n    if let value = props[key] as? [NSNumber] {{ return value.map {{ $0.boolValue }} }}\n    return fallback\n  }}\n}}\n"
    );
    state
        .replace(
            "  private func refreshProps() {",
            "  func runInteractionAcceptanceIfRequested() {\n    bridge?.runInteractionAcceptance?()\n  }\n\n  private func refreshProps() {",
        )
        .replace(
            "  @objc optional func setPropsChangedHandler(_ handler: @escaping () -> Void)\n}",
            "  @objc optional func setPropsChangedHandler(_ handler: @escaping () -> Void)\n  @objc optional func runInteractionAcceptance()\n}",
        )
}

fn build_runtime_required_mosaic_host_state(component_name: &str) -> String {
    let mut out = String::new();
    out.push_str(
        r#"private enum MosaicStartupPhase {
  case loading
  case failure(String)
  case ready
}

private struct MosaicStartupFailure: LocalizedError {
  let message: String
  var errorDescription: String? { message }
}

private final class MosaicHostState: ObservableObject {
  typealias Loader = () -> Result<MosaicRuntimeHost, Error>

  @Published private(set) var startupPhase: MosaicStartupPhase = .loading
  @Published private(set) var props: [String: Any] = [:]
  @Published private(set) var lastHostIntent: [String: Any]? = nil
  private var bridge: MosaicHostBridgeObject?
  private let loader: Loader

  init(loader: @escaping Loader = { MosaicRuntimeHost.loadRecoverable() }) {
    self.loader = loader
  }

  func startIfNeeded() {
    guard case .loading = startupPhase, bridge == nil else { return }
    switch loader() {
    case .success(let candidate):
      self.bridge = candidate
      candidate.setPropsChangedHandler { [weak self] in
        DispatchQueue.main.async {
          self?.refreshProps()
        }
      }
      do {
        self.props = try requiredProps(candidate.applyProps() as? [String: Any])
        self.startupPhase = .ready
      } catch {
        candidate.close()
        self.bridge = nil
        self.startupPhase = .failure(error.localizedDescription)
      }
    case .failure(let error):
      self.startupPhase = .failure(error.localizedDescription)
    }
  }

  func retryStartup() {
    bridge?.close?()
    bridge = nil
    props = [:]
    lastHostIntent = nil
    startupPhase = .loading
    DispatchQueue.main.async { [weak self] in
      self?.startIfNeeded()
    }
  }

  func optionalNode(named name: String) -> AnyView? {
    guard let object = bridge?.node?(named: name as NSString) else { return nil }
#if os(macOS)
    guard let view = object as? NSView else {
      preconditionFailure("Mosaic runtime node '\(name)' is not an NSView")
    }
    return AnyView(MosaicHostPlatformView(view: view))
#elseif os(iOS)
    guard let view = object as? UIView else {
      preconditionFailure("Mosaic runtime node '\(name)' is not a UIView")
    }
    return AnyView(MosaicHostPlatformView(view: view))
#else
    preconditionFailure("Mosaic runtime nodes require macOS or iOS")
#endif
  }

  func requiredNode(named name: String) -> AnyView {
    guard let view = optionalNode(named: name) else {
      preconditionFailure("Mosaic runtime omitted required node '\(name)'")
    }
    return view
  }

"#,
    );
    writeln!(out, "  func dispatch(_ event: {component_name}Event) {{").unwrap();
    out.push_str(
        r#"    applyHostResponse(bridge?.handleEvent(["payload": event.mosaicPayload] as NSDictionary, name: event.mosaicName as NSString) as? [String: Any])
  }

  func runInteractionAcceptanceIfRequested() {
    bridge?.runInteractionAcceptance?()
  }

  /// Tell the runtime the environment the window is in (UI48 ENV4). The
  /// host drops a report equal to the last one and answers nil; an app that
  /// does not react answers with the props already showing.
  func reportEnvironment(_ environment: MosaicObservedEnvironment) {
    guard let response = bridge?.reportEnvironment?(environment.report as NSDictionary) else {
      return
    }
    applyHostResponse(response as? [String: Any])
  }

  private func refreshProps() {
    applyHostResponse(bridge?.applyProps() as? [String: Any])
  }

  private func requiredProps(_ response: [String: Any]?) throws -> [String: Any] {
    guard let response else {
      throw MosaicStartupFailure(message: "Mosaic runtime returned no startup update")
    }
    if let error = response["error"] {
      throw MosaicStartupFailure(message: "Mosaic runtime failed: \(error)")
    }
    guard let next = response["props"] as? [String: Any] else {
      throw MosaicStartupFailure(message: "Mosaic runtime startup update omitted props")
    }
    return next
  }

  private func applyHostResponse(_ response: [String: Any]?) {
    guard let response else {
      preconditionFailure("Mosaic runtime returned no update")
    }
    if let error = response["error"] {
      preconditionFailure("Mosaic runtime failed: \(error)")
    }
    if let intent = response["hostIntent"] as? [String: Any] {
      self.lastHostIntent = intent
    }
    // UI48 §7.1: an update without props (an environment the app did not
    // react to) means nothing new to render; keep what is showing.
    if response["props"] is NSNull { return }
    guard let next = response["props"] as? [String: Any] else {
      preconditionFailure("Mosaic runtime update omitted props")
    }
    self.props = next
  }
}

@objc protocol MosaicHostBridgeObject {
  func applyProps() -> NSDictionary?
  func handleEvent(_ envelope: NSDictionary, name: NSString) -> NSDictionary?
  @objc optional func reportEnvironment(_ environment: NSDictionary) -> NSDictionary?
  @objc optional func node(named name: NSString) -> NSObject?
  @objc optional func setPropsChangedHandler(_ handler: @escaping () -> Void)
  @objc optional func runInteractionAcceptance()
  @objc optional func close()
}

private struct MosaicStartupView<Content: View>: View {
  @ObservedObject var host: MosaicHostState
  private let content: () -> Content

  init(host: MosaicHostState, @ViewBuilder content: @escaping () -> Content) {
    self.host = host
    self.content = content
  }

  var body: some View {
    Group {
      switch host.startupPhase {
      case .loading:
        VStack(spacing: 12) {
          ProgressView()
          Text("Starting __COMPONENT_NAME__…")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("mosaic-startup-loading")
      case .failure(let detail):
        VStack(alignment: .leading, spacing: 12) {
          Text("__COMPONENT_NAME__ could not start")
            .font(.headline)
          Text(detail)
            .textSelection(.enabled)
          Text("Your saved tasks have not been changed. Retrying is safe.")
          Button("Try again") { host.retryStartup() }
            .accessibilityIdentifier("mosaic-startup-retry")
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("mosaic-startup-failure")
      case .ready:
        content()
          .onAppear { host.runInteractionAcceptanceIfRequested() }
      }
    }
    .onAppear {
      // Defer the synchronous dynamic-library probe until SwiftUI has mounted
      // the loading view, so startup work never happens before a window exists.
      DispatchQueue.main.async { host.startIfNeeded() }
    }
  }
}

#if os(macOS)
private struct MosaicHostPlatformView: NSViewRepresentable {
  let view: NSView
  func makeNSView(context: Context) -> NSView { view }
  func updateNSView(_ nsView: NSView, context: Context) {}
}
#elseif os(iOS)
private struct MosaicHostPlatformView: UIViewRepresentable {
  let view: UIView
  func makeUIView(context: Context) -> UIView { view }
  func updateUIView(_ uiView: UIView, context: Context) {}
}
#endif

private enum MosaicHostValue {
  static func optionalString(_ props: [String: Any], _ key: String) -> String? {
    guard let value = props[key] else { return nil }
    guard let typed = value as? String else {
      preconditionFailure("Mosaic runtime prop '\(key)' is not text")
    }
    return typed
  }

  static func optionalDouble(_ props: [String: Any], _ key: String) -> Double? {
    guard let value = props[key] else { return nil }
    if let typed = value as? Double { return typed }
    if let typed = value as? NSNumber { return typed.doubleValue }
    preconditionFailure("Mosaic runtime prop '\(key)' is not a number")
  }

  static func optionalBool(_ props: [String: Any], _ key: String) -> Bool? {
    guard let value = props[key] else { return nil }
    if let typed = value as? Bool { return typed }
    if let typed = value as? NSNumber { return typed.boolValue }
    preconditionFailure("Mosaic runtime prop '\(key)' is not a boolean")
  }

  static func optionalStringList(_ props: [String: Any], _ key: String) -> [String]? {
    guard let value = props[key] else { return nil }
    guard let values = value as? [Any] else {
      preconditionFailure("Mosaic runtime prop '\(key)' is not a list")
    }
    return values.map { item in
      guard let typed = item as? String else {
        preconditionFailure("Mosaic runtime prop '\(key)' contains non-text")
      }
      return typed
    }
  }

  static func optionalDoubleList(_ props: [String: Any], _ key: String) -> [Double]? {
    guard let value = props[key] else { return nil }
    guard let values = value as? [Any] else {
      preconditionFailure("Mosaic runtime prop '\(key)' is not a list")
    }
    return values.map { item in
      if let typed = item as? Double { return typed }
      if let typed = item as? NSNumber { return typed.doubleValue }
      preconditionFailure("Mosaic runtime prop '\(key)' contains a non-number")
    }
  }

  static func optionalBoolList(_ props: [String: Any], _ key: String) -> [Bool]? {
    guard let value = props[key] else { return nil }
    guard let values = value as? [Any] else {
      preconditionFailure("Mosaic runtime prop '\(key)' is not a list")
    }
    return values.map { item in
      if let typed = item as? Bool { return typed }
      if let typed = item as? NSNumber { return typed.boolValue }
      preconditionFailure("Mosaic runtime prop '\(key)' contains a non-boolean")
    }
  }

  static func optionalValue<T>(_ props: [String: Any], _ key: String) -> T? {
    guard let value = props[key] else { return nil }
    guard let typed = value as? T else {
      preconditionFailure("Mosaic runtime prop '\(key)' has the wrong type")
    }
    return typed
  }

  static func requiredString(_ props: [String: Any], _ key: String) -> String {
    guard let value = optionalString(props, key) else {
      preconditionFailure("Mosaic runtime omitted required prop '\(key)'")
    }
    return value
  }

  static func requiredDouble(_ props: [String: Any], _ key: String) -> Double {
    guard let value = optionalDouble(props, key) else {
      preconditionFailure("Mosaic runtime omitted required prop '\(key)'")
    }
    return value
  }

  static func requiredBool(_ props: [String: Any], _ key: String) -> Bool {
    guard let value = optionalBool(props, key) else {
      preconditionFailure("Mosaic runtime omitted required prop '\(key)'")
    }
    return value
  }

  static func requiredStringList(_ props: [String: Any], _ key: String) -> [String] {
    guard let value = optionalStringList(props, key) else {
      preconditionFailure("Mosaic runtime omitted required list prop '\(key)'")
    }
    return value
  }

  static func requiredDoubleList(_ props: [String: Any], _ key: String) -> [Double] {
    guard let value = optionalDoubleList(props, key) else {
      preconditionFailure("Mosaic runtime omitted required list prop '\(key)'")
    }
    return value
  }

  static func requiredBoolList(_ props: [String: Any], _ key: String) -> [Bool] {
    guard let value = optionalBoolList(props, key) else {
      preconditionFailure("Mosaic runtime omitted required list prop '\(key)'")
    }
    return value
  }

  static func requiredValue<T>(_ props: [String: Any], _ key: String) -> T {
    guard let value: T = optionalValue(props, key) else {
      preconditionFailure("Mosaic runtime omitted required prop '\(key)'")
    }
    return value
  }
}
"#,
    );
    out
}

/// Render a fixture value as a Swift literal for the slot's declared type.
///
/// The fallback is passed to `MosaicHostValue.double`/`.bool`, so a numeric
/// slot must emit `42` and not `"42"` or the generated app will not compile.
/// A value that does not parse for its type falls back to a quoted string
/// rather than emitting invalid Swift; rejecting it belongs to fixture
/// validation (#14435).
fn swift_literal_for_fixture(slot_type: &SlotType, value: &str) -> String {
    match slot_type {
        SlotType::Number => match value.parse::<f64>() {
            Ok(n) if n.is_finite() => format!("{n}"),
            _ => format!("\"{}\"", escape_swift_string(value)),
        },
        SlotType::Bool => match value {
            "true" => "true".to_string(),
            "false" => "false".to_string(),
            _ => format!("\"{}\"", escape_swift_string(value)),
        },
        // Lists arrive as JSON text (#15428). A shape that does not match the
        // slot keeps the generated sample, so the project still compiles.
        SlotType::List(_) => {
            let strings = |items: &[String]| {
                let cells: Vec<String> = items
                    .iter()
                    .map(|item| format!("\"{}\"", escape_swift_string(item)))
                    .collect();
                format!("[{}]", cells.join(", "))
            };
            match mosmodel_compiler::fixtures::parse_list_fixture(slot_type, value) {
                Some(mosmodel_compiler::fixtures::ListFixture::Text(items)) => strings(&items),
                Some(mosmodel_compiler::fixtures::ListFixture::TextRows(rows)) => format!(
                    "[{}]",
                    rows.iter().map(|row| strings(row)).collect::<Vec<_>>().join(", ")
                ),
                None => sample_value_for_slot_type(slot_type, ""),
            }
        }
        _ => format!("\"{}\"", escape_swift_string(value)),
    }
}

fn sample_value_for_slot(slot: &SlotDecl) -> String {
    match &slot.default {
        Some(SlotDefault::Text(value)) => format!("\"{}\"", escape_swift_string(value)),
        Some(SlotDefault::Number(value)) if value.is_finite() => value.to_string(),
        Some(SlotDefault::Number(_)) => "0".to_string(),
        Some(SlotDefault::Bool(value)) => value.to_string(),
        None => sample_value_for_slot_type(&slot.r#type, &slot.name),
    }
}

fn sample_value_for_slot_type(slot_type: &SlotType, slot_name: &str) -> String {
    match slot_type {
        SlotType::Text => format!("\"Sample {}\"", kebab_to_pascal_case_for_label(slot_name)),
        // A one-of slot has a closed set, so its sample is a real member of
        // that set rather than a generic placeholder.
        SlotType::OneOf(values) => values
            .first()
            .map(|v| format!("\"{v}\""))
            .unwrap_or_else(|| "\"\"".to_string()),
        SlotType::Number => "0".to_string(),
        SlotType::Bool => "false".to_string(),
        SlotType::Image => "\"sample-image\"".to_string(),
        SlotType::Color => "\"#808080\"".to_string(),
        SlotType::Node | SlotType::Component(_) => "AnyView(EmptyView())".to_string(),
        SlotType::List(_) => "[]".to_string(),
    }
}

fn kebab_to_pascal_case_for_label(s: &str) -> String {
    let mut out = String::new();
    for part in s.split('-').filter(|part| !part.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        "Value".to_string()
    } else {
        out
    }
}

fn build_swiftui_platform_readme(component_name: &str, require_runtime: bool) -> String {
    if require_runtime {
        return format!(
            "{BANNER_MD}# {component_name} - SwiftUI native-complete app shell\n\nAuto-generated by `mosaic-compile --backend swiftui --emit-project --profile native-complete`.\n\nThis shell requires Mosaic's standard Rust application runtime at startup. It applies the initial runtime props before mounting `{component_name}` and never substitutes preview/sample values for missing required props.\n\n## Prerequisites\n\n- Swift 5.10+ (Xcode 15.3+ or the standalone Swift toolchain).\n- macOS 13+ for `swift run`, or Xcode 15.3+ for an iOS 16+ target.\n- A built Mosaic Rust application library supplied through `MOSAIC_APP_LIBRARY` or packaged as `libmosaic_app.dylib`.\n\n## Run on macOS\n\n```sh\nMOSAIC_APP_LIBRARY=/absolute/path/to/libmosaic_app.dylib swift run\n```\n\nThe first window shows a loading state before probing the runtime. A load or initial-props failure stays visible with diagnostic detail and an in-place retry that creates a fresh host.\n\n## What's in this directory\n\n| File | Purpose |\n|---|---|\n| `Sources/App/{component_name}.swift` | The Mosaic-compiled SwiftUI component. |\n| `Sources/App/App.swift` | Runtime-required app shell that mounts the component and forwards Mosaic event envelopes. |\n| `Sources/App/MosaicRuntimeHost.swift` | Standard package-independent Foundation binding to the Mosaic C ABI. |\n| `Sources/CMosaicRuntime/` | Dynamic C loader and public bridge header. |\n| `Package.swift` | SwiftPM manifest with pinned deployment targets. |\n| `README.md` | This file. |\n\n## Editing\n\nGenerated files carry an AUTO-GENERATED banner. Re-running `mosaic-compile --emit-project` will overwrite them. To customise the shell, remove the banner from a file and rename or relocate it; the next `--emit-project` run will recreate the original at its original name without touching your forked copy.\n"
        );
    }
    format!(
        "{BANNER_MD}# {component_name} - SwiftUI macOS and iOS-ready shell\n\nAuto-generated by `mosaic-compile --backend swiftui --emit-project`.\n\n## Prerequisites\n\n- Swift 5.10+ (Xcode 15.3+ or the standalone Swift toolchain).\n- macOS 13 (Ventura) or later for `swift run`.\n- Xcode 15.3+ for adding the generated SwiftUI sources to an iOS 16+ host target.\n\n## Run on macOS\n\n```sh\nswift run\n```\n\nThis builds and launches a SwiftUI app with a single window hosting `{component_name}View(...)`. The first run downloads no dependencies; the package only depends on SwiftUI system frameworks.\n\n## Use from iOS\n\n`Package.swift` pins both `.macOS(.v13)` and `.iOS(.v16)`, and generated source guards macOS-only modifiers. Add the generated `Sources/App/{component_name}.swift`, `Sources/App/App.swift`, and any host adapter files to an iOS app target, or import this package from Xcode and mount `{component_name}View(...)` from your own iOS `App` shell.\n\n## What's in this directory\n\n| File | Purpose |\n|---|---|\n| `{component_name}.swift` | The Mosaic-compiled SwiftUI component emitted flat by single-component CLI runs. |\n| `Sources/App/{component_name}.swift` | The nested component source written by `mosaic-compile pkg` so SwiftPM can compile immediately. |\n| `Package.swift` | SwiftPM manifest with pinned Swift tools, macOS, and iOS deployment targets. |\n| `Sources/App/App.swift` | `@main App` with `WindowGroup` mounting `{component_name}View(...)` with sample slot values and a dispatch closure. |\n| `README.md` | This file. |\n\n## Layout\n\n`mosaic-compile pkg --backend swiftui --emit-project` writes a ready-to-build SwiftPM layout. If you used the single-component CLI and only have the flat `{component_name}.swift`, copy that file into `Sources/App/` next to `App.swift` before running `swift run`.\n\n## Editing\n\nGenerated files carry an AUTO-GENERATED banner. Re-running `mosaic-compile --emit-project` will overwrite them. To customise the shell, remove the banner from a file and rename or relocate it; the next `--emit-project` run will recreate the original at its original name without touching your forked copy.\n"
    )
}

#[allow(dead_code)]
fn build_swiftui_readme(component_name: &str) -> String {
    format!(
        "{BANNER_MD}# {component_name} — SwiftUI macOS shell\n\nAuto-generated by `mosaic-compile --backend swiftui --emit-project`.\n\n## Prerequisites\n\n- Swift 5.10+ (Xcode 15.3+ or the standalone Swift toolchain).\n- macOS 13 (Ventura) or later target machine.\n\n## Run\n\n```sh\nswift run\n```\n\nThis builds and launches a SwiftUI app with a single window hosting `{component_name}View(...)`. The first run downloads no dependencies — the package only depends on the SwiftUI system framework.\n\n## What's in this directory\n\n| File | Purpose |\n|---|---|\n| `{component_name}.swift` | The Mosaic-compiled SwiftUI component. Place inside `Sources/App/` for SwiftPM to pick it up. |\n| `Package.swift` | SwiftPM manifest. Pinned swift-tools-version per UI32 spec §3.6.3. |\n| `Sources/App/App.swift` | `@main App` with `WindowGroup` mounting `{component_name}View(...)` with sample slot values and a dispatch closure. |\n| `README.md` | This file. |\n\n## Layout\n\nFor SwiftPM to compile the component, move `{component_name}.swift` into `Sources/App/` (next to `App.swift`):\n\n```sh\nmkdir -p Sources/App\nmv {component_name}.swift Sources/App/\nswift run\n```\n\n## Editing\n\nEvery file except `{component_name}.swift` carries an AUTO-GENERATED banner. Re-running `mosaic-compile --emit-project` will overwrite them. To customise the shell, remove the banner from a file and rename or relocate it; the next `--emit-project` run will recreate the original at its original name without touching your forked copy.\n"
    )
}

// =====================================================================
// Part-style lowering — `.msl` `part` blocks → SwiftUI view modifiers.
//
// Covers base styles and state-block lowering. Slot-owned enum states
// activate from component properties; automatic input states and explicit
// `state-when-<name>` node predicates remain the more-specific layers.
// SwiftUI stores raw `StyleProp` values so each node can lower them with
// the right indentation and active conditions.
// =====================================================================

/// Part styles plus ordered UI49 slot-state metadata.
///
/// Built once in [`from_pipeline`] and threaded through the view-tree
/// walker.  The base-state entries are keyed by the part name verbatim
/// (e.g. `cell`, `header`, `row`).  State-block entries are keyed under
/// a composite `{part}:{state}` key — `cell:selected`, `cell:editing`,
/// etc — mirroring the React emitter's `build_part_style_map` shape so
/// downstream tooling that walks "which parts have author-declared
/// styles?" can share the same data structure across backends.
///
/// Empty styles retain empty indexes, so every lookup returns `None` and
/// emission proceeds unchanged.
#[derive(Debug)]
struct PartStyleEntry {
    props: Vec<StyleProp>,
    transitions: Vec<StyleTransition>,
}

#[derive(Debug)]
struct SlotStateStyle {
    cond_expr: String,
    state_key: String,
}

#[derive(Debug)]
struct PartStyleMap {
    entries: HashMap<String, PartStyleEntry>,
    slot_states: HashMap<String, Vec<SlotStateStyle>>,
}

impl PartStyleMap {
    fn get(&self, key: &str) -> Option<&PartStyleEntry> {
        self.entries.get(key)
    }

    fn insert(&mut self, key: String, value: PartStyleEntry) -> Option<PartStyleEntry> {
        self.entries.insert(key, value)
    }

    fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }
}
const CONCRETE_MODIFIER_HELPERS_KEY: &str = "_mosaic:concrete-modifier-helpers";

// Environment propagation preserves the authored design when a descendant
// changes only its size. File-private helpers can coexist across components.
const TYPOGRAPHY_HELPER_SWIFT: &str = r#"
private struct _MosaicFontDesignKey: EnvironmentKey {
    static let defaultValue: Font.Design = .default
}
private extension EnvironmentValues {
    var _mosaicFontDesign: Font.Design {
        get { self[_MosaicFontDesignKey.self] }
        set { self[_MosaicFontDesignKey.self] = newValue }
    }
}
private struct _MosaicFontSize: ViewModifier {
    let value: Double
    @Environment(\.font) private var inheritedFont
    @Environment(\._mosaicFontDesign) private var design
    func body(content: Content) -> some View {
        content.font(value.isFinite && value > 0
            ? Font.system(size: CGFloat(value), design: design)
            : inheritedFont)
    }
}
"#;

fn font_size_prop(node: &LayoutNode) -> Option<&LayoutPropValue> {
    node.props.iter().find(|p| p.name == "font-size").map(|p| &p.value)
}

/// Keep capability reports aligned with accepted SwiftUI font bindings.
pub fn has_native_font_size(node: &LayoutNode) -> bool {
    if !matches!(node.tag.as_str(), "Text" | "HostInput" | "HostButton" | "HostTable") { return false; }
    match font_size_prop(node) {
        Some(LayoutPropValue::Number(n)) => n.is_finite() && *n > 0.0,
        Some(LayoutPropValue::SlotRef(slot)) => validate_slot_or_field_name(&to_camel_case_first_lower(slot)).is_ok(),
        _ => false,
    }
}

fn validate_typography(node: &LayoutNode) -> Result<(), PipelineEmitError> {
    if font_size_prop(node).is_some() && !has_native_font_size(node) {
        return Err(PipelineEmitError::InvalidTypography(format!("{} requires a positive finite literal or safe slot on a supported text primitive", node.tag)));
    }
    for child in &node.children { validate_typography(child)?; }
    Ok(())
}

const SLIDER_HELPER_SWIFT: &str = r#"private struct _MosaicSlider: View {
    let value: Double
    let minimum: Double
    let maximum: Double
    let step: Double?
    let disabled: Bool
    let onChange: ((Double) -> Void)?
    let onCommit: ((Double) -> Void)?
    @State private var liveValue: Double

    init(
        value: Double,
        minimum: Double,
        maximum: Double,
        step: Double?,
        disabled: Bool,
        onChange: ((Double) -> Void)?,
        onCommit: ((Double) -> Void)?
    ) {
        self.value = value
        self.minimum = minimum
        self.maximum = maximum
        self.step = step
        self.disabled = disabled
        self.onChange = onChange
        self.onCommit = onCommit
        _liveValue = State(initialValue: value)
    }

    private var binding: Binding<Double> {
        Binding(
            get: { liveValue },
            set: { newValue in
                liveValue = newValue
                onChange?(newValue)
            }
        )
    }

    private func editingChanged(_ editing: Bool) {
        if !editing { onCommit?(liveValue) }
    }

    var body: some View {
        Group {
            if let step, step > 0 {
                Slider(
                    value: binding,
                    in: minimum...maximum,
                    step: step,
                    onEditingChanged: editingChanged
                )
            } else {
                Slider(
                    value: binding,
                    in: minimum...maximum,
                    onEditingChanged: editingChanged
                )
            }
        }
        .disabled(disabled)
        .onChange(of: value) { liveValue = $0 }
    }
}
"#;

const HOVER_STATE_HELPER_SWIFT: &str = r#"private struct _MosaicHoverState: View {
    @State private var isHovered = false
    private let content: (Bool) -> AnyView

    init(content: @escaping (Bool) -> AnyView) {
        self.content = content
    }

    @ViewBuilder
    var body: some View {
#if os(macOS)
        content(isHovered)
            .onHover { isHovered = $0 }
#else
        content(false)
#endif
    }
}
"#;

const FOCUS_STATE_HELPER_SWIFT: &str = r#"private struct _MosaicFocusState: View {
    @FocusState private var isFocused: Bool
    private let autoFocus: Bool
    private let content: (Bool) -> AnyView

    init(autoFocus: Bool = false, content: @escaping (Bool) -> AnyView) {
        self.autoFocus = autoFocus
        self.content = content
    }

    var body: some View {
        content(isFocused)
            .focused($isFocused)
            .onAppear {
                if autoFocus && !isFocused { isFocused = true }
            }
    }
}
"#;

/// UI25 §4 — a text area's commit chord: Cmd+Return (macOS, iPadOS with a
/// hardware keyboard), and Ctrl+Return, which every other backend accepts
/// too. Return alone is the `TextEditor`'s line break and returns
/// `.ignored`, so it still reaches the text; a chord returns `.handled`,
/// so it inserts nothing. `"\u{3}"` is the keypad Enter.
///
/// `onKeyPress` sees the key while the editor it modifies has focus, so two
/// text areas on one screen each commit only themselves. A hidden
/// `.keyboardShortcut` button would be window-wide instead, and in practice
/// did not fire while a `TextEditor` was first responder.
///
/// `onKeyPress` is macOS 14 / iOS 17, newer than the generated package's
/// floor (macOS 13 / iOS 16), so the check lives here. On the older systems
/// the editor still edits; it has no commit chord.
const COMMIT_CHORD_HELPER_SWIFT: &str = r#"private struct _MosaicCommitChord: ViewModifier {
    let commit: () -> Void

    @ViewBuilder
    func body(content: Content) -> some View {
        if #available(macOS 14.0, iOS 17.0, *) {
            content.onKeyPress(keys: [.return, KeyEquivalent("\u{3}")], phases: .down) { press in
                guard press.modifiers.contains(.command) || press.modifiers.contains(.control) else {
                    return .ignored
                }
                commit()
                return .handled
            }
        } else {
            content
        }
    }
}
"#;

const PRESS_STATE_HELPER_SWIFT: &str = r#"private struct _MosaicPressState: View {
    @GestureState private var isPressed = false
    private let content: (Bool) -> AnyView

    init(content: @escaping (Bool) -> AnyView) {
        self.content = content
    }

    var body: some View {
        content(isPressed)
            .simultaneousGesture(
                DragGesture(minimumDistance: 0)
                    .updating($isPressed) { _, state, _ in state = true }
            )
    }
}
"#;

const TABLE_ROW_HELPER_SWIFT: &str = r#"private struct _MosaicTableRow<Value>: Identifiable {
    let id: Int
    let values: [Value]
}
"#;

// =====================================================================
// HostTable column-widths threading — TableContext
// =====================================================================

/// Per-`HostTable` discovered context for column-width threading.
///
/// SwiftUI has no direct analog of HTML's `<colgroup><col width>` — the
/// kernel's `HostTableColGroup` block carries per-column widths via a
/// slot which the .mll's `For ( each: slot: column-widths, as: w,
/// index: cw ) { Col [col] ( width: ( w ) ) }` shape lifts to a list.
/// To render those widths in SwiftUI we attach `.frame(width:
/// columnWidths[Int(<idx>)])` to each cell view, where `<idx>` is the
/// column index from the enclosing cell-emitting `For`.
///
/// `column_widths_slot` is the Swift identifier (post-camel-case) for
/// the column-widths array.  It is `None` when the HostTable has no
/// `HostTableColGroup`, when the ColGroup does not contain a `For`
/// whose body is a `Col`, or when the For's `each:` is not a `SlotRef`.
/// In any of those cases the emitter falls back to today's
/// auto-sized-cell behaviour and the visible diff is just
/// `HStack(spacing: 0)` (still applied because the HostTable itself
/// signals border-collapse semantics).
///
/// The context is set only at HostTable entry and threaded down
/// through `emit_view_tree`/`emit_children`/`container`/`emit_for_swift`
/// /`emit_if_swift` so deeply-nested Rows inside e.g. a
/// `For (each: viewport-rows)` body still see it.  Width threading
/// itself fires only for Fors in *cell-position* (a direct child of a
/// Row inside the HostTable) — gated by [`emit_table_cell`] and the
/// `width_thread` flag on `emit_for_swift`.
struct TableContext {
    /// Swift identifier (e.g. `columnWidths`) referring to the
    /// column-widths array.  `None` when no addressable column-widths
    /// slot was discovered; cells render unchanged in that case.
    column_widths_slot: Option<String>,
}

/// Scan a `HostTable` node's immediate children for a
/// `HostTableColGroup > For (each: slot: <name>) { Col ... }` shape and
/// extract the column-widths slot name (camel-cased).
///
/// This is a structural match — the For's `each:` must be a `SlotRef`
/// (not an Expr or Keyword), it must have an `as:` binding, the body
/// must contain a `Col` primitive (the standard col-group cell tag
/// from UI31 §3.2).  When the match fails, returns a [`TableContext`]
/// with `column_widths_slot: None` — cells then render at their
/// natural text-content width, and only the `HStack(spacing: 0)`
/// edit applies.
///
/// The returned identifier is the camelCased slot name passed through
/// [`is_safe_swift_identifier`]: a `column-widths` slot becomes
/// `columnWidths`.  Authors who name their slot something the
/// identifier check rejects (which today's NAME grammar cannot
/// produce, but the gate is defense-in-depth) silently fall back to
/// `None`.
fn extract_table_context(host_table: &LayoutNode) -> TableContext {
    for child in &host_table.children {
        if child.tag != "HostTableColGroup" {
            continue;
        }
        // The col-group's first For child is the column-widths iterator.
        // Authors may add comments / annotations between elements, but
        // structurally the For is what we need; we accept the first one
        // we find rather than insisting on it being the only child.
        for cg_child in &child.children {
            if cg_child.tag != "For" {
                continue;
            }
            // The For body must be a `Col`.  We don't require it to be
            // the ONLY child of the For (the .mll grammar guarantees a
            // single child today, but the check is permissive — any
            // `Col` in the body is enough).
            let has_col = cg_child.children.iter().any(|n| n.tag == "Col");
            if !has_col {
                continue;
            }
            // Extract the `each:` slot.  An Expr- or Keyword-valued
            // `each:` cannot be threaded as an indexed Swift array here
            // (the index lookup requires a Swift identifier), so we
            // skip those and return `None`.
            if let Some(slot) = find_slot_ref_prop(cg_child, "each") {
                let camel = to_camel_case_first_lower(slot);
                if is_safe_swift_identifier(&camel) {
                    return TableContext {
                        column_widths_slot: Some(camel),
                    };
                }
            }
        }
    }
    TableContext {
        column_widths_slot: None,
    }
}


/// Expand the CSS `border` shorthand into the longhands this emitter lowers.
///
/// `border : "1px solid #32463b"` reached NOTHING: every reader asks for
/// `border-width` / `border-color`, and nobody asked for `border`. VisiCalc
/// is the one product that authors the shorthand, and it rendered with **no
/// borders at all** on SwiftUI -- zero `.overlay(..)` in its generated Swift,
/// against 104 for task-app and 240 for engram-app. With this expansion it
/// emits 12, and the other products' Swift is byte-identical.
///
/// The same defect was fixed for Qt in #15255. Found here by mapping the
/// SwiftUI drop reporter's output the same way, which is the argument for
/// having a reporter per backend rather than one.
///
/// An explicit longhand wins; a ZERO width expands to nothing, because
/// `border: 0px` means NO border and synthesising `border-width: 0` invites
/// the defect fixed in mosaic-emit-compose where a zero width asked for a
/// hairline; and a `solid` style is not synthesised, since it is the only
/// stroke SwiftUI draws and emitting it would add a property no reader wants.
///
/// Expansion is ALL-OR-NOTHING. Every token must be recognised -- a width
/// this emitter can parse, a stroke keyword it draws, or a colour
/// `swiftui_color_value` accepts. One token it cannot place abandons the
/// expansion and leaves the shorthand alone, so the loss stays reported
/// instead of becoming a border in the fallback grey that nothing records.
fn expand_border_shorthand(props: &mut Vec<StyleProp>) {
    let Some(shorthand) = props
        .iter()
        .find(|p| p.name == "border")
        .map(|p| p.value.clone())
    else {
        return;
    };

    let (mut width, mut style, mut color) = (None, None, None);
    for token in shorthand.split_whitespace() {
        if matches!(token, "solid" | "dashed" | "dotted" | "double" | "none") {
            style.get_or_insert(token);
        } else if swiftui_color_value(token).is_some() {
            color.get_or_insert(token);
        } else if strip_css_px(token).parse::<f64>().is_ok() {
            width.get_or_insert(token);
        } else {
            // An UNRECOGNISED token abandons the whole expansion, leaving
            // the shorthand in place so `dropped_style_properties` keeps
            // reporting it.
            //
            // The tempting alternative -- expand what parsed and discard the
            // rest -- trades a loud loss for a silent one. `border: 1px solid
            // notacolour` would emit a border in the WRONG colour (the
            // `Color.gray` fallback) and report nothing at all, because
            // removing the shorthand also removes it from the report. A
            // half-understood value is not a value.
            //
            // Classifying against `swiftui_color_value` rather than a `#`
            // prefix is what makes this reachable: it is the same allowlist
            // the emitter itself uses, so this function cannot accept a
            // colour the emitter will later reject.
            return;
        }
    }

    let zero_width =
        width.is_some_and(|w| strip_css_px(w).parse::<f64>().is_ok_and(|n| n == 0.0));
    if style == Some("none") || zero_width {
        props.retain(|p| p.name != "border");
        return;
    }

    let mut expanded = false;
    for (name, value) in [
        ("border-width", width),
        ("border-style", style.filter(|kind| *kind != "solid")),
        ("border-color", color),
    ] {
        let Some(value) = value else { continue };
        if props.iter().any(|p| p.name == name) {
            continue;
        }
        props.push(StyleProp {
            name: name.to_string(),
            value: value.to_string(),
        });
        expanded = true;
    }

    // Desugared: left in place the shorthand would be reported as a dropped
    // property forever, because nothing reads it by that name. An
    // UNPARSEABLE value expands to nothing and is deliberately KEPT, so a
    // real loss stays visible.
    if expanded {
        props.retain(|p| p.name != "border");
    }
}

/// Build a `part_name → style entry` map from a [`StyleDef`].
///
/// Mirrors `mosaic_emit_react::pipeline::build_part_style_map` in shape
/// but keeps props and structured transitions rather than a pre-rendered
/// string. SwiftUI modifier chains are indent-sensitive, and transitions
/// need the matching state predicate at each call site.
///
/// Two key shapes populate the map:
///   * Bare part name (`cell`) → that part's base props and transitions.
///   * Composite `{part}:{state}` (`cell:selected`) → that state
///     block's overriding props and entry transitions.
///
/// Entries with neither props nor transitions are skipped.
fn build_part_style_map(style: &StyleDef) -> PartStyleMap {
    let mut out = PartStyleMap {
        entries: HashMap::with_capacity(style.parts.len()),
        slot_states: HashMap::new(),
    };
    for part in &style.parts {
        if !part.base.is_empty() || !part.transitions.is_empty() {
            let mut base = part.base.clone();
            expand_border_shorthand(&mut base);
            out.insert(
                part.name.clone(),
                PartStyleEntry {
                    props: base,
                    transitions: part.transitions.clone(),
                },
            );
        }
        // State blocks (`state selected { ... }`) are surfaced under a
        // composite key `{part}:{state}` so [`collect_state_layers`]
        // can look up the matching state-when prop without having to
        // walk `style.parts` again.  Matches the React emitter's
        // shape (`build_part_style_map` in `mosaic-emit-react`).
        for state in &part.states {
            if !state.props.is_empty() || !state.transitions.is_empty() {
                let key = format!("{}:{}", part.name, state.state);
                out.insert(
                    key,
                    PartStyleEntry {
                        props: state.props.clone(),
                        transitions: state.transitions.clone(),
                    },
                );
            }
        }
    }
    out
}

fn populate_slot_state_styles(
    part_styles: &mut PartStyleMap,
    style: &StyleDef,
    slots: &[SlotDecl],
) {
    for part in &style.parts {
        let mut owned = Vec::new();
        for slot in slots {
            let slot_ident = to_camel_case_first_lower(&slot.name);
            for state in part
                .states
                .iter()
                .filter(|state| state.slot.as_deref() == Some(slot.name.as_str()))
            {
                let state_key = format!("{}:{}", part.name, state.state);
                if !part_styles.contains_key(&state_key) {
                    continue;
                }
                // UI57 -- a bool slot activates by truthiness; the enum
                // shape would compare a Bool to a String and not compile.
                let cond_expr = if state.slot_is_bool {
                    format!("({slot_ident})")
                } else {
                    format!(
                        "({slot_ident} == \"{}\")",
                        escape_swift_string(&state.state)
                    )
                };
                owned.push(SlotStateStyle {
                    cond_expr,
                    state_key,
                });
            }
        }
        if !owned.is_empty() {
            part_styles.slot_states.insert(part.name.clone(), owned);
        }
    }
}

fn has_explicit_state_when(node: &LayoutNode, state_name: &str) -> bool {
    let prop_name = format!("state-when-{state_name}");
    node.props.iter().any(|prop| prop.name == prop_name)
}

fn automatic_hover_style<'a>(
    node: &LayoutNode,
    part_styles: &'a PartStyleMap,
) -> Option<&'a PartStyleEntry> {
    let part_name = node.part_name.as_deref()?;
    if has_explicit_state_when(node, "hover") {
        return None;
    }
    part_styles.get(&format!("{part_name}:hover"))
}

fn layout_uses_automatic_hover(node: &LayoutNode, part_styles: &PartStyleMap) -> bool {
    automatic_hover_style(node, part_styles).is_some()
        || node
            .children
            .iter()
            .any(|child| layout_uses_automatic_hover(child, part_styles))
}

fn primitive_supports_automatic_focus(tag: &str) -> bool {
    matches!(
        tag,
        "HostInput" | "HostNumberInput" | "HostButton" | "HostCheckbox" | "HostRadio" | "HostLink"
    )
}

fn automatic_focus_style<'a>(
    node: &LayoutNode,
    part_styles: &'a PartStyleMap,
) -> Option<&'a PartStyleEntry> {
    let part_name = node.part_name.as_deref()?;
    if !primitive_supports_automatic_focus(&node.tag) || has_explicit_state_when(node, "focused") {
        return None;
    }
    part_styles.get(&format!("{part_name}:focused"))
}

fn layout_uses_automatic_focus(node: &LayoutNode, part_styles: &PartStyleMap) -> bool {
    automatic_focus_style(node, part_styles).is_some()
        || (node.tag == "HostInput" && find_keyword_prop(node, "auto-focus") == Some("true"))
        || node
            .children
            .iter()
            .any(|child| layout_uses_automatic_focus(child, part_styles))
}

fn primitive_supports_automatic_press(tag: &str) -> bool {
    matches!(
        tag,
        "HostButton" | "HostCheckbox" | "HostRadio" | "HostLink"
    )
}

fn automatic_press_style<'a>(
    node: &LayoutNode,
    part_styles: &'a PartStyleMap,
) -> Option<&'a PartStyleEntry> {
    let part_name = node.part_name.as_deref()?;
    if !primitive_supports_automatic_press(&node.tag) || has_explicit_state_when(node, "pressed") {
        return None;
    }
    part_styles.get(&format!("{part_name}:pressed"))
}

fn layout_uses_automatic_press(node: &LayoutNode, part_styles: &PartStyleMap) -> bool {
    automatic_press_style(node, part_styles).is_some()
        || node
            .children
            .iter()
            .any(|child| layout_uses_automatic_press(child, part_styles))
}

fn layout_contains_tag(node: &LayoutNode, tag: &str) -> bool {
    node.tag == tag
        || node
            .children
            .iter()
            .any(|child| layout_contains_tag(child, tag))
}

fn layout_contains_native_table(node: &LayoutNode) -> bool {
    (node.tag == "HostTable" && host_table_has_native_semantics(node))
        || node.children.iter().any(layout_contains_native_table)
}

/// One state layer collected from a node's `state-when-<X>: ( expr )` props.
///
/// `cond_expr` is the Swift expression for the predicate (already
/// camel-cased / Expr-lowered by [`collect_state_layers`]); `props` is
/// the matching `state X { ... }` block's overriding props from the
/// `.msl`.
///
/// Order in `Vec<StateLayer>` is declaration order on the node, which
/// is also the order React emits state-when spreads in — so when we
/// fold these into a nested ternary in [`swiftui_modifier_chain`], the
/// LAST layer becomes the OUTERMOST condition (highest precedence).
struct StateLayer<'a> {
    /// The Swift conditional expression text, e.g.
    /// `( r == selectedRow && c == selectedCol )`.
    cond_expr: String,
    /// The state block's overriding properties.
    props: &'a [StyleProp],
    /// Transitions used while entering this state.
    transitions: &'a [StyleTransition],
}

/// Walk a layout node's props for `state-when-<X>: ( expr )` entries
/// and produce a list of [`StateLayer`] values that the modifier-chain
/// builder can fold into nested ternaries.
///
/// The author surface:
///
/// ```text
/// Box [ cell ] (
///   state-when-selected: slot: is-selected ,
///   state-when-editing:  slot: is-editing
/// ) { ... }
/// ```
///
/// After UI34 package-resolver substitution, the slot refs typically
/// become `LayoutPropValue::Expr` values like
/// `( r == selectedRow && c == selectedCol )`.
///
/// **Trust model.**  The `cond_expr` text comes from the developer-
/// supplied `.msl` / `.mll` source and is interpolated verbatim into
/// the generated Swift inside a parenthesised position.  The moslayout
/// parser already wraps `Expr` values in `( ... )`, so balanced
/// parentheses keep the expression contained.  This mirrors what the
/// React emitter does — we don't add new escaping (see
/// `mosaic_emit_react::pipeline` lines 895–960).
fn collect_state_layers<'a>(
    node: &LayoutNode,
    part_name: &str,
    part_styles: &'a PartStyleMap,
) -> Vec<StateLayer<'a>> {
    let mut layers = Vec::new();
    for prop in &node.props {
        let Some(state_name) = prop.name.strip_prefix("state-when-") else {
            continue;
        };
        let state_key = format!("{part_name}:{state_name}");
        let Some(state_style) = part_styles.get(&state_key) else {
            // `state-when-X` declared without a matching `state X { }`
            // block — silently skip (matches React's posture).
            continue;
        };
        let cond_expr = match &prop.value {
            LayoutPropValue::Expr(t) => t.clone(),
            LayoutPropValue::SlotRef(s) => to_camel_case_first_lower(s),
            LayoutPropValue::Keyword(k) => k.clone(),
            // EmitRef / Number / String don't make sense as boolean
            // predicates — drop the whole layer rather than emit a
            // condition that won't compile.
            _ => continue,
        };
        layers.push(StateLayer {
            cond_expr,
            props: state_style.props.as_slice(),
            transitions: state_style.transitions.as_slice(),
        });
    }
    layers
}

fn collect_slot_state_layers<'a>(
    part_name: &str,
    part_styles: &'a PartStyleMap,
) -> Vec<StateLayer<'a>> {
    part_styles
        .slot_states
        .get(part_name)
        .into_iter()
        .flatten()
        .filter_map(|state| {
            let style = part_styles.get(&state.state_key)?;
            Some(StateLayer {
                cond_expr: state.cond_expr.clone(),
                props: style.props.as_slice(),
                transitions: style.transitions.as_slice(),
            })
        })
        .collect()
}

fn collect_state_layers_for_emission<'a>(
    node: &LayoutNode,
    part_name: &str,
    part_styles: &'a PartStyleMap,
    uses_automatic_hover: bool,
    uses_automatic_focus: bool,
    uses_automatic_press: bool,
) -> Vec<StateLayer<'a>> {
    let mut layers = collect_slot_state_layers(part_name, part_styles);
    if uses_automatic_hover {
        if let Some(hover_style) = part_styles.get(&format!("{part_name}:hover")) {
            layers.push(StateLayer {
                cond_expr: "__mosaicHoverActive".to_string(),
                props: hover_style.props.as_slice(),
                transitions: hover_style.transitions.as_slice(),
            });
        }
    }
    if uses_automatic_focus {
        if let Some(focus_style) = part_styles.get(&format!("{part_name}:focused")) {
            layers.push(StateLayer {
                cond_expr: "__mosaicFocusActive".to_string(),
                props: focus_style.props.as_slice(),
                transitions: focus_style.transitions.as_slice(),
            });
        }
    }
    if uses_automatic_press {
        if let Some(press_style) = part_styles.get(&format!("{part_name}:pressed")) {
            layers.push(StateLayer {
                cond_expr: "__mosaicPressActive".to_string(),
                props: press_style.props.as_slice(),
                transitions: press_style.transitions.as_slice(),
            });
        }
    }
    layers.extend(collect_state_layers(node, part_name, part_styles));
    layers
}

/// Strip a trailing `px` suffix from a CSS length value.
///
/// `strip_css_px("12px")` → `"12"`; `strip_css_px("auto")` → `"auto"`.
/// We're permissive: anything that doesn't end in `px` falls through
/// unchanged.  SwiftUI's modifier vocabulary treats numeric lengths as
/// device-independent points (the same magnitude as CSS `px` at 1×), so
/// dropping the suffix is the right lowering — no unit conversion.
fn strip_css_px(v: &str) -> &str {
    v.strip_suffix("px").unwrap_or(v)
}

/// Convert a CSS color value to a Swift `Color(...)` expression.
///
/// Recognised forms:
///
/// | input            | output                                                 |
/// |------------------|--------------------------------------------------------|
/// | `#rrggbb`        | `Color(red: R, green: G, blue: B)` (each / 255, 3 dp)  |
/// | `#rgb`           | as above, after expanding each nibble (`#abc` → `#aabbcc`) |
/// | named CSS color  | `Color.white` / `Color.black` / `Color.clear` etc.     |
/// | anything else    | `Color.clear` (safe fall-through, file still compiles) |
///
/// The 3-decimal-place rounding is load-bearing for the unit tests:
/// `0x1e / 255` is `0.117647…`, which we round to `0.118` so the
/// expected-string assertions stay short and stable.  3 dp is also
/// well below the precision SwiftUI ultimately renders at (its color
/// pipeline quantises to 8-bit per channel before display), so the
/// rounding is lossless in practice.
/// UI79 -- splits `border-<edge>-<width|color>` into an edge index and
/// which half it sets. `None` for anything else, including `-style` (only
/// `solid` is drawn, so it must reach the drop reporter) and
/// `border-top-left-radius`, which is a CORNER: it splits into
/// `top-left` + `radius` and fails the edge match.
///
/// Index order is CSS's own: top, right, bottom, left.
fn per_edge_border(name: &str) -> Option<(usize, &'static str)> {
    let rest = name.strip_prefix("border-")?;
    let (edge, which) = rest.rsplit_once('-')?;
    let idx = match edge {
        "top" => 0,
        "right" => 1,
        "bottom" => 2,
        "left" => 3,
        _ => return None,
    };
    match which {
        "width" => Some((idx, "width")),
        "color" => Some((idx, "color")),
        _ => None,
    }
}

fn lowered_solid_per_edge_style(props: &[StyleProp], name: &str, value: &str) -> bool {
    let Some(edge) = name
        .strip_prefix("border-")
        .and_then(|rest| rest.strip_suffix("-style"))
        .filter(|edge| matches!(*edge, "top" | "right" | "bottom" | "left"))
    else {
        return false;
    };
    if value.trim() != "solid" {
        return false;
    }
    let width_name = format!("border-{edge}-width");
    props
        .iter()
        .rev()
        .find(|prop| prop.name == width_name)
        .and_then(|prop| strip_css_px(prop.value.trim()).parse::<f64>().ok())
        .is_some_and(|width| width.is_finite() && width > 0.0)
}

/// A SwiftUI `Color` expression for an authored colour, or `None` when the
/// value is not one this emitter can resolve.
///
/// #15141 -- this used to be total, falling back to `Color.clear`. That
/// answer compiles, renders, and renders INVISIBLE, so the mistake shows
/// up as "the text vanished" far from the authored value that caused it.
/// `color: inherit` -- a CSS-wide keyword, and a reasonable thing to
/// author -- hit it, and so did every unrecognised colour name.
///
/// `None` lets the caller keep what it had, leaving the view unstyled
/// rather than invisible, matching how `px_or_none` handles lengths here.
fn swiftui_color_value(v: &str) -> Option<String> {
    let trimmed = v.trim();

    // Hex shorthand (`#rgb`) — expand each nibble to a byte (`#a` →
    // `#aa`) and fall into the 6-digit path.
    let expanded: String;
    let hex_body: Option<&str> = if let Some(body) = trimmed.strip_prefix('#') {
        if body.len() == 3 && body.chars().all(|c| c.is_ascii_hexdigit()) {
            expanded = body.chars().flat_map(|c| [c, c]).collect::<String>();
            Some(expanded.as_str())
        } else if body.len() == 6 && body.chars().all(|c| c.is_ascii_hexdigit()) {
            Some(body)
        } else {
            None
        }
    } else {
        None
    };

    if let Some(hex) = hex_body {
        let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(0);
        let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(0);
        let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(0);
        let rf = round3(f64::from(r) / 255.0);
        let gf = round3(f64::from(g) / 255.0);
        let bf = round3(f64::from(b) / 255.0);
        return Some(format!("Color(red: {rf}, green: {gf}, blue: {bf})"));
    }

    // Named CSS colors that SwiftUI has a direct enum case for. An
    // unknown name yields `None` and is dropped -- see the doc comment:
    // the generated file compiles either way, and not painting is far
    // safer than painting something invisible.
    match trimmed {
        "white" => Some("Color.white".to_string()),
        "black" => Some("Color.black".to_string()),
        // `transparent` stays a REAL answer: an author asking for nothing
        // painted gets nothing painted. Only the catch-all goes.
        "clear" | "transparent" => Some("Color.clear".to_string()),
        "red" => Some("Color.red".to_string()),
        "green" => Some("Color.green".to_string()),
        "blue" => Some("Color.blue".to_string()),
        "yellow" => Some("Color.yellow".to_string()),
        "orange" => Some("Color.orange".to_string()),
        "pink" => Some("Color.pink".to_string()),
        "purple" => Some("Color.purple".to_string()),
        "gray" | "grey" => Some("Color.gray".to_string()),
        _ => None,
    }
}

/// Round a float to three decimal places.
///
/// SwiftUI `Color(red:green:blue:)` takes `Double`s in the `[0, 1]`
/// range; rounding to 3 dp keeps the emitted source short and the
/// unit-test expected strings stable.  See [`swiftui_color_value`] for
/// why 3 dp is enough precision.
fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Convert a resolved MSL duration to deterministic Swift seconds.
fn swiftui_duration_seconds(duration: &str) -> Option<String> {
    let duration = duration.trim();
    let seconds = if let Some(milliseconds) = duration.strip_suffix("ms") {
        milliseconds.trim().parse::<f64>().ok()? / 1000.0
    } else {
        let seconds = duration.strip_suffix('s')?;
        seconds.trim().parse::<f64>().ok()?
    };
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let mut rendered = format!("{seconds:.6}");
    while rendered.contains('.') && rendered.ends_with('0') {
        rendered.pop();
    }
    if rendered.ends_with('.') {
        rendered.push('0');
    }
    Some(rendered)
}

/// Lower one resolved MSL easing curve to a SwiftUI `Animation`.
fn swiftui_animation(transition: &StyleTransition) -> Option<String> {
    let duration = swiftui_duration_seconds(&transition.duration)?;
    let easing = transition.easing.trim();
    let constructor = match easing {
        "linear" => format!("Animation.linear(duration: {duration})"),
        "ease" | "ease-in-out" => {
            format!("Animation.easeInOut(duration: {duration})")
        }
        "ease-in" => format!("Animation.easeIn(duration: {duration})"),
        "ease-out" => format!("Animation.easeOut(duration: {duration})"),
        _ => {
            let values = easing
                .strip_prefix("cubic-bezier(")?
                .strip_suffix(')')?
                .split(',')
                .map(str::trim)
                .map(str::parse::<f64>)
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            if values.len() != 4 || values.iter().any(|value| !value.is_finite()) {
                return None;
            }
            format!(
                "Animation.timingCurve({}, {}, {}, {}, duration: {duration})",
                values[0], values[1], values[2], values[3]
            )
        }
    };
    Some(constructor)
}

/// Resolve the effective animation for one style property.
///
/// Base transitions are the fallback for every state change. A transition
/// declared inside a state replaces that fallback only while entering that
/// state. Leaving the state therefore uses the base transition, or no
/// animation when the part has no base transition.
fn swiftui_animation_for_property(
    property: &str,
    base_transitions: &[StyleTransition],
    state_layers: &[StateLayer],
) -> Option<String> {
    let mut animation = base_transitions
        .iter()
        .rev()
        .find(|transition| transition.property == property)
        .and_then(swiftui_animation);

    for layer in state_layers {
        let Some(state_animation) = layer
            .transitions
            .iter()
            .rev()
            .find(|transition| transition.property == property)
            .and_then(swiftui_animation)
        else {
            continue;
        };
        animation = Some(match animation {
            Some(fallback) => format!(
                "(({}) ? {} : {})",
                layer.cond_expr, state_animation, fallback
            ),
            None => format!("(({}) ? {} : nil)", layer.cond_expr, state_animation),
        });
    }
    animation
}

/// Attach property-scoped implicit animation to the current modifier.
///
/// Observing the final lowered property expression instead of the raw state
/// predicate means SwiftUI only starts the animation when that property's
/// value actually changes.
fn push_swiftui_animation(
    out: &mut String,
    pad: &str,
    property: &str,
    value_expr: &str,
    base_transitions: &[StyleTransition],
    state_layers: &[StateLayer],
) {
    if let Some(animation) =
        swiftui_animation_for_property(property, base_transitions, state_layers)
    {
        out.push_str(&format!(
            "\n{pad}.animation({animation}, value: {value_expr})"
        ));
    }
}

/// Lower Mosaic's portable elevation intent to a SwiftUI shadow.
///
/// The y offsets (4 / 16) match the depth constants used by XAML, Compose,
/// Qt, and Flutter. SwiftUI's shadow API also needs a blur radius and color,
/// so use the same 8 / 24 softness and 25% black used by Flutter's native
/// elevation lowering. The authored CSS `box-shadow` value is deliberately
/// not parsed here: `elevation` is the portable signal, while arbitrary and
/// inset CSS shadows remain explicit drawing-effect debt.
fn swiftui_elevation_shadow(value: &str) -> Option<&'static str> {
    match value.trim().trim_matches('"') {
        "raised" => Some("color: Color.black.opacity(0.25), radius: 8, x: 0, y: 4"),
        "overlay" => Some("color: Color.black.opacity(0.25), radius: 24, x: 0, y: 16"),
        _ => None,
    }
}

/// A single centered CSS degree rotation maps to SwiftUI's visual rotation,
/// which leaves the view's layout footprint alone. Parse and reserialize the
/// number so authored text never enters generated Swift as executable syntax.
/// Other transform functions, units and chains stay explicit style debt.
fn swiftui_rotation_degrees(value: &str) -> Option<String> {
    let angle = value.trim().trim_matches('"').trim()
        .strip_prefix("rotate(")?.strip_suffix("deg)")?.trim()
        .parse::<f64>().ok()?;
    angle.is_finite().then(|| angle.to_string())
}

/// Build a SwiftUI view-modifier chain from a slice of [`StyleProp`].
///
/// Each modifier renders on its own line, prefixed by `\n` + an indent of
/// `indent` spaces.  When no property in `props` maps to a recognised
/// modifier the returned string is empty — callers MUST treat empty as
/// "do not splice anything" so a node with only unknown styles renders
/// identically to a node with no part_name at all.
///
/// ## Property → modifier table (v1 coverage)
///
/// | Mosstyle property                              | SwiftUI                                                          |
/// |------------------------------------------------|------------------------------------------------------------------|
/// | `width: Npx` + `height: Npx`                   | `.frame(width: N, height: N)` (single call)                      |
/// | `width: Npx` alone                             | `.frame(width: N)`                                               |
/// | `height: Npx` alone                            | `.frame(height: N)`                                              |
/// | `padding: Npx`                                 | `.padding(N)`                                                    |
/// | `background: <color>`                          | `.background(<color>)`                                           |
/// | `color: <color>`                               | `.foregroundColor(<color>)`                                      |
/// | `font-size: Npx` + `font-family: monospace`    | `.font(.system(size: N, design: .monospaced))`                   |
/// | `font-size: Npx` alone                         | `.font(.system(size: N))`                                        |
/// | `font-family: monospace` alone                 | `.font(.system(.body, design: .monospaced))`                     |
/// | `font-weight: bold` / `700`                    | `.fontWeight(.bold)`                                             |
/// | `font-weight: semibold` / `SemiBold` / `600`   | `.fontWeight(.semibold)`                                         |
/// | `font-weight: medium` / `500`                  | `.fontWeight(.medium)`                                           |
/// | `border-width: Npx` (+ optional `border-color`)| `.border(<color or Color.gray>, width: N)`                       |
/// | `elevation: raised\|overlay`                    | `.shadow(color:..., radius: 8\|24, x: 0, y: 4\|16)`             |
/// | `opacity: N`                                   | `.opacity(N)`                                                    |
/// | `transform: rotate(Ndeg)`                      | `.rotationEffect(.degrees(N))`                                  |
/// | `text-align: left`/`center`/`right` (base only)| `alignment:` arg of `.frame(...)` (`.leading`/`.center`/`.trailing`) |
/// | anything else                                  | silently skipped (React emitter does the same for v1)            |
///
/// `border-style: solid` is silently ignored — SwiftUI's `.border` is
/// always a solid stroke.  `border-color` without `border-width` is also
/// dropped (the modifier needs the width).
///
/// ## Modifier ORDER (load-bearing)
///
/// Emitted top-to-bottom: `.foregroundColor` → `.font` → `.fontWeight`
/// → `.padding` → `.frame(width:,height:,alignment:)` → `.background`
/// → `.border` → `.rotationEffect` → `.shadow` → `.opacity`. Content styling and sizing come BEFORE paint
/// so the background fills, and the border strokes, the full frame rather
/// than a text-sized box. See the inline comment in the emission body.
///
/// ## `injected_width`
///
/// When `Some(expr)`, the `.frame(...)` ALWAYS emits and uses `expr`
/// (a Swift expression such as `columnWidths[Int(c)]`) for `width:`,
/// taking precedence over any `width` from the part's own props.  This
/// is how the HostTable column-width thread injects the cell width INTO
/// the chain at the correct position (before background/border) instead
/// of appending a trailing `.frame(width:)` that paints too late.
#[cfg(test)]
fn swiftui_modifier_chain(
    base_props: &[StyleProp],
    state_layers: &[StateLayer],
    indent: usize,
    injected_width: Option<&str>,
) -> String {
    swiftui_modifier_chain_with_transitions(base_props, &[], state_layers, indent, injected_width)
}

fn swiftui_modifier_chain_with_transitions(
    base_props: &[StyleProp],
    base_transitions: &[StyleTransition],
    state_layers: &[StateLayer],
    indent: usize,
    injected_width: Option<&str>,
) -> String {
    swiftui_modifier_chain_with_drops(
        base_props,
        base_transitions,
        state_layers,
        indent,
        injected_width,
    )
    .0
}

/// The modifier chain, plus every style property this lowering had no
/// expressible SwiftUI output for (issue #12022).
///
/// The drops are collected from the SAME `match` that does the lowering, not
/// from a parallel list of supported names. That matters: a parallel list goes
/// stale silently the moment a property stops being lowered, which is the exact
/// failure mode being reported on.
fn swiftui_modifier_chain_with_drops(
    base_props: &[StyleProp],
    base_transitions: &[StyleTransition],
    state_layers: &[StateLayer],
    indent: usize,
    injected_width: Option<&str>,
) -> (String, Vec<StyleProp>) {
    let mut dropped: Vec<StyleProp> = Vec::new();
    let pad = " ".repeat(indent);

    // Only accept `Npx` (or unitless `N`) for numeric length values.
    // `100%`, `auto`, `calc(...)` and other CSS forms have no clean
    // SwiftUI analog at this level — silently skip per the v1 cut.
    fn px_or_none(v: &str) -> Option<String> {
        let stripped = strip_css_px(v);
        if stripped
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
            && !stripped.is_empty()
        {
            Some(stripped.to_string())
        } else {
            None
        }
    }

    fn font_weight_swift(v: &str) -> Option<&'static str> {
        match v.trim() {
            "bold" | "700" => Some(".bold"),
            "semibold" | "SemiBold" | "600" => Some(".semibold"),
            "medium" | "500" => Some(".medium"),
            _ => None,
        }
    }

    fn tracking_points(base_props: &[StyleProp], value: &str) -> Option<String> {
        let value = value.trim().trim_matches('"').trim();
        if value == "0" {
            return Some("0".to_string());
        }
        let em = value.strip_suffix("em")?.trim().parse::<f64>().ok()?;
        let font_size = base_props
            .iter()
            .rev()
            .find(|prop| prop.name == "font-size")
            .and_then(|prop| px_or_none(&prop.value))?
            .parse::<f64>()
            .ok()?;
        let points = em * font_size;
        if !points.is_finite() {
            return None;
        }
        Some(((points * 1_000_000.0).round() / 1_000_000.0).to_string())
    }

    // Map a CSS `text-align` value to a SwiftUI `Alignment`.  The
    // alignment becomes the `alignment:` argument of the `.frame(...)`
    // call so the (now full-width) cell positions its content the way
    // the author asked — `text-align: right` on a spreadsheet number
    // column pins the digits to the right edge, etc.  Unrecognised
    // values (`justify`, etc.) map to `None` so no alignment is emitted.
    fn text_align_swift(v: &str) -> Option<&'static str> {
        match v.trim() {
            "left" | "start" => Some(".leading"),
            "center" => Some(".center"),
            "right" | "end" => Some(".trailing"),
            _ => None,
        }
    }

    let layer_count = state_layers.len();

    // One bucket per logical property.  We collect base values first,
    // then walk each state layer's props with the same matcher.  Each
    // bucket tracks an `Option<String>` per layer index so
    // [`layer_value`] can fold them into a nested ternary.
    let mut width = PropBucket::new(layer_count);
    let mut height = PropBucket::new(layer_count);
    // One bucket per edge rather than one for `padding`, because CSS
    // directional padding OVERRIDES the shorthand for that edge while
    // SwiftUI's `.padding(10).padding(.top, 5)` ADDS to it. Resolving the
    // four edges here and emitting explicit per-edge insets is the only way
    // to preserve CSS meaning. When all four agree -- the overwhelmingly
    // common case -- emission collapses back to a single `.padding(n)`, so
    // output for existing components is unchanged.
    let mut padding_top = PropBucket::new(layer_count);
    let mut padding_bottom = PropBucket::new(layer_count);
    let mut padding_leading = PropBucket::new(layer_count);
    let mut padding_trailing = PropBucket::new(layer_count);
    let mut background = PropBucket::new(layer_count);
    let mut foreground = PropBucket::new(layer_count);
    let mut font_size = PropBucket::new(layer_count);
    let mut font_family_mono = PropBucket::new(layer_count);
    let mut font_weight = PropBucket::new(layer_count);
    let mut letter_spacing = PropBucket::new(layer_count);
    let mut text_case = PropBucket::new(layer_count);
    let mut border_width = PropBucket::new(layer_count);
    let mut border_color = PropBucket::new(layer_count);
    // UI79 -- per-edge borders. SwiftUI's `.border` strokes all four
    // edges and has no per-edge form, so each authored edge is DRAWN as
    // an aligned overlay. Indexed [top, right, bottom, left], CSS order.
    let mut edge_width: Vec<PropBucket> = (0..4).map(|_| PropBucket::new(layer_count)).collect();
    let mut edge_color: Vec<PropBucket> = (0..4).map(|_| PropBucket::new(layer_count)).collect();
    let mut border_radius = PropBucket::new(layer_count);
    let mut max_width = PropBucket::new(layer_count);
    let mut min_height = PropBucket::new(layer_count);
    // `100vh`/`100%` is not a number, so it cannot share a PropBucket with
    // the point values (#14837).
    let mut min_height_fills = false;
    let mut elevation = PropBucket::new(layer_count);
    let mut rotation = PropBucket::new(layer_count);
    let mut opacity = PropBucket::new(layer_count);

    // `text-align` is a static layout concern — we deliberately do NOT
    // layer it per state (a per-state alignment flip is never needed for
    // the table/spreadsheet cases this v1 targets, and it would force a
    // ternary into the `.frame(alignment:)` argument, which SwiftUI does
    // not accept there).  We therefore capture only the BASE value and
    // resolve it to a SwiftUI `Alignment` token (`.leading` / `.center`
    // / `.trailing`).  See [`text_align_swift`].
    let mut text_align: Option<&'static str> = None;

    // Helper closure: dispatch one StyleProp into the right bucket.
    // `layer_idx == None` means "base"; `Some(i)` means "state layer i".
    let mut absorb = |p: &StyleProp, layer_idx: Option<usize>| {
        let set = |bucket: &mut PropBucket, v: String| match layer_idx {
            None => bucket.base = Some(v),
            Some(i) => bucket.set_state(i, v),
        };
        match p.name.as_str() {
            "width" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut width, v);
                }
            }
            "height" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut height, v);
                }
            }
            // The shorthand seeds every edge. Authored order is preserved,
            // so `padding-top: 12; padding: 8` gives 8 on every edge and
            // `padding: 8; padding-top: 12` gives 12 on top -- both matching
            // CSS, without a precedence table.
            "padding" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut padding_top, v.clone());
                    set(&mut padding_bottom, v.clone());
                    set(&mut padding_leading, v.clone());
                    set(&mut padding_trailing, v);
                }
            }
            "padding-top" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut padding_top, v);
                }
            }
            "padding-bottom" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut padding_bottom, v);
                }
            }
            // left/right lower to leading/trailing rather than to fixed
            // sides, so a right-to-left layout mirrors them the way every
            // other SwiftUI view does.
            "padding-left" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut padding_leading, v);
                }
            }
            "padding-right" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut padding_trailing, v);
                }
            }
            "max-width" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut max_width, v);
                }
            }
            // #14837. A floor, so `minHeight` rather than `height` -- it
            // composes with an authored height instead of replacing it.
            //
            // `100vh`/`100%` is the case that matters: three products author
            // it on their app shell to mean "fill the window". SwiftUI has no
            // viewport unit either, and its idiom for "take all the vertical
            // space offered" is `maxHeight: .infinity`.
            "min-height" if layer_idx.is_none() => {
                match p.value.trim().trim_matches('"') {
                    "100vh" | "100%" => min_height_fills = true,
                    other => {
                        if let Some(v) = px_or_none(other) {
                            // A zero floor constrains nothing.
                            if v.trim() != "0" {
                                set(&mut min_height, v);
                            }
                        }
                    }
                }
            }
            "border-radius" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut border_radius, v);
                }
            }
            "background" | "background-color" => {
                if let Some(c) = swiftui_color_value(&p.value) {
                    set(&mut background, c);
                }
            }
            "color" => {
                if let Some(c) = swiftui_color_value(&p.value) {
                    set(&mut foreground, c);
                }
            }
            "font-size" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut font_size, v);
                }
            }
            "font-family" => {
                // We only recognise `monospace`; other font families
                // need a Swift `Font` lookup by name which is a v2
                // feature (the CSS family list `'Menlo, monospace'`
                // doesn't map cleanly without a font-resolution pass).
                // Marker value is the literal `"true"`.
                if p.value.trim() == "monospace" {
                    set(&mut font_family_mono, "true".to_string());
                }
            }
            "font-weight" => {
                if let Some(w) = font_weight_swift(&p.value) {
                    set(&mut font_weight, w.to_string());
                }
            }
            // SwiftUI's `.tracking` is an absolute point distance while CSS
            // authors letter spacing relative to the current font with `em`.
            // TaskApp's tracked text parts all declare an explicit font size,
            // so resolve that relative value at emit time. A state-only value
            // or one without a usable font size stays an explicit drop.
            "letter-spacing" if layer_idx.is_none() => {
                if let Some(points) = tracking_points(base_props, &p.value) {
                    set(&mut letter_spacing, points);
                } else {
                    dropped.push(p.clone());
                }
            }
            "text-transform" => match p.value.trim().trim_matches('"') {
                "uppercase" => set(&mut text_case, ".uppercase".to_string()),
                "none" => set(&mut text_case, "nil".to_string()),
                _ => dropped.push(p.clone()),
            },
            "border-width" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut border_width, v);
                }
            }
            "border-color" => {
                if let Some(c) = swiftui_color_value(&p.value) {
                    set(&mut border_color, c);
                }
            }
            // UI79 -- `border-{edge}-{width,color}`. `-style` is left to
            // the drop reporter on purpose: only `solid` is drawn.
            name if per_edge_border(name).is_some() => {
                let (edge, which) = per_edge_border(name).unwrap();
                if which == "width" {
                    if let Some(v) = px_or_none(&p.value) {
                        set(&mut edge_width[edge], v);
                    }
                } else if let Some(c) = swiftui_color_value(&p.value) {
                    set(&mut edge_color[edge], c);
                }
            }
            "opacity" => {
                if let Some(v) = px_or_none(&p.value) {
                    set(&mut opacity, v);
                }
            }
            // Elevation is base-only on every native backend. A conditional
            // shadow would need separate parameter buckets and a no-shadow
            // sentinel that SwiftUI does not expose as a single modifier.
            "elevation" if layer_idx.is_none() => {
                if let Some(args) = swiftui_elevation_shadow(&p.value) {
                    set(&mut elevation, args.to_string());
                } else {
                    dropped.push(p.clone());
                }
            }
            "transform" => {
                if let Some(degrees) = swiftui_rotation_degrees(&p.value) {
                    set(&mut rotation, degrees);
                } else {
                    dropped.push(p.clone());
                }
            }
            "text-align"
                // Base-only by design (see the `text_align` binding's
                // doc comment).  A state layer that sets `text-align` is
                // intentionally ignored — only `layer_idx == None` wins.
                if layer_idx.is_none() => {
                    if let Some(a) = text_align_swift(&p.value) {
                        text_align = Some(a);
                    }
                }
            // border-style, border-collapse, outline, etc. Recorded rather
            // than silently skipped (#12022) so a stylesheet that asks for
            // something SwiftUI cannot express leaves a record instead of
            // quietly rendering differently from the web.
            //
            // `text-align` in a STATE layer is excluded: it is deliberately
            // base-only (see the guard above), not unsupported, and reporting
            // a documented decision as a loss would train readers to ignore
            // the list.
            other => {
                if !(other == "text-align" && layer_idx.is_some()) {
                    dropped.push(p.clone());
                }
            }
        }
    };

    for p in base_props {
        absorb(p, None);
    }
    for (i, layer) in state_layers.iter().enumerate() {
        for p in layer.props {
            absorb(p, Some(i));
        }
    }

    let mut out = String::new();

    // -----------------------------------------------------------------
    // MODIFIER ORDER (this ordering is load-bearing — see the bug fix in
    // PR feat/emit-swiftui-cell-fill-and-alignment).
    //
    // SwiftUI modifiers wrap the view left-to-right: each `.background`
    // / `.border` paints around the view *at its size at that point in
    // the chain*.  So content-styling and sizing MUST come BEFORE
    // paint, or the background/border draw around the text-sized box and
    // a later `.frame` just re-centers that small painted box inside a
    // bigger invisible frame.
    //
    // Correct order, top to bottom:
    //   1. .foregroundColor  ─┐ content styling — affects the text only,
    //   2. .font              │ independent of the box geometry, so it
    //   3. .fontWeight       ─┘ goes first.
    //   4. .padding           — insets the content.
    //   5. .frame(width:,height:,alignment:) — fixes the cell's box size
    //      and positions the (padded) content within it.
    //   6. .background        — fills the FRAME (now full cell size).
    //   7. .border            — strokes the FRAME edge.
    // -----------------------------------------------------------------

    // 1. .foregroundColor
    if !foreground.empty() {
        let expr = layer_value(&foreground, state_layers, "Color.primary");
        out.push_str(&format!("\n{pad}.foregroundColor({expr})"));
        push_swiftui_animation(
            &mut out,
            &pad,
            "color",
            &expr,
            base_transitions,
            state_layers,
        );
    }

    // 2. + 3. .font — combine size + monospaced family into one call
    // when either is present.  Standalone family lowers to
    // `.system(.body, design: ...)` because `.font(.system(size:))`
    // requires the size; we use `.body` as the implicit textstyle when
    // only the family is set.
    match (!font_size.empty(), !font_family_mono.empty()) {
        (true, true) => {
            let sz = layer_value(&font_size, state_layers, "0");
            out.push_str(&format!(
                "\n{pad}.font(.system(size: {sz}, design: .monospaced))"
            ));
            push_swiftui_animation(
                &mut out,
                &pad,
                "font-size",
                &sz,
                base_transitions,
                state_layers,
            );
        }
        (true, false) => {
            let sz = layer_value(&font_size, state_layers, "0");
            out.push_str(&format!("\n{pad}.font(.system(size: {sz}))"));
            push_swiftui_animation(
                &mut out,
                &pad,
                "font-size",
                &sz,
                base_transitions,
                state_layers,
            );
        }
        (false, true) => out.push_str(&format!(
            "\n{pad}.font(.system(.body, design: .monospaced))"
        )),
        (false, false) => {}
    }

    if !font_family_mono.empty() {
        out.push_str(&format!("\n{pad}.environment(\\._mosaicFontDesign, .monospaced)"));
    }

    // 3. .fontWeight
    if !font_weight.empty() {
        let expr = layer_value(&font_weight, state_layers, ".regular");
        out.push_str(&format!("\n{pad}.fontWeight({expr})"));
    }

    if !letter_spacing.empty() {
        let expr = layer_value(&letter_spacing, state_layers, "0");
        out.push_str(&format!("\n{pad}.tracking({expr})"));
    }

    if !text_case.empty() {
        let expr = layer_value(&text_case, state_layers, "nil");
        out.push_str(&format!("\n{pad}.textCase({expr})"));
    }

    // 4. .padding — insets the content before the frame sizes it.
    //
    // Uniform padding collapses to `.padding(n)`, which is both the idiomatic
    // SwiftUI form and byte-identical to what this emitter produced before
    // directional padding was supported. Only a genuinely asymmetric part
    // pays for the per-edge form.
    let padding_edges = [
        (".top", &padding_top),
        (".bottom", &padding_bottom),
        (".leading", &padding_leading),
        (".trailing", &padding_trailing),
    ];
    let uniform = padding_edges
        .iter()
        .all(|(_, bucket)| bucket.same_values_as(&padding_top));
    if uniform {
        if !padding_top.empty() {
            let expr = layer_value(&padding_top, state_layers, "0");
            out.push_str(&format!("\n{pad}.padding({expr})"));
            push_swiftui_animation(
                &mut out,
                &pad,
                "padding",
                &expr,
                base_transitions,
                state_layers,
            );
        }
    } else {
        for (edge, bucket) in padding_edges {
            if bucket.empty() {
                continue;
            }
            let expr = layer_value(bucket, state_layers, "0");
            out.push_str(&format!("\n{pad}.padding({edge}, {expr})"));
            push_swiftui_animation(
                &mut out,
                &pad,
                "padding",
                &expr,
                base_transitions,
                state_layers,
            );
        }
    }

    // 5. .frame(width:, height:, alignment:) — the cell's box.
    //
    // An `injected_width` (the threaded column-width Swift expression,
    // e.g. `columnWidths[Int(c)]`) takes precedence over any `width`
    // from the part's own props and FORCES the frame to emit.  The
    // alignment argument (resolved from base `text-align`) is appended
    // when present.  Three width sources, in precedence order:
    //   a. injected width        → always wins.
    //   b. part `width` prop      → used when no injected width.
    //   c. (none)                 → frame may still emit for height
    //      and/or alignment only.
    let align_arg = text_align.map(|a| format!(", alignment: {a}"));
    let frame_width: Option<String> = if let Some(iw) = injected_width {
        Some(iw.to_string())
    } else if !width.empty() {
        Some(layer_value(&width, state_layers, "0"))
    } else {
        None
    };
    let frame_height: Option<String> = if !height.empty() {
        Some(layer_value(&height, state_layers, "0"))
    } else {
        None
    };
    let animated_width = frame_width.clone();
    let animated_height = frame_height.clone();
    match (frame_width, frame_height) {
        (Some(w), Some(h)) => {
            let a = align_arg.as_deref().unwrap_or("");
            out.push_str(&format!("\n{pad}.frame(width: {w}, height: {h}{a})"));
        }
        (Some(w), None) => {
            let a = align_arg.as_deref().unwrap_or("");
            out.push_str(&format!("\n{pad}.frame(width: {w}{a})"));
        }
        (None, Some(h)) => {
            let a = align_arg.as_deref().unwrap_or("");
            out.push_str(&format!("\n{pad}.frame(height: {h}{a})"));
        }
        (None, None) => {
            // No explicit size, but an alignment was requested.  Stretch
            // to the available width so the content can actually shift to
            // the requested edge — without a width, `.frame(alignment:)`
            // alone has nothing to align within.  `.infinity` is the v1
            // cut: it claims all available horizontal space, which is the
            // right behaviour for a cell/label but may over-expand a
            // free-floating element.  A future cut could gate this on a
            // container hint.
            if let Some(a) = text_align {
                out.push_str(&format!(
                    "\n{pad}.frame(maxWidth: .infinity, alignment: {a})"
                ));
            }
        }
    }
    // A ceiling, applied as its own `.frame` after the sizing one. Chaining is
    // how SwiftUI composes these: the second frame constrains the first, and
    // an explicit ceiling correctly overrides the `.infinity` stretch the
    // alignment path emits when there is no width.
    if !max_width.empty() {
        let expr = layer_value(&max_width, state_layers, "0");
        out.push_str(&format!("\n{pad}.frame(maxWidth: {expr})"));
        push_swiftui_animation(
            &mut out,
            &pad,
            "max-width",
            &expr,
            base_transitions,
            state_layers,
        );
    }
    // The `min-height` floor, on its own frame beside the `max-width`
    // ceiling and for the same reason: chaining is how SwiftUI composes
    // these (#14837).
    if min_height_fills {
        out.push_str(&format!("\n{pad}.frame(maxHeight: .infinity)"));
    } else if !min_height.empty() {
        let expr = layer_value(&min_height, state_layers, "0");
        out.push_str(&format!("\n{pad}.frame(minHeight: {expr})"));
        push_swiftui_animation(
            &mut out,
            &pad,
            "min-height",
            &expr,
            base_transitions,
            state_layers,
        );
    }
    if let Some(value) = animated_width {
        push_swiftui_animation(
            &mut out,
            &pad,
            "width",
            &value,
            base_transitions,
            state_layers,
        );
    }
    if let Some(value) = animated_height {
        push_swiftui_animation(
            &mut out,
            &pad,
            "height",
            &value,
            base_transitions,
            state_layers,
        );
    }

    // 6. .background — fills the frame (now full cell size).  A state
    // that overrides background where there's NO base value gets
    // `Color.clear` in the "no value" branch — matches the SwiftUI
    // default for an unstyled view.
    if !background.empty() {
        let expr = layer_value(&background, state_layers, "Color.clear");
        out.push_str(&format!("\n{pad}.background({expr})"));
        push_swiftui_animation(
            &mut out,
            &pad,
            "background",
            &expr,
            base_transitions,
            state_layers,
        );
        push_swiftui_animation(
            &mut out,
            &pad,
            "background-color",
            &expr,
            base_transitions,
            state_layers,
        );
    }

    // 7. .border — strokes the frame edge.  Needs at least the width.
    // If color is unset, default to `Color.gray` so the modifier emits a
    // visible (and predictable) stroke rather than nothing.  Each
    // argument is layered independently.
    // 6b. .cornerRadius — clips the background before the edge is stroked.
    //
    // Ordering matters and is why this sits between background and border: a
    // radius applied before the background would round an unfilled view and
    // leave square fill, and one applied after the border would clip the
    // stroke rather than curve it.
    let radius_expr = (!border_radius.empty())
        .then(|| layer_value(&border_radius, state_layers, "0"));
    if let Some(expr) = &radius_expr {
        out.push_str(&format!("\n{pad}.cornerRadius({expr})"));
        push_swiftui_animation(
            &mut out,
            &pad,
            "border-radius",
            expr,
            base_transitions,
            state_layers,
        );
    }

    // UI79 -- per-edge borders, drawn as aligned overlays.
    //
    // SwiftUI's `.border` strokes all four sides, so a single edge has to
    // be drawn: a `Rectangle` constrained on one axis and pinned to that
    // side by the overlay's alignment. The overlay sits on the view's own
    // bounds, which is the border box -- outside padding, like CSS.
    //
    // `.leading`/`.trailing` are SwiftUI's only horizontal alignments and
    // they FLIP under right-to-left layout, whereas CSS `border-left` is
    // physically left. UI79 puts RTL out of scope, so this is recorded as
    // a known divergence rather than worked around.
    for (idx, (align, axis)) in [
        (".top", "height"),
        (".trailing", "width"),
        (".bottom", "height"),
        (".leading", "width"),
    ]
    .iter()
    .enumerate()
    {
        if edge_width[idx].empty() {
            continue;
        }
        let w = layer_value(&edge_width[idx], state_layers, "0");
        let c = if edge_color[idx].empty() {
            if border_color.empty() {
                "Color.gray".to_string()
            } else {
                layer_value(&border_color, state_layers, "Color.gray")
            }
        } else {
            layer_value(&edge_color[idx], state_layers, "Color.gray")
        };
        out.push_str(&format!(
            "\n{pad}.overlay(alignment: {align}) {{ Rectangle().fill({c}).frame({axis}: {w}) }}"
        ));
    }

    if !border_width.empty() {
        let w_expr = layer_value(&border_width, state_layers, "0");
        let c_expr = if border_color.empty() {
            "Color.gray".to_string()
        } else {
            layer_value(&border_color, state_layers, "Color.gray")
        };
        // `.border` always strokes a rectangle, so a rounded part needs the
        // stroke drawn as an overlaid RoundedRectangle instead -- otherwise
        // the corners are round and the outline is square.
        match &radius_expr {
            Some(r) => out.push_str(&format!(
                "\n{pad}.overlay(RoundedRectangle(cornerRadius: {r}).stroke({c_expr}, lineWidth: {w_expr}))"
            )),
            None => out.push_str(&format!("\n{pad}.border({c_expr}, width: {w_expr})")),
        }
        push_swiftui_animation(
            &mut out,
            &pad,
            "border-color",
            &c_expr,
            base_transitions,
            state_layers,
        );
        push_swiftui_animation(
            &mut out,
            &pad,
            "border-width",
            &w_expr,
            base_transitions,
            state_layers,
        );
    }

    // Rotate the complete painted surface, rather than rotating only its
    // contents before the frame/background exists. Shadows then follow the
    // rotated silhouette; SwiftUI preserves the original layout footprint.
    if !rotation.empty() {
        let degrees = layer_value(&rotation, state_layers, "0");
        out.push_str(&format!("\n{pad}.rotationEffect(.degrees({degrees}))"));
        push_swiftui_animation(
            &mut out, &pad, "transform", &degrees, base_transitions, state_layers,
        );
    }

    // 8. .shadow — elevation belongs outside the painted surface so it
    // follows the final rounded/background/border silhouette.
    if !elevation.empty() {
        let args = layer_value(
            &elevation,
            state_layers,
            "color: Color.clear, radius: 0, x: 0, y: 0",
        );
        out.push_str(&format!("\n{pad}.shadow({args})"));
    }

    // 9. .opacity — compositing applies to the fully styled part.
    if !opacity.empty() {
        let expr = layer_value(&opacity, state_layers, "1");
        out.push_str(&format!("\n{pad}.opacity({expr})"));
        push_swiftui_animation(
            &mut out,
            &pad,
            "opacity",
            &expr,
            base_transitions,
            state_layers,
        );
    }

    (out, dropped)
}

/// One mosstyle property, on one part, that SwiftUI lowering could not express
/// at all — no modifier, no side channel, nothing. Public so
/// `mosaic-package-artifact-builder`'s degradation analyzer (issue #12022) can
/// surface these in `mosaic-degradations.json` instead of them vanishing
/// silently. Mirrors `mosaic_emit_xaml::pipeline::DroppedStyleProperty`, which
/// was the first backend to report them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedStyleProperty {
    pub part: String,
    pub name: String,
    pub value: String,
    pub reason: String,
}

/// Every property, across every part of `style`, that SwiftUI lowering drops.
///
/// Derived by running the real lowering over each part's base props and
/// collecting what its `match` did not handle — not by diffing against a list
/// of supported names, which would go stale silently the moment a property
/// stopped being lowered.
///
/// Most state-layer properties retain the historical base-only report.
/// Transform values need their own state audit: a supported base rotation
/// does not imply a state rotation has a supported unit or function.
///
/// `layout` is needed because not every property is lowered by a modifier.
/// `gap` is lowered at view-CONSTRUCTION time — `HStack(spacing:)` — which the
/// modifier chain cannot see, so scanning the chain alone reports every `gap`
/// as dropped whether or not the container applied it. Measured on Engram:
/// 22 of the 40 reported SwiftUI style drops were `gap`, and `$style.app-shell`
/// was reported to drop `gap: 18` while the emitted Swift opened
/// `VStack(spacing: 18)` on that very part.
///
/// A false drop is not a harmless extra line. It is carried in the
/// `ALLOWED_STYLE_DROPS` allowlist, where it reads as a standing licence for a
/// gap that genuinely stops being applied — the report is the evidence the
/// release gate consults, so a report that overstates is one that cannot be
/// acted on.
pub fn dropped_style_properties(
    style: &StyleDef,
    layout: &LayoutNode,
) -> Vec<DroppedStyleProperty> {
    let part_styles = build_part_style_map(style);
    let consumed_gap = constructor_consuming_parts(layout, &part_styles, "gap");
    let consumed_align = constructor_consuming_parts(layout, &part_styles, "align");
    let mut out = Vec::new();
    for part in &style.parts {
        // Scan what the EMITTER sees, not the raw authored props. The
        // emitter desugars the `border` shorthand in `build_part_style_map`;
        // scanning `part.base` here would keep reporting a shorthand that now
        // renders -- a permanent false positive, and precisely the drift this
        // reporter exists to catch. Emitter and report must read ONE value.
        let mut base = part.base.clone();
        expand_border_shorthand(&mut base);
        let (_, drops) = swiftui_modifier_chain_with_drops(&base, &[], &[], 0, None);
        for drop in drops {
            if lowered_solid_per_edge_style(&base, &drop.name, &drop.value) {
                continue;
            }
            if (drop.name == "gap" && consumed_gap.contains(part.name.as_str()))
                || (drop.name == "align" && consumed_align.contains(part.name.as_str()))
            {
                continue;
            }
            // Web-facing CSS shadows and the portable elevation token are
            // authored together. A supported elevation tier now emits the
            // equivalent native depth, so only a non-inset companion is
            // consumed. Standalone and inset shadows stay honest debt.
            if drop.name == "box-shadow"
                && !drop.value.to_ascii_lowercase().contains("inset")
                && base.iter().any(|prop| {
                    prop.name == "elevation" && swiftui_elevation_shadow(&prop.value).is_some()
                })
            {
                continue;
            }
            out.push(DroppedStyleProperty {
                part: part.name.clone(),
                reason: swiftui_drop_reason(&drop.name).to_string(),
                name: drop.name,
                value: drop.value,
            });
        }
        // State names cannot prove value support. Reuse the exact rotation
        // parser rather than exempting a state because its base lowered.
        for state in &part.states {
            for prop in &state.props {
                if prop.name == "transform" && swiftui_rotation_degrees(&prop.value).is_none() {
                    out.push(DroppedStyleProperty {
                        part: part.name.clone(),
                        name: prop.name.clone(),
                        value: prop.value.clone(),
                        reason: format!("state {}: {}", state.state, swiftui_drop_reason(&prop.name)),
                    });
                }
            }
        }
    }
    out
}

/// The parts whose construction-time `property` every container occurrence applies.
///
/// Mirrors the tag-to-view mapping in [`emit_view_tree`] rather than
/// restating it loosely, because the answer is per-tag and the wrong answer is
/// silent in both directions: too wide and a real drop goes unreported, too
/// narrow and the report keeps the false positive it exists to remove.
///
/// - `Column` opens a `VStack` and `Row` an `HStack`, and both consult the same
///   constructor helpers as emission. These are the parts whose `gap` or
///   cross-axis `align` lands.
/// - `Box` (`Group`), `Stack` (`ZStack`) and `HostScroll` (`ScrollView`) do
///   not. `container_spacing` refuses them by name, and deliberately: a
///   `ZStack` overlays along the depth axis and a `ScrollView` delegates layout
///   to its content, so a gap there is meaningless rather than unsupported.
///   Those drops stay reported.
/// - A `Row` INSIDE a `HostTable` is the exception that makes the table walk
///   necessary. It lowers through `container_table_row` to
///   `HStack(spacing: 0)`, pinning the gap to zero to match
///   `border-collapse: collapse`, so its authored `gap` really is discarded.
///
/// [`container_spacing`] and [`container_alignment`] decide the last question
/// rather than this function re-deriving it, so a value either rejects is still
/// a real drop.
///
/// EVERY occurrence has to consume it, not merely one. A part name can appear
/// on more than one node — package resolution substitutes a `pkg::` reference
/// with the resolved sub-tree, so a composed layout can carry a part from an
/// inlined package beside a same-named part on a different tag. If one of them
/// is a `Column` and the other a `Box`, the gap IS lost on the `Box`, and
/// suppressing the report because some other node applied it hides a real loss.
///
/// This is the `all` the Compose reporter uses for the same reason — its
/// `container_argument_covers` ends `on.iter().all(|c| carried_by(c))`, and its
/// comment makes the same argument about a part shared between a `Row` and a
/// `Text`. The first version of this function used `any`, which was the
/// too-wide direction the doc above warns about; no current layout triggers it,
/// which is exactly why it would have gone unnoticed.
fn constructor_consuming_parts<'a>(
    root: &'a LayoutNode,
    part_styles: &PartStyleMap,
    property: &str,
) -> HashSet<&'a str> {
    fn walk<'a>(
        node: &'a LayoutNode,
        in_table: bool,
        part_styles: &PartStyleMap,
        property: &str,
        // Per part: does every occurrence seen so far apply the property? One
        // that does not sets this false, and nothing sets it back.
        out: &mut HashMap<&'a str, bool>,
    ) {
        // `HostTable` opens the context and it applies to the whole subtree,
        // the way `table_ctx` is threaded through `emit_children`. Stated as
        // the tag rather than read from a `TableContext`, because the tag is
        // where that context originates -- `extract_table_context` is only ever
        // called on a `HostTable` node.
        let in_table = in_table || node.tag == "HostTable";
        let view = match node.tag.as_str() {
            "Column" => Some("VStack"),
            // Drag wrappers construct their bodies through container(VStack)
            // too. Classify spacing only here: alignment is separate debt.
            "HostDraggable" | "HostDropTarget" if property == "gap" => Some("VStack"),
            "Row" if !in_table => Some("HStack"),
            _ => None,
        };
        if let Some(part) = node.part_name.as_deref() {
            let consumes = view.is_some_and(|view| match property {
                "gap" => container_spacing(view, node, part_styles).is_some(),
                "align" => container_alignment(view, node, part_styles).is_some(),
                _ => false,
            });
            let entry = out.entry(part).or_insert(true);
            *entry &= consumes;
        }
        for child in &node.children {
            walk(child, in_table, part_styles, property, out);
        }
    }

    let mut seen = HashMap::new();
    walk(root, false, part_styles, property, &mut seen);
    seen.into_iter()
        .filter(|(_, every)| *every)
        .map(|(part, _)| part)
        .collect()
}

/// Why a property has no SwiftUI lowering, in terms a reader can act on.
///
/// Generic text would make the report unreadable at scale, and several of
/// these are genuinely different problems: some need a different view shape
/// rather than a modifier, and some have no SwiftUI concept at all.
fn swiftui_drop_reason(name: &str) -> &'static str {
    match name {
        "flex-direction" | "display" | "flex-wrap" | "justify-content" | "align-items"
        | "align" => {
            "SwiftUI expresses layout through the view shape (HStack/VStack/Spacer), not through \
             modifiers, so this cannot be applied to an already-built view"
        }
        "flex-grow" | "flex-shrink" | "flex" => {
            "no modifier equivalent; SwiftUI distributes space with Spacer and layoutPriority, \
             chosen at view-construction time"
        }
        "position" | "top" | "left" => {
            "absolute positioning has no modifier form; SwiftUI uses .offset/.position with a \
             coordinate space"
        }
        "box-shadow" => "no direct equivalent; SwiftUI uses .shadow with separate arguments",
        "elevation" => {
            "only the supported Mosaic elevation tokens `raised` and `overlay` lower to SwiftUI shadows"
        }
        "border-style" => "SwiftUI .border draws a solid stroke only",
        "border-collapse" | "text-overflow" | "white-space" | "overflow" | "cursor" => {
            "no SwiftUI concept"
        }
        "letter-spacing" => "needs .tracking, which is not wired in this lowering",
        "text-transform" => "needs a text transformation at content level, not a modifier",
        _ => "not lowered by the SwiftUI style emitter",
    }
}

/// Per-property "bucket" — collects the base value and per-state
/// overrides for one logical mosstyle property.
///
/// Used internally by [`swiftui_modifier_chain`] to layer state
/// overrides on top of the base value.  `state_values` is parallel to
/// the input `state_layers` slice: index `i` of `state_values` holds
/// the lowered Swift value (or `None`) for `state_layers[i]`.
///
/// `any_state_set` is a quick predicate: "does at least one state in
/// this chain override this property?"  When it's false, the chain is
/// just the base — no ternary, no parens.
struct PropBucket {
    base: Option<String>,
    state_values: Vec<Option<String>>,
    any_state_set: bool,
}

impl PropBucket {
    fn new(layer_count: usize) -> Self {
        Self {
            base: None,
            state_values: vec![None; layer_count],
            any_state_set: false,
        }
    }
    fn set_state(&mut self, idx: usize, v: String) {
        self.state_values[idx] = Some(v);
        self.any_state_set = true;
    }
    /// True if no base AND no state has this property — caller should
    /// emit no modifier line at all.
    fn empty(&self) -> bool {
        self.base.is_none() && !self.any_state_set
    }
    /// Whether two buckets resolve to the same value in every layer.
    ///
    /// Used to collapse four equal padding edges back to one `.padding(n)`.
    /// Comparing the resolved values rather than `any_state_set` matters: a
    /// bucket set only via the `padding` shorthand and one set again to the
    /// same number by `padding-top` are equivalent, and should not force the
    /// per-edge form.
    fn same_values_as(&self, other: &PropBucket) -> bool {
        self.base == other.base && self.state_values == other.state_values
    }
}

/// Fold a [`PropBucket`] into a Swift expression string.
///
/// * Base-only → returns the raw base value.
/// * State-only or state+base → returns a nested ternary, with the
///   LAST state layer as the OUTERMOST condition.  Shape:
///   `((condN) ? valN : ((condN-1) ? valN-1 : ... : base_or_default))`.
///
/// `default_when_unset` is the fallback used when there's no base
/// value AND a state-override fires — typically `Color.clear` for
/// background, `Color.primary` for foreground, `"0"` for numerics.
///
/// When a layer doesn't override this property, its branch collapses
/// into the next layer down (or the base) — no `cond ? base : base`
/// noise.
fn layer_value(
    bucket: &PropBucket,
    state_layers: &[StateLayer],
    default_when_unset: &str,
) -> String {
    let mut inner = bucket
        .base
        .clone()
        .unwrap_or_else(|| default_when_unset.to_string());
    // Iterate from FIRST to LAST so the last layer ends up wrapping
    // all the earlier ones — that's how it becomes the outermost
    // (highest-precedence) condition.
    for (i, layer) in state_layers.iter().enumerate() {
        let v = bucket.state_values[i]
            .clone()
            .unwrap_or_else(|| inner.clone());
        if v == inner {
            continue;
        }
        inner = format!("(({}) ? {} : {})", layer.cond_expr, v, inner);
    }
    inner
}

/// Compile a three-file Mosaic pipeline triple to a SwiftUI source file.
///
/// The `style` argument's `part` blocks are inlined as SwiftUI view-
/// modifier chains attached to layout nodes whose `part_name` matches.
/// See [`swiftui_modifier_chain`] for the property→modifier table.
/// Slot-owned enum states and built-in states are folded into the chain as
/// nested ternaries. See [`collect_state_layers_for_emission`] for precedence.
///
/// # Errors
///
/// Returns [`PipelineEmitError`] when the three IRs disagree on the
/// component name, a slot or emit name fails the safe-identifier check, or a
/// layout node uses a primitive the SwiftUI backend does not yet support.
pub fn from_pipeline(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    emit_component(interface, layout, style, None)
}

/// The Swift type of a layout variant's root view (UI48 §7.2, ENV2): the
/// component, the variant in PascalCase, then `View` — `EngramApp` with
/// `touch` is `EngramAppTouchView`, `split-pane` is `SplitPane`. `None` for a
/// variant name that is not letters, digits and `-`.
pub fn variant_view_type(component: &str, variant: &str) -> Option<String> {
    let valid = !variant.is_empty()
        && variant
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
        && variant.split('-').all(|part| !part.is_empty());
    if !valid {
        return None;
    }
    let pascal: String = variant
        .split('-')
        .map(|part| {
            let mut characters = part.chars();
            let first = characters.next().expect("parts are non-empty");
            first.to_ascii_uppercase().to_string() + characters.as_str()
        })
        .collect();
    Some(format!("{component}{pascal}View"))
}

/// Emit one layout **variant** so it can share an app with the default
/// (UI48 §7.2, ENV2): the same view code under [`variant_view_type`], and no
/// `{Component}Event` enum or extension — the interface is the same for every
/// variant and the default layout's file declares it once. File-private
/// helpers repeat, which Swift allows.
pub fn from_pipeline_variant(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    variant: &str,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    emit_component(interface, layout, style, Some(variant))
}

fn emit_component(
    interface: &MosmodelComponent,
    layout: &LayoutDef,
    style: &StyleDef,
    variant: Option<&str>,
) -> Result<PipelineEmitResult, PipelineEmitError> {
    // 1. Sanity check: the three IRs must agree on the component name. The
    //    style IR's name is not yet enforced (matches React backend behaviour).
    //    This comes before every other check (UI23 rule L2).
    if interface.component != layout.component_name {
        let (mosmodel, moslayout) =
            moslayout_compiler::echo_mismatched_names(&interface.component, &layout.component_name);
        return Err(PipelineEmitError::ComponentNameMismatch {
            mosmodel,
            moslayout,
        });
    }
    validate_typography(&layout.root)?;

    // Build the part-style map ONCE per emission and thread it through
    // the view-tree walker.  Empty when the `.msl` declares no parts,
    // which is the no-op path — every modifier-chain lookup returns
    // None and emission proceeds identically to a styleless pipeline.
    let mut part_styles = build_part_style_map(style);
    populate_slot_state_styles(&mut part_styles, style, &interface.slots);
    if layout_uses_automatic_hover(&layout.root, &part_styles)
        || layout_uses_automatic_focus(&layout.root, &part_styles)
        || layout_uses_automatic_press(&layout.root, &part_styles)
    {
        part_styles.insert(
            CONCRETE_MODIFIER_HELPERS_KEY.to_string(),
            PartStyleEntry {
                props: vec![],
                transitions: vec![],
            },
        );
    }

    let name = &interface.component;
    let mut out = String::new();

    // 2. File header. `import SwiftUI` is always required because every
    //    primitive lowering names a SwiftUI type — there is no equivalent
    //    of React's "do I need to import React?" tree-shake check here.
    writeln!(
        out,
        "// Auto-generated by mosaic-emit-swiftui. Do not edit."
    )
    .unwrap();
    writeln!(out, "import SwiftUI").unwrap();
    out.push_str(TYPOGRAPHY_HELPER_SWIFT);
    if layout_contains_tag(&layout.root, "HostDraggable")
        || layout_contains_tag(&layout.root, "HostDropTarget")
    {
        writeln!(out, "import Foundation").unwrap();
        writeln!(out, "import UniformTypeIdentifiers").unwrap();
        writeln!(out, "#if os(macOS)").unwrap();
        writeln!(out, "import AppKit").unwrap();
        writeln!(out, "#elseif os(iOS)").unwrap();
        writeln!(out, "import UIKit").unwrap();
        writeln!(out, "#endif").unwrap();
    }
    writeln!(out).unwrap();

    if layout_uses_automatic_hover(&layout.root, &part_styles) {
        out.push_str(HOVER_STATE_HELPER_SWIFT);
        writeln!(out).unwrap();
    }
    if layout_uses_automatic_focus(&layout.root, &part_styles) {
        out.push_str(FOCUS_STATE_HELPER_SWIFT);
        writeln!(out).unwrap();
    }
    if layout_uses_automatic_press(&layout.root, &part_styles) {
        out.push_str(PRESS_STATE_HELPER_SWIFT);
        writeln!(out).unwrap();
    }
    if layout_contains_tag(&layout.root, "HostSlider") {
        out.push_str(SLIDER_HELPER_SWIFT);
        writeln!(out).unwrap();
    }
    if layout_has_multiline_commit(&layout.root) {
        out.push_str(COMMIT_CHORD_HELPER_SWIFT);
        writeln!(out).unwrap();
    }
    if layout_contains_native_table(&layout.root) {
        out.push_str(TABLE_ROW_HELPER_SWIFT);
        writeln!(out).unwrap();
    }
    if layout_contains_tag(&layout.root, "HostDraggable")
        || layout_contains_tag(&layout.root, "HostDropTarget")
    {
        out.push_str(&emit_drag_helpers(name));
        writeln!(out).unwrap();
    }

    // 3. Event enum (analog of UI24 §3.1 event union). A variant uses the
    //    default layout's, so an app can hold both (UI48 ENV2).
    let view_type = match variant {
        None => {
            out.push_str(&emit_event_union(name, &interface.emits)?);
            writeln!(out).unwrap();
            format!("{name}View")
        }
        Some(variant) => variant_view_type(name, variant)
            .ok_or_else(|| PipelineEmitError::UnsafeVariantName(variant.to_string()))?,
    };

    // 4. View struct: properties + body computed property.
    out.push_str(&emit_view_struct(
        name,
        &view_type,
        &interface.slots,
        &interface.emits,
        &layout.root,
        &part_styles,
    )?);

    Ok(PipelineEmitResult {
        output: out,
        component_name: name.clone(),
    })
}

// =====================================================================
// Section emitters
// =====================================================================

/// Emit UI35's component-local SwiftUI drag/drop runtime.
///
/// SwiftUI's native `onDrag` / `onDrop` APIs own pointer and touch transfer.
/// A small registry supplies the equivalent Space/Enter, arrow-key, and
/// Escape workflow without moving domain state in the view. The native and
/// keyboard paths converge on the target state's `accept` method, which is
/// the only place an authored `onDrop` proposal is emitted.
fn emit_drag_helpers(_component: &str) -> String {
    r#"private struct __COMPONENT__MosaicDragData: Equatable {
    let scopeID: UUID
    let key: String
    let kind: String
    let label: String

    func encode() -> String {
        let fields = [scopeID.uuidString, key, kind, label].map {
            Data($0.utf8).base64EncodedString()
        }
        return "mosaic-drag-v1." + fields.joined(separator: ".")
    }
}

private final class __COMPONENT__MosaicDropTargetState {
    private unowned let scope: __COMPONENT__MosaicDragScope
    var targetKey: String
    var acceptsKinds: [String]?
    var disabled: Bool
    var height: CGFloat = 0
    var position = "into"
    var onDragEnter: ((__COMPONENT__MosaicDragData) -> Void)?
    var onDragLeave: ((__COMPONENT__MosaicDragData) -> Void)?
    var onDropHover: ((__COMPONENT__MosaicDragData, String) -> Void)?
    var onDrop: ((__COMPONENT__MosaicDragData, String) -> Void)?

    init(
        scope: __COMPONENT__MosaicDragScope,
        targetKey: String,
        acceptsKinds: [String]?,
        disabled: Bool,
        onDragEnter: ((__COMPONENT__MosaicDragData) -> Void)?,
        onDragLeave: ((__COMPONENT__MosaicDragData) -> Void)?,
        onDropHover: ((__COMPONENT__MosaicDragData, String) -> Void)?,
        onDrop: ((__COMPONENT__MosaicDragData, String) -> Void)?
    ) {
        self.scope = scope
        self.targetKey = targetKey
        self.acceptsKinds = acceptsKinds
        self.disabled = disabled
        self.onDragEnter = onDragEnter
        self.onDragLeave = onDragLeave
        self.onDropHover = onDropHover
        self.onDrop = onDrop
    }

    func update(
        targetKey: String,
        acceptsKinds: [String]?,
        disabled: Bool,
        onDragEnter: ((__COMPONENT__MosaicDragData) -> Void)?,
        onDragLeave: ((__COMPONENT__MosaicDragData) -> Void)?,
        onDropHover: ((__COMPONENT__MosaicDragData, String) -> Void)?,
        onDrop: ((__COMPONENT__MosaicDragData, String) -> Void)?
    ) {
        self.targetKey = targetKey
        self.acceptsKinds = acceptsKinds
        self.disabled = disabled
        self.onDragEnter = onDragEnter
        self.onDragLeave = onDragLeave
        self.onDropHover = onDropHover
        self.onDrop = onDrop
    }

    func accepts(_ data: __COMPONENT__MosaicDragData) -> Bool {
        data.scopeID == scope.id && !disabled && (acceptsKinds?.contains(data.kind) ?? true)
    }

    func enter(_ data: __COMPONENT__MosaicDragData) {
        if accepts(data) { onDragEnter?(data) }
    }

    func leave(_ data: __COMPONENT__MosaicDragData) {
        if data.scopeID == scope.id { onDragLeave?(data) }
    }

    func hover(_ data: __COMPONENT__MosaicDragData, at point: CGPoint?) {
        guard accepts(data) else { return }
        if height > 0, let point {
            let ratio = point.y / height
            position = ratio < (1.0 / 3.0) ? "before" : (ratio > (2.0 / 3.0) ? "after" : "into")
        } else {
            position = "into"
        }
        onDropHover?(data, position)
    }

    func accept(_ data: __COMPONENT__MosaicDragData, keyboard: Bool = false) -> Bool {
        guard accepts(data) else { return false }
        let acceptedPosition = keyboard ? "into" : position
        scope.markPointerAccepted(data)
        onDrop?(data, acceptedPosition)
        scope.announce("Dropped \(data.label) on \(targetKey).")
        return true
    }
}

private final class __COMPONENT__MosaicDragScope: ObservableObject {
    let id = UUID()
    @Published private(set) var announcement = "Drag and drop ready."
    private var targets: [__COMPONENT__MosaicDropTargetState] = []
    private var keyboardData: __COMPONENT__MosaicDragData?
    private weak var keyboardTarget: __COMPONENT__MosaicDropTargetState?
    private var keyboardEnd: ((Bool) -> Void)?
    private var pointerData: __COMPONENT__MosaicDragData?
    private var pointerEnd: ((Bool) -> Void)?
    private var acceptedPointer: __COMPONENT__MosaicDragData?

    func register(_ target: __COMPONENT__MosaicDropTargetState) {
        if !targets.contains(where: { $0 === target }) { targets.append(target) }
    }

    func unregister(_ target: __COMPONENT__MosaicDropTargetState) {
        targets.removeAll { $0 === target }
        if keyboardTarget === target { keyboardTarget = nil }
    }

    func announce(_ message: String) {
        announcement = message
#if os(macOS)
        NSAccessibility.post(
            element: NSApp as Any,
            notification: .announcementRequested,
            userInfo: [.announcement: message]
        )
#elseif os(iOS)
        UIAccessibility.post(notification: .announcement, argument: message)
#endif
    }

    func toggleKeyboard(
        _ data: __COMPONENT__MosaicDragData,
        onStart: (() -> Void)?,
        onEnd: ((Bool) -> Void)?
    ) {
        if keyboardData == nil {
            keyboardData = data
            keyboardTarget = nil
            keyboardEnd = onEnd
            onStart?()
            announce("Grabbed \(data.label). Use arrow keys to choose a target, then press Space or Enter to drop.")
        } else if !dropKeyboard() {
            _ = cancelKeyboard()
        }
    }

    func stepKeyboard(_ delta: Int) -> Bool {
        guard let data = keyboardData else { return false }
        let eligible = targets.filter { $0.accepts(data) }
        guard !eligible.isEmpty else {
            announce("No available drop targets.")
            return true
        }
        let previous = keyboardTarget
        let current = previous.flatMap { target in eligible.firstIndex(where: { $0 === target }) } ?? -1
        let nextIndex = (current + delta + eligible.count) % eligible.count
        let next = eligible[nextIndex]
        if previous !== next {
            previous?.leave(data)
            next.enter(data)
        }
        next.hover(data, at: nil)
        keyboardTarget = next
        announce("Move to \(next.targetKey), position \(nextIndex + 1) of \(eligible.count).")
        return true
    }

    private func dropKeyboard() -> Bool {
        guard let data = keyboardData, let target = keyboardTarget, target.accept(data, keyboard: true) else {
            return false
        }
        finishKeyboard(dropped: true)
        return true
    }

    func cancelKeyboard() -> Bool {
        guard let data = keyboardData else { return false }
        keyboardTarget?.leave(data)
        announce("Cancelled drag.")
        finishKeyboard(dropped: false)
        return true
    }

    private func finishKeyboard(dropped: Bool) {
        let callback = keyboardEnd
        keyboardData = nil
        keyboardTarget = nil
        keyboardEnd = nil
        callback?(dropped)
    }

    func beginPointer(
        _ data: __COMPONENT__MosaicDragData,
        onStart: (() -> Void)?,
        onEnd: ((Bool) -> Void)?
    ) {
        if let previous = pointerData { finishPointer(previous) }
        pointerData = data
        pointerEnd = onEnd
        acceptedPointer = nil
        onStart?()
        announce("Grabbed \(data.label).")
    }

    func activePointerData() -> __COMPONENT__MosaicDragData? { pointerData }

    func markPointerAccepted(_ data: __COMPONENT__MosaicDragData) {
        if pointerData == data { acceptedPointer = data }
    }

    func finishPointer(_ data: __COMPONENT__MosaicDragData) {
        guard pointerData == data else { return }
        let dropped = acceptedPointer == data
        let callback = pointerEnd
        pointerData = nil
        pointerEnd = nil
        acceptedPointer = nil
        if !dropped { announce("Cancelled drag.") }
        callback?(dropped)
    }
}

private struct __COMPONENT__MosaicDraggable<Content: View>: View {
    @ObservedObject var scope: __COMPONENT__MosaicDragScope
    let key: String
    let kind: String
    let label: String
    let disabled: Bool
    let onDragStart: (() -> Void)?
    let onDragEnd: ((Bool) -> Void)?
    let content: Content
    @Environment(\.layoutDirection) private var layoutDirection

    init(
        scope: __COMPONENT__MosaicDragScope,
        key: String,
        kind: String,
        label: String,
        disabled: Bool,
        onDragStart: (() -> Void)?,
        onDragEnd: ((Bool) -> Void)?,
        @ViewBuilder content: () -> Content
    ) {
        self.scope = scope
        self.key = key
        self.kind = kind
        self.label = label
        self.disabled = disabled
        self.onDragStart = onDragStart
        self.onDragEnd = onDragEnd
        self.content = content()
    }

    private var data: __COMPONENT__MosaicDragData {
        __COMPONENT__MosaicDragData(scopeID: scope.id, key: key, kind: kind, label: label)
    }

    private var button: some View {
        Button(action: {
            if !disabled { scope.toggleKeyboard(data, onStart: onDragStart, onEnd: onDragEnd) }
        }) {
            content
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .accessibilityLabel(Text("Draggable \(label)"))
        .accessibilityHint(Text("Press Space or Enter to grab, use arrow keys to choose a target, then press Space or Enter to drop."))
        .accessibilityValue(Text(scope.announcement))
        .accessibilityAction(named: Text("Previous drop target")) { _ = scope.stepKeyboard(-1) }
        .accessibilityAction(named: Text("Next drop target")) { _ = scope.stepKeyboard(1) }
        .accessibilityAction(named: Text("Cancel drag")) { _ = scope.cancelKeyboard() }
    }

    @ViewBuilder private var pointerBody: some View {
        if disabled {
            button
        } else {
            button
                .onDrag {
                    scope.beginPointer(data, onStart: onDragStart, onEnd: onDragEnd)
                    return NSItemProvider(object: data.encode() as NSString)
                }
                .simultaneousGesture(
                    DragGesture(minimumDistance: 8).onEnded { _ in
                        let finished = data
                        DispatchQueue.main.async { scope.finishPointer(finished) }
                    }
                )
        }
    }

    @ViewBuilder var body: some View {
#if os(macOS)
        pointerBody
            .onMoveCommand { direction in
                switch direction {
                case .down: _ = scope.stepKeyboard(1)
                case .up: _ = scope.stepKeyboard(-1)
                case .right: _ = scope.stepKeyboard(layoutDirection == .leftToRight ? 1 : -1)
                case .left: _ = scope.stepKeyboard(layoutDirection == .leftToRight ? -1 : 1)
                default: break
                }
            }
            .onExitCommand { _ = scope.cancelKeyboard() }
#else
        pointerBody
#endif
    }
}

private struct __COMPONENT__MosaicDropDelegate: DropDelegate {
    let state: __COMPONENT__MosaicDropTargetState
    let scope: __COMPONENT__MosaicDragScope

    func validateDrop(info: DropInfo) -> Bool {
        scope.activePointerData().map(state.accepts) ?? false
    }

    func dropEntered(info: DropInfo) {
        if let data = scope.activePointerData(), state.accepts(data) { state.enter(data) }
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        guard let data = scope.activePointerData(), state.accepts(data) else {
            return DropProposal(operation: .forbidden)
        }
        state.hover(data, at: info.location)
        return DropProposal(operation: .move)
    }

    func dropExited(info: DropInfo) {
        if let data = scope.activePointerData() { state.leave(data) }
    }

    func performDrop(info: DropInfo) -> Bool {
        guard let data = scope.activePointerData() else { return false }
        return state.accept(data)
    }
}

private struct __COMPONENT__MosaicDropTarget<Content: View>: View {
    @ObservedObject var scope: __COMPONENT__MosaicDragScope
    @State private var state: __COMPONENT__MosaicDropTargetState
    let targetKey: String
    let acceptsKinds: [String]?
    let disabled: Bool
    let onDragEnter: ((__COMPONENT__MosaicDragData) -> Void)?
    let onDragLeave: ((__COMPONENT__MosaicDragData) -> Void)?
    let onDropHover: ((__COMPONENT__MosaicDragData, String) -> Void)?
    let onDrop: ((__COMPONENT__MosaicDragData, String) -> Void)?
    let content: Content

    init(
        scope: __COMPONENT__MosaicDragScope,
        targetKey: String,
        acceptsKinds: [String]?,
        disabled: Bool,
        onDragEnter: ((__COMPONENT__MosaicDragData) -> Void)?,
        onDragLeave: ((__COMPONENT__MosaicDragData) -> Void)?,
        onDropHover: ((__COMPONENT__MosaicDragData, String) -> Void)?,
        onDrop: ((__COMPONENT__MosaicDragData, String) -> Void)?,
        @ViewBuilder content: () -> Content
    ) {
        self.scope = scope
        self.targetKey = targetKey
        self.acceptsKinds = acceptsKinds
        self.disabled = disabled
        self.onDragEnter = onDragEnter
        self.onDragLeave = onDragLeave
        self.onDropHover = onDropHover
        self.onDrop = onDrop
        _state = State(initialValue: __COMPONENT__MosaicDropTargetState(
            scope: scope,
            targetKey: targetKey,
            acceptsKinds: acceptsKinds,
            disabled: disabled,
            onDragEnter: onDragEnter,
            onDragLeave: onDragLeave,
            onDropHover: onDropHover,
            onDrop: onDrop
        ))
        self.content = content()
    }

    var body: some View {
        state.update(
            targetKey: targetKey,
            acceptsKinds: acceptsKinds,
            disabled: disabled,
            onDragEnter: onDragEnter,
            onDragLeave: onDragLeave,
            onDropHover: onDropHover,
            onDrop: onDrop
        )
        return content
            .background(
                GeometryReader { proxy in
                    Color.clear
                        .onAppear { state.height = proxy.size.height }
                        .onChange(of: proxy.size.height) { state.height = $0 }
                }
            )
            .onAppear { scope.register(state) }
            .onDisappear { scope.unregister(state) }
            .onDrop(
                of: [UTType.utf8PlainText],
                delegate: __COMPONENT__MosaicDropDelegate(state: state, scope: scope)
            )
            .accessibilityElement(children: .contain)
            .accessibilityLabel(Text("Drop target \(state.targetKey)"))
            .accessibilityValue(Text(scope.announcement))
    }
}
"#
    .replace("__COMPONENT__", "_")
}

/// Emit the Swift `enum` modelling the discriminated event-union.
///
/// Layout for a component with zero emits:
///
/// ```swift
/// enum ButtonEvent {}
/// ```
///
/// Layout for a component with one or more emits (UI24-style, Swift form):
///
/// ```swift
/// enum GridEvent {
///     case navigate(row: Int, col: Int)
///     case editCommit(value: String)
/// }
/// ```
///
/// ## Translation rules (mirrors React backend §5 conversion)
///
/// - The case name is the emit name with a leading `on` stripped and the
///   first character lowercased (`onNavigate` → `navigate`).
/// - Payload parameters become named associated values
///   (`row: Int, col: Int`). The label is the camelCased parameter name;
///   the type follows the [`emit_payload_to_swift`] table.
/// - Void emits emit a bare `case navigate` with no parens.
fn emit_event_union(component: &str, emits: &[EmitDecl]) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    if emits.is_empty() {
        // An empty Swift enum cannot have instances — exactly what `never`
        // expresses in TypeScript. Hosts importing `{Component}Event`
        // therefore get the same "no events can fire" signal.
        writeln!(out, "enum {component}Event {{}}").unwrap();
        out.push_str(&emit_event_wire_extension(component, emits)?);
        return Ok(out);
    }
    writeln!(out, "enum {component}Event {{").unwrap();
    for e in emits {
        let lowered = strip_on_prefix(&e.name);
        let case_name = to_camel_case_first_lower(&lowered);
        validate_emit_name(&case_name)?;
        if e.params.is_empty() {
            writeln!(out, "    case {case_name}").unwrap();
        } else {
            let mut payload = String::new();
            for (i, p) in e.params.iter().enumerate() {
                let label = to_camel_case_first_lower(&p.name);
                validate_slot_or_field_name(&label).map_err(PipelineEmitError::UnsafeSlotName)?;
                let ty = emit_payload_to_swift(&p.r#type);
                if i > 0 {
                    payload.push_str(", ");
                }
                payload.push_str(&format!("{label}: {ty}"));
            }
            writeln!(out, "    case {case_name}({payload})").unwrap();
        }
    }
    writeln!(out, "}}").unwrap();
    out.push_str(&emit_event_wire_extension(component, emits)?);
    Ok(out)
}

fn host_button_event_args(
    emit: &EmitDecl,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    if emit.params.is_empty() {
        return Ok(String::new());
    }
    if emit.params.len() == 1 {
        let param = &emit.params[0];
        let field = to_camel_case_first_lower(&param.name);
        validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
        let expr = host_button_payload_expr(&param.r#type, for_payload)
            .unwrap_or_else(|| "/* TODO: payload */ fatalError(\"TODO: payload\")".to_string());
        return Ok(format!("{field}: {expr}"));
    }

    emit.params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(format!(
                "{field}: /* TODO: payload */ fatalError(\"TODO: payload\")"
            ))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(", "))
}

fn host_button_payload_expr(
    t: &EmitPayloadType,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Option<String> {
    let scope = for_payload?;
    match t {
        EmitPayloadType::Text | EmitPayloadType::Color | EmitPayloadType::Component(_) => {
            Some(scope.item.to_string())
        }
        EmitPayloadType::Number => scope.index.map(str::to_string),
        EmitPayloadType::Bool => None,
    }
}

fn emit_event_wire_extension(
    component: &str,
    emits: &[EmitDecl],
) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    writeln!(out).unwrap();
    writeln!(out, "extension {component}Event {{").unwrap();
    writeln!(out, "    var mosaicName: String {{").unwrap();
    writeln!(out, "        switch self {{").unwrap();
    for emit in emits {
        let case_name = event_case_name(emit)?;
        let pattern = swift_event_case_pattern(&case_name, emit, false)?;
        let event_name = escape_swift_string(&emit.name);
        writeln!(out, "        case {pattern}: return \"{event_name}\"").unwrap();
    }
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "    var mosaicPayload: [String: Any] {{").unwrap();
    writeln!(out, "        switch self {{").unwrap();
    for emit in emits {
        let case_name = event_case_name(emit)?;
        let pattern = swift_event_case_pattern(&case_name, emit, true)?;
        let payload = swift_event_payload_dictionary(emit)?;
        writeln!(out, "        case {pattern}: return {payload}").unwrap();
    }
    writeln!(out, "        }}").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "    var mosaicEnvelope: [String: Any] {{").unwrap();
    writeln!(out, "        var envelope = mosaicPayload").unwrap();
    writeln!(out, "        envelope[\"event\"] = mosaicName").unwrap();
    writeln!(out, "        return envelope").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out, "}}").unwrap();
    Ok(out)
}

fn event_case_name(emit: &EmitDecl) -> Result<String, PipelineEmitError> {
    let lowered = strip_on_prefix(&emit.name);
    let case_name = to_camel_case_first_lower(&lowered);
    validate_emit_name(&case_name)?;
    Ok(case_name)
}

fn swift_event_case_pattern(
    case_name: &str,
    emit: &EmitDecl,
    bind_payload: bool,
) -> Result<String, PipelineEmitError> {
    if emit.params.is_empty() {
        return Ok(format!(".{case_name}"));
    }

    let mut fields = Vec::with_capacity(emit.params.len());
    for param in &emit.params {
        let label = to_camel_case_first_lower(&param.name);
        validate_slot_or_field_name(&label).map_err(PipelineEmitError::UnsafeSlotName)?;
        if bind_payload {
            fields.push(format!("{label}: {label}"));
        } else {
            fields.push(format!("{label}: _"));
        }
    }

    if bind_payload {
        Ok(format!("let .{case_name}({})", fields.join(", ")))
    } else {
        Ok(format!(".{case_name}({})", fields.join(", ")))
    }
}

fn swift_event_payload_dictionary(emit: &EmitDecl) -> Result<String, PipelineEmitError> {
    if emit.params.is_empty() {
        return Ok("[:]".to_string());
    }

    let mut fields = Vec::with_capacity(emit.params.len());
    for param in &emit.params {
        let label = to_camel_case_first_lower(&param.name);
        validate_slot_or_field_name(&label).map_err(PipelineEmitError::UnsafeSlotName)?;
        fields.push(format!("\"{label}\": {label}"));
    }
    Ok(format!("[{}]", fields.join(", ")))
}

/// Emit the SwiftUI `struct {Component}View: View { ... }` declaration.
///
/// Order matches the React backend's destructuring order: slots in source
/// order, then `dispatch` last so it stands out in code review.
fn emit_view_struct(
    component: &str,
    view_type: &str,
    slots: &[SlotDecl],
    emits: &[EmitDecl],
    layout_root: &LayoutNode,
    part_styles: &PartStyleMap,
) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    writeln!(out, "struct {view_type}: View {{").unwrap();

    // Stored properties: slots first, then dispatch.
    for s in slots {
        let field = to_camel_case_first_lower(&s.name);
        validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
        let ty = slot_type_to_swift(&s.r#type);
        writeln!(out, "    let {field}: {ty}").unwrap();
    }
    writeln!(out, "    let dispatch: ({component}Event) -> Void").unwrap();
    if layout_contains_tag(layout_root, "HostDraggable")
        || layout_contains_tag(layout_root, "HostDropTarget")
    {
        writeln!(
            out,
            "    @StateObject private var _mosaicDragScope = _MosaicDragScope()"
        )
        .unwrap();
    }
    writeln!(out).unwrap();

    // Moslayout conditions use value truthiness, while Swift requires an
    // actual Bool. Keep the conversion inside each generated View so the
    // helper cannot collide when several component files share one module.
    // The leading underscore is outside mosmodel's authored-name grammar,
    // so slots cannot shadow this generated member.
    writeln!(
        out,
        "    private func _mosaicTruthy(_ value: Any) -> Bool {{"
    )
    .unwrap();
    writeln!(
        out,
        "        if let value = value as? Bool {{ return value }}"
    )
    .unwrap();
    writeln!(
        out,
        "        if let value = value as? Double {{ return value != 0 }}"
    )
    .unwrap();
    writeln!(
        out,
        "        if let value = value as? Int {{ return value != 0 }}"
    )
    .unwrap();
    writeln!(
        out,
        "        if let value = value as? String {{ return !value.isEmpty }}"
    )
    .unwrap();
    writeln!(out, "        let reflected = Mirror(reflecting: value)").unwrap();
    writeln!(
        out,
        "        if reflected.displayStyle == .collection {{ return !reflected.children.isEmpty }}"
    )
    .unwrap();
    writeln!(out, "        return true").unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(
        out,
        "    private func _mosaicText(_ value: Any) -> Text {{ Text(verbatim: String(describing: value)) }}"
    )
    .unwrap();
    writeln!(
        out,
        "    private func _mosaicButton(_ label: Any, action: @escaping () -> Void) -> AnyView {{ AnyView(Button(action: action) {{ _mosaicText(label) }}) }}"
    )
    .unwrap();
    // An authored accessible name that evaluates to "" must not replace the
    // button's visible label with nothing: VoiceOver would announce an
    // unnamed "Button" (#15427). Fall back to what the button shows.
    writeln!(
        out,
        "    private func _mosaicA11yName(_ name: Any, fallback: Any) -> Text {{ let spoken = String(describing: name); return Text(verbatim: spoken.isEmpty ? String(describing: fallback) : spoken) }}"
    )
    .unwrap();
    if layout_has_button_selected(layout_root) {
        writeln!(
            out,
            "    private func _mosaicSelectedTraits(_ selected: Bool) -> AccessibilityTraits {{ selected ? .isSelected : [] }}"
        )
        .unwrap();
    }
    if layout_contains_tag(layout_root, "Icon") {
        writeln!(
            out,
            "    private func _mosaicIconSymbol(_ name: String) -> String {{"
        )
        .unwrap();
        writeln!(
            out,
            "        switch name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased().replacingOccurrences(of: \"_\", with: \"-\") {{"
        )
        .unwrap();
        writeln!(out, "        case \"add\", \"plus\": return \"plus\"").unwrap();
        writeln!(
            out,
            "        case \"close\", \"dismiss\", \"x\": return \"xmark\""
        )
        .unwrap();
        writeln!(out, "        case \"home\": return \"house\"").unwrap();
        writeln!(
            out,
            "        case \"refresh\", \"reload\": return \"arrow.clockwise\""
        )
        .unwrap();
        writeln!(
            out,
            "        case \"settings\", \"gear\": return \"gearshape\""
        )
        .unwrap();
        writeln!(
            out,
            "        case \"star\", \"favorite\": return \"star.fill\""
        )
        .unwrap();
        writeln!(out, "        default: return \"questionmark.diamond\"").unwrap();
        writeln!(out, "        }}").unwrap();
        writeln!(out, "    }}").unwrap();
    }
    if part_styles.contains_key(CONCRETE_MODIFIER_HELPERS_KEY) {
        writeln!(out, "    private func _mosaicForegroundColor(_ view: AnyView, _ color: Color) -> AnyView {{ AnyView(view.foregroundColor(color)) }}").unwrap();
        writeln!(out, "    private func _mosaicFont(_ view: AnyView, _ font: Font) -> AnyView {{ AnyView(view.font(font)) }}").unwrap();
        writeln!(out, "    private func _mosaicPadding(_ view: AnyView, _ length: CGFloat) -> AnyView {{ AnyView(view.padding(length)) }}").unwrap();
        writeln!(out, "    private func _mosaicPaddingEdge(_ view: AnyView, _ edges: Edge.Set, _ length: CGFloat) -> AnyView {{ AnyView(view.padding(edges, length)) }}").unwrap();
        writeln!(out, "    private func _mosaicBackground(_ view: AnyView, _ color: Color) -> AnyView {{ AnyView(view.background(color)) }}").unwrap();
        writeln!(out, "    private func _mosaicBorder(_ view: AnyView, _ color: Color, width: CGFloat) -> AnyView {{ AnyView(view.border(color, width: width)) }}").unwrap();
        writeln!(out, "    private func _mosaicOpacity(_ view: AnyView, _ opacity: Double) -> AnyView {{ AnyView(view.opacity(opacity)) }}").unwrap();
        writeln!(out, "    private func _mosaicFrame(_ view: AnyView, width: CGFloat? = nil, height: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {{ AnyView(view.frame(width: width, height: height, alignment: alignment)) }}").unwrap();
        writeln!(out, "    private func _mosaicFrame(_ view: AnyView, minWidth: CGFloat? = nil, idealWidth: CGFloat? = nil, maxWidth: CGFloat? = nil, minHeight: CGFloat? = nil, idealHeight: CGFloat? = nil, maxHeight: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {{ AnyView(view.frame(minWidth: minWidth, idealWidth: idealWidth, maxWidth: maxWidth, minHeight: minHeight, idealHeight: idealHeight, maxHeight: maxHeight, alignment: alignment)) }}").unwrap();
    }
    writeln!(out).unwrap();

    // body computed property.
    writeln!(out, "    var body: some View {{").unwrap();
    let body = emit_view_tree(layout_root, 8, part_styles, emits, None, None, None)?;
    if body.trim().is_empty() {
        // Empty layout — emit an EmptyView so the file still type-checks.
        // Swift's `some View` cannot resolve to "nothing"; EmptyView is the
        // canonical placeholder.
        writeln!(out, "        EmptyView()").unwrap();
    } else {
        out.push_str(&body);
    }
    writeln!(out, "    }}").unwrap();
    writeln!(out, "}}").unwrap();
    Ok(out)
}

// =====================================================================
// View tree walker
// =====================================================================

/// Walk a `LayoutNode` and produce its SwiftUI representation.
///
/// First-pass primitive coverage:
///
/// | mosmodel tag | SwiftUI output                  |
/// |--------------|---------------------------------|
/// | Box          | `Group { ... }`                 |
/// | Row          | `HStack { ... }`                |
/// | Column       | `VStack { ... }`  (see TODO)    |
/// | Text         | `Text("...")` or `Text(slot)`   |
/// | Image        | `Image(systemName: "...")`      |
/// | Spacer       | `Spacer()`                      |
/// | Divider      | `Divider()`                     |
///
/// **TODO (UI28 §2.2):** `Column` is being repurposed as Grid metadata; this
/// first cut keeps the legacy UI14 `Column → VStack` lowering so existing
/// demos still compile. The UI28 Cell/Column-as-metadata/Grid v3 lowering
/// (`Grid → SwiftUI.Table { TableColumn(...) }`) is a separate follow-up.
fn emit_view_tree(
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
    // The threaded column-width Swift expression (e.g.
    // `columnWidths[Int(c)]`) for THIS node only — `Some` exactly when
    // this is a direct body child of a width-threading HostTable cell
    // `For`.  It is consumed here (merged into this node's own modifier
    // chain, or emitted as a standalone `.frame` if the node has no part
    // style) and is NOT propagated into this node's children — every
    // recursive call below passes `None`.  See [`emit_for_swift`]'s
    // width-thread path for where `Some(...)` originates.
    injected_width: Option<&str>,
) -> Result<String, PipelineEmitError> {
    let uses_automatic_hover = automatic_hover_style(node, part_styles).is_some();
    let auto_focus =
        node.tag == "HostInput" && find_keyword_prop(node, "auto-focus") == Some("true");
    let uses_automatic_focus = automatic_focus_style(node, part_styles).is_some() || auto_focus;
    let uses_automatic_press = automatic_press_style(node, part_styles).is_some();
    let automatic_wrapper_count = usize::from(uses_automatic_hover)
        + usize::from(uses_automatic_focus)
        + usize::from(uses_automatic_press);
    let has_automatic_wrapper = automatic_wrapper_count > 0;
    let indent = indent + automatic_wrapper_count * 4;
    let pad = " ".repeat(indent);

    let mut inner = match node.tag.as_str() {
        // -----------------------------------------------------------------
        // Containers — open a SwiftUI view-builder block, recurse into
        // children at +4 indentation, then close.
        // -----------------------------------------------------------------
        "Box" => container(
            "Group",
            node,
            indent,
            part_styles,
            emits,
            table_ctx,
            for_payload,
        )?,
        // `Row` inside a HostTable lowers to `HStack(spacing: 0)` so cells
        // sit flush (matching `border-collapse: collapse` semantics in the
        // companion .msl).  Outside a HostTable we keep the default
        // 8pt SwiftUI spacing so existing `Row` users render unchanged.
        // See [`TableContext`] for the discovery path.
        "Row" => {
            if table_ctx.is_some() {
                container_table_row(node, indent, part_styles, emits, table_ctx, for_payload)?
            } else {
                container(
                    "HStack",
                    node,
                    indent,
                    part_styles,
                    emits,
                    table_ctx,
                    for_payload,
                )?
            }
        }
        // TODO(UI28 §2.2): Column is being repurposed as Grid-metadata
        // (carries a header label + sort key + width + per-cell template,
        // discarded as a SwiftUI view). For now we keep the legacy UI14
        // semantics: `Column → VStack`. The Cell/Column/Grid v3 SwiftUI
        // lowering lands in a separate follow-up PR.
        "Column" => container(
            "VStack",
            node,
            indent,
            part_styles,
            emits,
            table_ctx,
            for_payload,
        )?,
        // UI29 kernel partial — Stack is the z-axis / overlay container.
        // It is *not* a synonym for VStack: SwiftUI's `ZStack` overlays
        // children along the depth axis, which is the UI29 semantics.
        "Stack" => container(
            "ZStack",
            node,
            indent,
            part_styles,
            emits,
            table_ctx,
            for_payload,
        )?,
        // UI29 kernel partial — `HostScroll` is the kernel form of a
        // scrollable region. SwiftUI's `ScrollView` is the direct analog;
        // it implicitly handles its own scroll-state and viewport, so we
        // do not need to thread offset/extent slots through here.
        // UI61 -- the axis. A bare `ScrollView` is SwiftUI's vertical
        // default, so the vertical case stays byte-identical to what
        // every existing layout already emits.
        "HostScroll" => container(
            match ScrollAxis::of(node) {
                ScrollAxis::Vertical => "ScrollView",
                ScrollAxis::Horizontal => "ScrollView(.horizontal)",
                ScrollAxis::Both => "ScrollView([.horizontal, .vertical])",
            },
            node,
            indent,
            part_styles,
            emits,
            table_ctx,
            for_payload,
        )?,

        // UI29-6 — the adaptive pane/detail container. SwiftUI owns the
        // compact-width transition and back-navigation semantics through
        // NavigationSplitView; two ordinary stacks cannot reproduce them.
        "HostNavigationSplit" => emit_host_navigation_split(
            node,
            indent,
            part_styles,
            emits,
            for_payload,
        )?,

        // -----------------------------------------------------------------
        // Leaf primitives — emit a single line, no children.
        // -----------------------------------------------------------------
        "Text" => {
            let mut expr = swift_text_expression(node, for_payload)?;
            if let Some(label) = swift_accessibility_label(node) {
                expr.push_str(&format!(".accessibilityLabel({label})"));
            }
            match find_keyword_prop(node, "a11y-role") {
                Some("heading") => expr.push_str(".accessibilityAddTraits(.isHeader)"),
                Some("none") => expr.push_str(".accessibilityHidden(true)"),
                _ => {}
            }
            if matches!(find_keyword_prop(node, "a11y-hidden"), Some("true"))
                && !expr.ends_with(".accessibilityHidden(true)")
            {
                expr.push_str(".accessibilityHidden(true)");
            }
            format!("{pad}{expr}\n")
        }
        "Spacer" => format!("{pad}Spacer()\n"),
        "Image" => {
            // SwiftUI's `Image(systemName:)` takes an SF Symbols name. We use
            // the moslayout `source` prop if it's a string literal; if it's a
            // slot ref or missing, we fall back to a placeholder symbol so
            // the file still compiles. A real image-asset pipeline (loading
            // from URLs, bundle resources, etc.) is a follow-up.
            let symbol = find_string_prop(node, "source").unwrap_or("photo");
            let escaped = escape_swift_string(symbol);
            format!("{pad}Image(systemName: \"{escaped}\")\n")
        }
        "Icon" => emit_icon(node, indent)?,
        "Divider" => format!("{pad}Divider()\n"),

        // UI29 kernel partial — `HostInput` and `HostButton` are leaf
        // primitives backed by SwiftUI's `TextField` and `Button`
        // respectively. They read slot/emit refs off the node props; see
        // the per-function doc comments below for the full mapping.
        // Both text primitives take `multiline: true` (UI29 §2.1, #15930):
        // a multiline field is a `TextEditor`, a single-line one a
        // `TextField`. HostInput used to go straight to the `TextField`
        // path, so every multiline HostInput was drawn as one line here.
        "Input" | "HostInput" if find_keyword_prop(node, "multiline") == Some("true") => {
            emit_text_editor(node, indent, emits)?
        }
        "Input" | "HostInput" => emit_host_input(node, indent, emits)?,
        "HostButton" => emit_host_button(node, indent, emits, for_payload)?,
        "HostSurface" => emit_host_surface(node, indent),

        // UI29-2 kernel — `HostCheckbox` and `HostRadio` both lower to
        // SwiftUI `Toggle` with the platform's default toggle style.
        // The semantic difference is in the dispatched payload:
        //   - HostCheckbox dispatches `checked: Bool` (every flip).
        //   - HostRadio    dispatches `value: String` (only on select).
        // Style choice (`.checkbox` macOS / `.switch` cross-platform) is
        // left to a userland modifier or a follow-up that adds
        // platform-conditional emission; for v1 the default style ships.
        "HostCheckbox" => emit_host_checkbox(node, indent, emits, for_payload)?,
        "HostRadio" => emit_host_radio(node, indent)?,
        "HostSlider" => emit_host_slider(node, indent, emits)?,

        // UI29-4 kernel — `HostLink` lowers to SwiftUI's `Link`
        // (iOS 14+/macOS 11+), `HostTooltip` to the `.help(...)`
        // view modifier on the wrapped child (macOS / iOS 16+), and
        // `HostNumberInput` to `TextField` with the `.number`
        // format binding (iOS 15+/macOS 12+).
        // UI35 — native pointer/touch drag-and-drop plus an accessible
        // keyboard path. Both paths share the target state's `accept` method,
        // so the proposal payload cannot drift between input modalities.
        "HostDraggable" => {
            emit_host_draggable(node, indent, part_styles, emits, table_ctx, for_payload)?
        }
        "HostDropTarget" => {
            emit_host_drop_target(node, indent, part_styles, emits, table_ctx, for_payload)?
        }

        "HostLink" => emit_host_link(node, indent, emits, for_payload)?,
        "HostTooltip" => emit_host_tooltip(node, indent, part_styles, emits, for_payload)?,
        "HostNumberInput" => emit_host_number_input(node, indent)?,

        // UI29 kernel — `HostTable` is the semantic data-table primitive.
        // Canonical dynamic Grid trees lower to native SwiftUI.Table; other
        // structural shapes retain the VStack/HStack visual fallback.
        //
        // `HostTable` is an entry point for [`TableContext`]: it discovers
        // a nested `HostTableColGroup`'s `For ( each: slot: column-widths
        // ) { Col }` shape and threads a column-widths slot down through
        // the section walker into every `Row` cell, so each cell can
        // apply `.frame(width: columnWidths[Int(<idx>)])`.  Any inherited
        // `table_ctx` from a HostTable-inside-HostTable would be confusing
        // anyway, so we start a fresh context here rather than chaining.
        "HostTable" => emit_host_table(node, indent, part_styles, emits, for_payload)?,

        // UI29-1 kernel — `HostDialog` is the modal/popover primitive.
        // It lowers to a `Color.clear` anchor view carrying a
        // `.sheet(...)` (modal=true) or `.popover(...)` (modal=false)
        // modifier. See [`emit_host_dialog`] for the lowering rationale
        // (SwiftUI exposes dialogs as view modifiers, not standalone
        // views).
        "HostDialog" => emit_host_dialog(node, indent, part_styles, emits, for_payload)?,

        // UI29 kernel — table sub-tags. When they appear OUTSIDE of a
        // HostTable parent they have nothing to attach to in SwiftUI;
        // we emit a self-documenting comment rather than erroring so the
        // generated file still type-checks (a Swift comment is a
        // statement-level no-op).
        "HostTableHead" | "HostTableBody" | "HostTableFoot" | "HostTableColGroup" => {
            format!("{pad}// {} outside HostTable — ignored\n", node.tag)
        }

        // `Row` outside a HostTable (and outside the normal Row container
        // path handled above) cannot appear here because `Row` is matched
        // earlier in this `match`. Sub-tag `Row` is only reached via
        // [`emit_host_table`]'s explicit recursion, not via this walker.

        // UI29 §3.1 / §3.2 — meta-primitives. `For` always lowers
        // standalone; `If` may pair with a following `Else` sibling, but
        // when reached through this single-node walker the sibling is
        // not visible — we lower as an if-only. The sibling-aware
        // pairing happens in [`emit_children`], which container-shaped
        // parents call instead of looping `emit_view_tree` directly.
        "For" => emit_for_swift(
            node,
            indent,
            part_styles,
            emits,
            table_ctx,
            for_payload,
            false,
        )?,
        "If" => emit_if_swift(
            node,
            None,
            indent,
            part_styles,
            emits,
            table_ctx,
            for_payload,
        )?,
        // An orphan `Else` (Else not preceded by If) is rejected by the
        // moslayout analyzer, but the emitter is defensive: rather than
        // erroring at the Swift level we emit a self-documenting Swift
        // comment so the generated file still type-checks.
        "Else" => format!("{}// orphan Else — ignored\n", " ".repeat(indent)),

        other => return Err(PipelineEmitError::UnknownPrimitive(other.to_string())),
    };

    // Apply the part-style modifier chain.  Each branch above produces
    // `inner` with exactly one trailing newline; we splice the modifier
    // chain right before that newline so SwiftUI sees the chain as
    // continuation of the expression on the line(s) above.
    //
    // The lookup is `part_styles.get(part)`; an absent part_name OR an
    // empty `chain` is the no-op path (the inner emission renders
    // identically to a styleless node).
    //
    // `injected_width` (the threaded column width) is consumed HERE so it
    // lands at the correct position inside the chain (before
    // background/border — see [`swiftui_modifier_chain`]'s ordering),
    // rather than being appended as a trailing `.frame(width:)`.
    if let Some(value) = font_size_prop(node) {
        let value = match value {
            LayoutPropValue::Number(n) => n.to_string(),
            LayoutPropValue::SlotRef(slot) => to_camel_case_first_lower(slot),
            _ => unreachable!("typography was validated before emission"),
        };
        inner = format!("{}\n{}.modifier(_MosaicFontSize(value: {value}))\n", inner.trim_end_matches('\n'), " ".repeat(indent + 4));
    }

    let mut consumed_injected = false;
    if let Some(part) = &node.part_name {
        let base_style = part_styles.get(part);
        let base_props = base_style
            .map(|style| style.props.as_slice())
            .unwrap_or(&[]);
        let base_transitions = base_style
            .map(|style| style.transitions.as_slice())
            .unwrap_or(&[]);
        let state_layers = collect_state_layers_for_emission(
            node,
            part,
            part_styles,
            uses_automatic_hover,
            uses_automatic_focus,
            uses_automatic_press,
        );
        // When a width is injected we MUST run the chain even if the part
        // carries no styles, so the frame still emits.
        if !base_props.is_empty() || !state_layers.is_empty() || injected_width.is_some() {
            let chain = swiftui_modifier_chain_with_transitions(
                base_props,
                base_transitions,
                &state_layers,
                indent + 4,
                injected_width,
            );
            if injected_width.is_some() {
                consumed_injected = true;
            }
            if !chain.is_empty() {
                let mut spliced = inner.trim_end_matches('\n').to_string();
                spliced.push_str(&chain);
                spliced.push('\n');
                inner = spliced;
            }
        }
    }

    // Robustness fallback: a width was injected but the node had NO
    // part_name at all (so the chain above never ran).  Emit a standalone
    // `.frame(width: <expr>, alignment: .center)` so the threaded column
    // width is still honored.  `.center` is the neutral default — without
    // a part there's no `text-align` to consult.
    if injected_width.is_some() && !consumed_injected {
        if let Some(iw) = injected_width {
            let frame_pad = " ".repeat(indent + 4);
            let mut spliced = inner.trim_end_matches('\n').to_string();
            spliced.push_str(&format!(
                "\n{frame_pad}.frame(width: {iw}, alignment: .center)"
            ));
            spliced.push('\n');
            inner = spliced;
        }
    }

    let mut wrapper_indent = indent;
    if uses_automatic_press {
        wrapper_indent -= 4;
        inner = wrap_swiftui_state_view(
            &inner,
            wrapper_indent,
            "_MosaicPressState",
            "__mosaicPressActive",
            "_mosaicPressContent",
            "",
        );
    }
    if uses_automatic_focus {
        wrapper_indent -= 4;
        inner = wrap_swiftui_state_view(
            &inner,
            wrapper_indent,
            "_MosaicFocusState",
            "__mosaicFocusActive",
            "_mosaicFocusContent",
            if auto_focus { "autoFocus: true, " } else { "" },
        );
    }
    if uses_automatic_hover {
        wrapper_indent -= 4;
        inner = wrap_swiftui_state_view(
            &inner,
            wrapper_indent,
            "_MosaicHoverState",
            "__mosaicHoverActive",
            "_mosaicHoverContent",
            "",
        );
    }

    // Large generated view builders exceed Swift's constraint-solver budget
    // even when each individual native view is simple. Erase every real view
    // node after its authored styles and automatic state wrappers are applied;
    // the rendered controls and modifiers are unchanged, while every parent
    // sees one small concrete boundary. Metadata/comment-only nodes are not
    // Swift expressions and must stay unwrapped.
    if !has_automatic_wrapper
        && !matches!(
            node.tag.as_str(),
            "Else" | "HostTableHead" | "HostTableBody" | "HostTableFoot" | "HostTableColGroup"
        )
    {
        inner = erase_swiftui_view_type(
            &inner,
            wrapper_indent,
            part_styles.contains_key(CONCRETE_MODIFIER_HELPERS_KEY),
        );
    }

    Ok(inner)
}

/// Lower Mosaic's semantic icon vocabulary to native SwiftUI views.
///
/// Static and runtime glyph names share the same SF Symbols mapping. The
/// semantic `spinner` name becomes SwiftUI's indeterminate `ProgressView`
/// instead of a decorative image, and every icon receives an accessibility
/// label even when the layout omits one.
fn emit_icon(node: &LayoutNode, indent: usize) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let child_pad = " ".repeat(indent + 4);
    let glyph_value = find_prop_value(node, "glyph")
        .or_else(|| find_prop_value(node, "source"))
        .or_else(|| find_prop_value(node, "name"));
    let glyph = swift_icon_text_expression(glyph_value)?.unwrap_or_else(|| "\"star\"".to_string());
    let literal_glyph = match glyph_value {
        Some(LayoutPropValue::String(value)) => Some(value.as_str()),
        _ => None,
    };
    let default_description = match literal_glyph {
        Some(value) if value.eq_ignore_ascii_case("spinner") => "\"Loading\"".to_string(),
        Some(value) => format!("\"{}\"", escape_swift_string(value)),
        None => glyph.clone(),
    };
    let description_value = find_prop_value(node, "aria-label")
        .or_else(|| find_prop_value(node, "content-description"));
    let description = match description_value {
        Some(LayoutPropValue::String(value)) if value.is_empty() => default_description,
        Some(LayoutPropValue::String(value)) => {
            format!("\"{}\"", escape_swift_string(value))
        }
        Some(LayoutPropValue::SlotRef(slot)) | Some(LayoutPropValue::Keyword(slot)) => {
            let binding = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&binding).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!("({binding}.isEmpty ? {default_description} : {binding})")
        }
        Some(LayoutPropValue::Expr(expression)) => expression.trim().to_string(),
        _ => default_description,
    };

    let mut output = match literal_glyph {
        Some(value) if value.eq_ignore_ascii_case("spinner") => {
            format!("{pad}ProgressView()\n")
        }
        Some(_) => format!("{pad}Image(systemName: _mosaicIconSymbol({glyph}))\n"),
        None => format!(
            "{pad}Group {{\n\
             {child_pad}if {glyph}.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == \"spinner\" {{\n\
             {child_pad}    ProgressView()\n\
             {child_pad}}} else {{\n\
             {child_pad}    Image(systemName: _mosaicIconSymbol({glyph}))\n\
             {child_pad}}}\n\
             {pad}}}\n"
        ),
    };
    output = output.trim_end_matches('\n').to_string();
    output.push_str(&format!(
        "\n{child_pad}.accessibilityLabel(Text(verbatim: {description}))\n"
    ));
    Ok(output)
}

fn swift_icon_text_expression(
    value: Option<&LayoutPropValue>,
) -> Result<Option<String>, PipelineEmitError> {
    match value {
        Some(LayoutPropValue::String(value)) => {
            Ok(Some(format!("\"{}\"", escape_swift_string(value))))
        }
        Some(LayoutPropValue::SlotRef(slot)) | Some(LayoutPropValue::Keyword(slot)) => {
            let binding = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&binding).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(binding))
        }
        Some(LayoutPropValue::Expr(expression)) => Ok(Some(expression.trim().to_string())),
        _ => Ok(None),
    }
}

fn erase_swiftui_view_type(source: &str, indent: usize, use_concrete_modifiers: bool) -> String {
    let pad = " ".repeat(indent);
    let function_pad = " ".repeat(indent + 4);
    let mut erased =
        format!("{pad}({{ () -> AnyView in\n{function_pad}func _mosaicNode() -> AnyView {{\n");
    erased.push_str(&wrap_swiftui_any_view(
        source,
        indent + 8,
        use_concrete_modifiers,
    ));
    erased.push_str(&format!(
        "{function_pad}}}\n{function_pad}return _mosaicNode()\n{pad}}})()\n"
    ));
    erased
}

fn wrap_swiftui_any_view(source: &str, indent: usize, use_concrete_modifiers: bool) -> String {
    let pad = " ".repeat(indent);
    let lines: Vec<_> = source.lines().collect();
    let modifier_start = lines
        .iter()
        .rposition(|line| !line.trim_start().starts_with('.'))
        .map(|index| index + 1)
        .unwrap_or(0);

    if modifier_start < lines.len() && modifier_start > 0 {
        let mut wrapped = format!("{pad}let _mosaicStyled0: AnyView = AnyView(\n");
        for line in &lines[..modifier_start] {
            writeln!(wrapped, "    {line}").unwrap();
        }
        wrapped.push_str(&format!("{pad})\n"));
        for (index, modifier) in lines[modifier_start..].iter().enumerate() {
            let previous = format!("_mosaicStyled{index}");
            let next = format!("_mosaicStyled{}", index + 1);
            let concrete = if use_concrete_modifiers {
                concrete_swiftui_modifier_call(&previous, modifier.trim())
            } else {
                None
            };
            let assignment =
                concrete.unwrap_or_else(|| format!("AnyView({previous}{})", modifier.trim()));
            writeln!(wrapped, "{pad}let {next}: AnyView = {assignment}").unwrap();
        }
        writeln!(
            wrapped,
            "{pad}return _mosaicStyled{}",
            lines.len() - modifier_start
        )
        .unwrap();
        return wrapped;
    }

    let mut wrapped = format!("{pad}return AnyView(\n");
    for line in lines {
        writeln!(wrapped, "    {line}").unwrap();
    }
    wrapped.push_str(&format!("{pad})\n"));
    wrapped
}

fn concrete_swiftui_modifier_call(previous: &str, modifier: &str) -> Option<String> {
    // Per-edge padding is checked first and keeps its leading dot: the
    // argument is an `Edge.Set` token, so `_mosaicPaddingEdge(view, top, 8)`
    // would not compile. Folding it into the generic table below is not
    // possible, because that table strips the matched prefix and `.padding(.`
    // would swallow the dot.
    if let Some(arguments) = modifier
        .strip_prefix(".padding(")
        .and_then(|value| value.strip_suffix(')'))
        .filter(|arguments| arguments.starts_with('.'))
    {
        return Some(format!("_mosaicPaddingEdge({previous}, {arguments})"));
    }
    let mappings = [
        (".foregroundColor(", "_mosaicForegroundColor"),
        (".font(", "_mosaicFont"),
        (".padding(", "_mosaicPadding"),
        (".background(", "_mosaicBackground"),
        (".border(", "_mosaicBorder"),
        (".opacity(", "_mosaicOpacity"),
        (".frame(", "_mosaicFrame"),
    ];
    for (prefix, helper) in mappings {
        if let Some(arguments) = modifier
            .strip_prefix(prefix)
            .and_then(|value| value.strip_suffix(')'))
        {
            return Some(format!("{helper}({previous}, {arguments})"));
        }
    }
    None
}

fn wrap_swiftui_state_view(
    source: &str,
    indent: usize,
    wrapper: &str,
    state_name: &str,
    content_name: &str,
    wrapper_args: &str,
) -> String {
    let pad = " ".repeat(indent);
    let binding_pad = " ".repeat(indent + 4);
    let function_pad = " ".repeat(indent + 8);
    let content = wrap_swiftui_any_view(source, indent + 12, true);
    format!(
        "{pad}({{ () -> AnyView in\n{binding_pad}let {content_name}: (Bool) -> AnyView = {{ {state_name} in\n{function_pad}func _mosaicStateNode() -> AnyView {{\n{content}{function_pad}}}\n{function_pad}return _mosaicStateNode()\n{binding_pad}}}\n{binding_pad}return AnyView({wrapper}({wrapper_args}content: {content_name}))\n{pad}}})()\n"
    )
}

/// Emit a SwiftUI container (`Group`, `HStack`, `VStack`) wrapping `node`'s
/// children.
///
/// Children are walked via [`emit_children`], which is sibling-aware so an
/// `If` immediately followed by an `Else` is paired into a single
/// `if/else` block rather than two stray nodes. All other primitives go
/// through `emit_view_tree` unchanged.
/// The `spacing:` argument for an authored `gap`, or `None` where the view has
/// no spacing to give it (#14804).
///
/// `gap` reached the lattice IR and died at this emitter: SwiftUI emitted only
/// `spacing: 0`, twice, against authored values of 2, 3, 5, 6, 7, 8, 10 and 22.
/// The build reported zero degradations throughout.
///
/// Only the stacks that lay children out along an axis take it. `ZStack`
/// overlays its children along the depth axis and `ScrollView` delegates
/// layout to its content, so a gap on either is meaningless rather than merely
/// unsupported -- dropped deliberately instead of guessed at.
fn container_spacing(
    swiftui_view: &str,
    node: &LayoutNode,
    part_styles: &PartStyleMap,
) -> Option<String> {
    if !matches!(swiftui_view, "VStack" | "HStack") {
        return None;
    }
    let part_name = node.part_name.as_deref()?;
    let entry = part_styles.get(part_name)?;
    // Last declaration wins, as everywhere else in the cascade.
    let raw = entry
        .props
        .iter()
        .rev()
        .find(|p| p.name == "gap")
        .map(|p| p.value.trim())?;
    let stripped = strip_css_px(raw);
    if stripped.is_empty()
        || !stripped
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
    {
        return None;
    }
    Some(stripped.to_string())
}

/// The SwiftUI stack alignment that preserves Mosaic's cross-axis `align`.
///
/// `HStack` aligns children vertically and `VStack` horizontally. Values for
/// the other axis remain unconsumed so the degradation report stays honest.
fn container_alignment(
    swiftui_view: &str,
    node: &LayoutNode,
    part_styles: &PartStyleMap,
) -> Option<&'static str> {
    let part_name = node.part_name.as_deref()?;
    let entry = part_styles.get(part_name)?;
    let value = entry
        .props
        .iter()
        .rev()
        .find(|prop| prop.name == "align")?
        .value
        .trim();
    match (swiftui_view, value) {
        ("HStack", "center-vertical" | "center")
        | ("VStack", "center-horizontal" | "center") => Some(".center"),
        _ => None,
    }
}

fn container(
    swiftui_view: &str,
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let opener = match (
        container_alignment(swiftui_view, node, part_styles),
        container_spacing(swiftui_view, node, part_styles),
    ) {
        (Some(alignment), Some(spacing)) => {
            format!("{swiftui_view}(alignment: {alignment}, spacing: {spacing})")
        }
        (Some(alignment), None) => format!("{swiftui_view}(alignment: {alignment})"),
        (None, Some(spacing)) => format!("{swiftui_view}(spacing: {spacing})"),
        (None, None) => swiftui_view.to_string(),
    };
    if node.children.is_empty() {
        // Empty containers still need a body — SwiftUI's trailing-closure
        // syntax `Group { }` is valid Swift and renders nothing.
        return Ok(format!("{pad}{opener} {{ }}\n"));
    }
    let mut out = format!("{pad}{opener} {{\n");
    // A container's own children never receive the injected width — the
    // injection target is the container node itself, consumed in
    // [`emit_view_tree`]'s splice.  Pass `None` here.
    out.push_str(&emit_children(
        &node.children,
        indent + 4,
        part_styles,
        emits,
        table_ctx,
        for_payload,
        None,
    )?);
    out.push_str(&format!("{pad}}}\n"));
    Ok(out)
}

/// Lower `HostNavigationSplit` to SwiftUI's native `NavigationSplitView`.
///
/// The kernel fixes child order as pane, then detail. `pane-title` is applied
/// to the pane so VoiceOver and the platform navigation chrome receive the
/// authored name. `pane-width` remains an ideal width hint, leaving SwiftUI
/// free to adapt it. The default `collapse: auto` uses the platform-owned
/// visibility binding; `collapse: never` supplies a constant `.all` binding
/// so application state cannot collapse the pane.
fn emit_host_navigation_split(
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let (pane, detail) = match node.children.as_slice() {
        [pane, detail] => (pane, detail),
        children => {
            return Err(PipelineEmitError::UnknownPrimitive(format!(
                "HostNavigationSplit takes exactly two children -- the pane, then the detail -- got {}",
                children.len()
            )));
        }
    };

    let title = match find_prop_value(node, "pane-title") {
        Some(LayoutPropValue::String(value)) => {
            format!("\"{}\"", escape_swift_string(value))
        }
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let field = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            field
        }
        Some(LayoutPropValue::Expr(expression)) => {
            swift_collection_index_expr(expression.trim(), for_payload)
        }
        Some(LayoutPropValue::Number(number)) => format!("Text(verbatim: \"{number}\")"),
        Some(LayoutPropValue::EmitRef(_)) => {
            return Err(PipelineEmitError::UnknownPrimitive(
                "HostNavigationSplit `pane-title` takes text, not an emit reference".to_string(),
            ));
        }
        None => "\"\"".to_string(),
    };

    let pinned = match find_prop_value(node, "collapse") {
        None => false,
        Some(LayoutPropValue::Keyword(value)) if value == "auto" => false,
        Some(LayoutPropValue::Keyword(value)) if value == "never" => true,
        Some(_) => {
            return Err(PipelineEmitError::UnknownPrimitive(
                "HostNavigationSplit `collapse` takes the keyword `auto` or `never`".to_string(),
            ));
        }
    };

    let pad = " ".repeat(indent);
    let child_pad = " ".repeat(indent + 4);
    let modifier_pad = " ".repeat(indent + 8);
    let opener = if pinned {
        "NavigationSplitView(columnVisibility: .constant(.all))"
    } else {
        "NavigationSplitView"
    };
    let mut out = format!("{pad}{opener} {{\n");
    out.push_str(&emit_view_tree(
        pane,
        indent + 4,
        part_styles,
        emits,
        None,
        for_payload,
        None,
    )?);
    writeln!(out, "{modifier_pad}.navigationTitle({title})").unwrap();
    if let Some(LayoutPropValue::Number(width)) = find_prop_value(node, "pane-width") {
        writeln!(
            out,
            "{modifier_pad}.navigationSplitViewColumnWidth(ideal: {width})"
        )
        .unwrap();
    }
    writeln!(out, "{pad}}} detail: {{").unwrap();
    out.push_str(&emit_view_tree(
        detail,
        indent + 4,
        part_styles,
        emits,
        None,
        for_payload,
        None,
    )?);
    writeln!(out, "{pad}}}").unwrap();

    // The identifier names the native split itself for UI tests without
    // replacing the pane's authored accessibility label.
    if let Some(part) = &node.part_name {
        writeln!(
            out,
            "{child_pad}.accessibilityIdentifier(\"{}\")",
            escape_swift_string(part)
        )
        .unwrap();
    }

    Ok(out)
}

/// Emit a `Row` container that lives inside a `HostTable`.
///
/// Differs from the generic [`container`] helper in two ways:
///
/// 1. The opener is `HStack(spacing: 0) {` instead of `HStack {`.
///    Zero spacing matches the `border-collapse: collapse` semantics
///    that VisiCalc-style .msl files declare on the sheet part — cells
///    sit flush against each other so overlapping 1pt borders read as
///    a single grid line, not as a stack of disconnected boxes.
///
/// 2. Each child is dispatched through [`emit_table_cell`] rather than
///    [`emit_view_tree`] directly, so a child `For` with an `index:`
///    binding can pick up `.frame(width: <slot>[Int(<idx>)])` from the
///    surrounding [`TableContext`].
///
/// Empty `Row`s collapse to `HStack(spacing: 0) { }` so the generated
/// source still type-checks and the spacing convention is uniform.
fn container_table_row(
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    if node.children.is_empty() {
        return Ok(format!("{pad}HStack(spacing: 0) {{ }}\n"));
    }
    let mut out = format!("{pad}HStack(spacing: 0) {{\n");
    for cell in &node.children {
        out.push_str(&emit_table_cell(
            cell,
            indent + 4,
            part_styles,
            emits,
            table_ctx,
            for_payload,
        )?);
    }
    out.push_str(&format!("{pad}}}\n"));
    Ok(out)
}

/// Emit a single cell of a `Row` inside a `HostTable`.
///
/// When the cell is a `For` with both an `index:` binding AND a live
/// `column_widths_slot` in the surrounding [`TableContext`], we route
/// through [`emit_for_swift`]'s width-threading mode: each iteration's
/// view picks up a trailing `.frame(width: <slot>[Int(<idx>)])`
/// modifier so columns get explicit widths rather than auto-sizing to
/// content.
///
/// Anything else (a `Box` literal cell, an inline `Text`, a non-indexed
/// `For`, a `HostTable` context with no `HostTableColGroup`, etc.)
/// falls through to the normal [`emit_view_tree`] walker — the cell
/// still renders, just without explicit width threading.
fn emit_table_cell(
    cell: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    if let Some(ctx) = table_ctx {
        if ctx.column_widths_slot.is_some()
            && cell.tag == "For"
            && find_keyword_prop(cell, "index").is_some()
        {
            return emit_for_swift(
                cell,
                indent,
                part_styles,
                emits,
                table_ctx,
                for_payload,
                /*width_thread=*/ true,
            );
        }
    }
    emit_view_tree(
        cell,
        indent,
        part_styles,
        emits,
        table_ctx,
        for_payload,
        None,
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// #13007 — radio-group mutual exclusion
// ─────────────────────────────────────────────────────────────────────────────
//
// A `HostRadio` alone lowers to a `Toggle`, and N independent Toggles have no
// mutual exclusion: nothing stops two being on at once except the host sending
// back consistent state. Qt has `ButtonGroup`, Compose `selectableGroup`,
// Flutter a shared group value. SwiftUI has no container that groups Toggles
// *after the fact*, which is why this was previously reported as an
// unconditional degradation.
//
// It does have `Picker`, whose single selection is exclusive by construction.
// The catch is that a Picker replaces the whole run of radios rather than
// wrapping each one, so this is a sibling-level transform rather than a
// per-node one — and it is only sound when the members really are
// interchangeable options of one control.
//
// ## No local state
//
// The tempting implementation gives the Picker an `@State` selection. Do not:
// that state is a second source of truth which drifts from the host's the
// moment the host changes the selection itself. The binding here derives its
// value from the members' own `checked:` slots, exactly as the Toggles did,
// so there is still one source of truth and the Picker is pure projection.

/// One radio in a run that will become a `Picker`.
struct RadioMember {
    /// The literal `value:`, used as the SwiftUI `.tag(…)`.
    value: String,
    /// Swift expression for `checked:` — a slot identifier, or `false`.
    checked: String,
    /// Swift expression for `label:` — a quoted literal or a slot identifier.
    label: String,
}

/// A run of contiguous `HostRadio` siblings that can be lowered to one Picker.
struct RadioGroupPlan {
    group: String,
    /// The shared `onSelect` emit, if any. Without one the Picker is read-only.
    emit: Option<String>,
    members: Vec<RadioMember>,
}

/// Is this a run of radios that a single `Picker` can faithfully replace?
///
/// Deliberately strict. Every condition below is one where a Picker would
/// change behaviour rather than preserve it, and a wrong "yes" here produces a
/// control that looks right and silently drops something:
///
/// * **Same literal group.** A `slot:`-bound group is not knowable at compile
///   time, and two different groups are two different controls.
/// * **Distinct literal values.** The value is the Picker's tag; duplicates
///   would make two options indistinguishable to the selection binding.
/// * **One shared `onSelect`.** A Picker reports one selection change, so
///   members dispatching different events cannot be merged without losing one.
/// * **No `disabled:`.** Picker disables as a whole; per-member disabling has
///   no equivalent, and quietly ignoring it would be the exact class of bug
///   this degradation exists to report.
///
/// Anything that fails falls back to the per-node `Toggle` emission and keeps
/// reporting `property.radio-group-ignored`, which stays honest.
fn plan_radio_group(children: &[LayoutNode], start: usize) -> Option<(usize, RadioGroupPlan)> {
    let first = children.get(start)?;
    if first.tag != "HostRadio" {
        return None;
    }
    let group = find_string_prop(first, "group")?.to_string();

    let mut end = start;
    while end < children.len()
        && children[end].tag == "HostRadio"
        && find_string_prop(&children[end], "group") == Some(group.as_str())
    {
        end += 1;
    }
    let run = &children[start..end];
    if run.len() < 2 {
        return None;
    }

    let mut members = Vec::with_capacity(run.len());
    let mut emit: Option<String> = None;
    for (index, node) in run.iter().enumerate() {
        // A member with an explicit `disabled:` cannot be represented.
        if node.props.iter().any(|p| p.name == "disabled")
            && !node_prop_is_literal_false(node, "disabled")
        {
            return None;
        }

        let value = find_string_prop(node, "value")?.to_string();
        if members.iter().any(|m: &RadioMember| m.value == value) {
            return None;
        }

        let this_emit = find_emit_ref_prop(node, "onSelect").map(str::to_string);
        if index == 0 {
            emit = this_emit;
        } else if this_emit != emit {
            return None;
        }

        let checked = match find_slot_ref_prop(node, "checked") {
            Some(slot) => {
                let camel = to_camel_case_first_lower(slot);
                validate_slot_or_field_name(&camel).ok()?;
                camel
            }
            None => "false".to_string(),
        };

        let label = if let Some(text) = find_string_prop(node, "label") {
            format!("\"{}\"", escape_swift_string(text))
        } else if let Some(slot) = find_slot_ref_prop(node, "label") {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel).ok()?;
            camel
        } else {
            "\"\"".to_string()
        };

        members.push(RadioMember {
            value,
            checked,
            label,
        });
    }

    Some((
        end,
        RadioGroupPlan {
            group,
            emit,
            members,
        },
    ))
}

fn node_prop_is_literal_false(node: &LayoutNode, name: &str) -> bool {
    node.props
        .iter()
        .any(|p| p.name == name && matches!(&p.value, LayoutPropValue::Keyword(v) if v == "false"))
}

/// The literal `group:` values this backend really does lower to a `Picker`.
///
/// The degradation reporter calls this, so what is *claimed* and what is
/// *emitted* come from the same predicate and cannot drift apart — the failure
/// mode being a report that says a group is handled natively when the emitted
/// source still contains two independent Toggles.
pub fn radio_groups_with_native_semantics(root: &LayoutNode) -> HashSet<String> {
    let mut groups = HashSet::new();
    collect_native_radio_groups(root, &mut groups);
    groups
}

fn collect_native_radio_groups(node: &LayoutNode, groups: &mut HashSet<String>) {
    let mut index = 0;
    while index < node.children.len() {
        if let Some((end, plan)) = plan_radio_group(&node.children, index) {
            groups.insert(plan.group);
            index = end;
            continue;
        }
        index += 1;
    }
    for child in &node.children {
        collect_native_radio_groups(child, groups);
    }
}

/// Lower a qualifying run of radios to one `Picker`.
fn emit_radio_group_picker(
    plan: &RadioGroupPlan,
    indent: usize,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 4);
    let mut out = String::new();

    writeln!(
        out,
        "{pad}// radio group: {}",
        escape_swift_string(&plan.group).replace(['\r', '\n'], " ")
    )
    .unwrap();

    // The selection reads the members' own `checked:` slots, so the host stays
    // the single source of truth. "" means nothing is selected, which Picker
    // renders as no active option rather than defaulting to the first.
    let mut getter = String::from("\"\"");
    for member in plan.members.iter().rev() {
        getter = format!(
            "{} ? \"{}\" : {}",
            member.checked,
            escape_swift_string(&member.value),
            getter
        );
    }

    let selection = match &plan.emit {
        Some(emit_name) => {
            let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
            validate_emit_name(&case_name)?;
            format!(
                "Binding(get: {{ {getter} }}, set: {{ newValue in dispatch(.{case_name}(value: newValue)) }})"
            )
        }
        // No `onSelect:` — the same read-only shape the Toggle path uses.
        None => format!(".constant({getter})"),
    };

    writeln!(out, "{pad}Picker(\"\", selection: {selection}) {{").unwrap();
    for member in &plan.members {
        writeln!(
            out,
            "{inner}Text({}).tag(\"{}\")",
            member.label,
            escape_swift_string(&member.value)
        )
        .unwrap();
    }
    writeln!(out, "{pad}}}").unwrap();
    // Without this the Picker reserves space for the empty title label.
    writeln!(out, "{pad}.labelsHidden()").unwrap();
    // Exclusivity is inherent to Picker on every platform; the radio *look*
    // is macOS-only, so ask for it only where it exists rather than failing
    // to compile on iOS.
    writeln!(out, "{pad}#if os(macOS)").unwrap();
    writeln!(out, "{pad}.pickerStyle(.radioGroup)").unwrap();
    writeln!(out, "{pad}#endif").unwrap();

    Ok(out)
}

/// Walk a flat list of sibling layout nodes at `indent`, with two
/// pieces of sibling-aware behaviour:
///
/// 1. An `If` node followed immediately by an `Else` is consumed as a
///    pair and lowered to a single `if cond { ... } else { ... }`
///    block (see [`emit_if_swift`]). The `Else` is then skipped on the
///    next iteration step.
/// 2. An `Else` that does *not* immediately follow an `If` is an
///    orphan; the moslayout analyzer rejects this, but we render a
///    Swift comment so the generated file still compiles.
///
/// Everything else delegates to [`emit_view_tree`].
fn emit_children(
    children: &[LayoutNode],
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
    // The threaded column-width Swift expression to inject into each
    // DIRECT child's modifier chain.  `Some` only on the body-children
    // dispatch of a width-threading HostTable cell `For`; `None`
    // everywhere else (the common case).  `If`/`Else` control-flow
    // children cannot carry a frame, so the injection only applies to
    // the plain-view dispatch below.
    injected_width: Option<&str>,
) -> Result<String, PipelineEmitError> {
    let mut out = String::new();
    let mut i = 0;
    while i < children.len() {
        let child = &children[i];
        if child.tag == "If" {
            // Peek: if the next sibling is `Else`, consume both into a
            // paired emission and advance past the Else.
            let else_node = children.get(i + 1).filter(|n| n.tag == "Else");
            out.push_str(&emit_if_swift(
                child,
                else_node,
                indent,
                part_styles,
                emits,
                table_ctx,
                for_payload,
            )?);
            i += if else_node.is_some() { 2 } else { 1 };
            continue;
        }
        if child.tag == "HostRadio" {
            // Sibling-level: a Picker replaces the whole run, so this has to
            // happen where the siblings are visible. Non-qualifying radios
            // fall through to the per-node Toggle below.
            if let Some((end, plan)) = plan_radio_group(children, i) {
                out.push_str(&emit_radio_group_picker(&plan, indent)?);
                i = end;
                continue;
            }
        }
        if child.tag == "Else" {
            // Reached only when an `Else` did NOT immediately follow an
            // `If`; emit a documenting comment instead of crashing.
            out.push_str(&format!("{}// orphan Else — ignored\n", " ".repeat(indent)));
            i += 1;
            continue;
        }
        out.push_str(&emit_view_tree(
            child,
            indent,
            part_styles,
            emits,
            table_ctx,
            for_payload,
            injected_width,
        )?);
        i += 1;
    }
    Ok(out)
}

/// Build the SwiftUI expression for a `Text` node's content.
///
/// Four cases (mirrors React backend `jsx_text_content`):
///
/// 1. `Text { content: "literal"; }` → `Text("literal")` with quotes
///    escaped per Swift string-literal rules.
/// 2. `Text { content: @slot; }` → `_mosaicText(slotName)` referencing the
///    let property through one concrete, verbatim-text helper.
/// 3. `Text ( content: row )` — a bare NAME → `_mosaicText(row)`, the
///    variable's *value*, never the text `"row"` (see the arm below).
/// 4. `Text { }` → `Text("")` placeholder.
///
/// A bare NAME whose camelCased spelling is not a plain Swift identifier
/// is refused with [`PipelineEmitError::UnsafeSlotName`], as every other
/// SwiftUI prop that reads a bare NAME already does.
fn swift_text_expression(
    node: &LayoutNode,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    for prop in &node.props {
        if prop.name == "content" {
            match &prop.value {
                LayoutPropValue::String(s) => {
                    return Ok(format!("Text(\"{}\")", escape_swift_string(s)));
                }
                LayoutPropValue::SlotRef(slot) => {
                    return Ok(format!("_mosaicText({})", to_camel_case_first_lower(slot)));
                }
                LayoutPropValue::Keyword(name) => {
                    // A bare NAME is a variable, not a string. UI29 §3.3's
                    // `name_ref ::= NAME` is the For-bound name, so in
                    //
                    //     For ( each: slot: rows, as: row ) {
                    //       Text ( content: row )
                    //     }
                    //
                    // each label must show the row's value. This arm used to
                    // quote the NAME, so every row read the literal word
                    // `row` on SwiftUI while React (`{row}`), HTML
                    // (`{{row}}`) and XAML (`{x:Bind Row}`) showed the value.
                    //
                    // Swift's own lexical scoping then gives UI29 §3.4's
                    // "For wins": the ForEach closure parameter `row`
                    // shadows a component property of the same name, and
                    // outside any loop the NAME reads the component's own
                    // slot property, exactly as React's destructured prop
                    // does. A NAME bound by neither fails to compile, as it
                    // does on React, rather than shipping its own spelling
                    // as a label. `_mosaicText` takes `Any`, so a loop
                    // element of any type still renders.
                    //
                    //   authored                 emitted
                    //   ------------------------ ------------------------
                    //   content: row             _mosaicText(row)
                    //   content: row-item        _mosaicText(rowItem)
                    //   content: display-name    _mosaicText(displayName)
                    let binding = to_camel_case_first_lower(name);
                    validate_slot_or_field_name(&binding)
                        .map_err(PipelineEmitError::UnsafeSlotName)?;
                    return Ok(format!("_mosaicText({binding})"));
                }
                LayoutPropValue::Number(n) => {
                    // Stringified numbers — SwiftUI's `Text(_:)` accepts
                    // numerics but only via specific initialisers, so wrap
                    // as a string literal for the broadest match.
                    return Ok(format!("Text(\"{n}\")"));
                }
                LayoutPropValue::EmitRef(_) => {
                    // Emit refs are not valid for Text content; fall through
                    // to the empty placeholder.
                }
                LayoutPropValue::Expr(text) => {
                    // U29-G3 expression-valued content + UI29 §3.4 scope
                    // (PR #4398) — the Expr text is the literal Swift
                    // expression to evaluate in the surrounding For-loop
                    // closure's lexical scope. mosaic-pkg-grid v0.2.0's
                    // `Text ( content: ( v ) )` shape becomes `Text(v)`
                    // (where `v` is the inner ForEach binding); the host
                    // gets the live cell text inside every body cell
                    // instead of the empty placeholder this branch used
                    // to emit before §3.4 made the scope rules explicit.
                    return Ok(format!(
                        "_mosaicText({})",
                        swift_collection_index_expr(text, for_payload)
                    ));
                }
            }
        }
    }
    Ok("Text(\"\")".to_string())
}

/// Lower the portable Text accessible-name subset. String labels stay
/// verbatim and slot labels use the same Any-to-Text helper as content.
fn swift_accessibility_label(node: &LayoutNode) -> Option<String> {
    swift_accessibility_label_for(node, None)
}

fn swift_accessibility_label_for(
    node: &LayoutNode,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Option<String> {
    match find_prop_value(node, "a11y-label")? {
        LayoutPropValue::String(label) => Some(format!(
            "Text(verbatim: \"{}\")",
            escape_swift_string(label)
        )),
        LayoutPropValue::SlotRef(name) | LayoutPropValue::Keyword(name) => {
            Some(format!("_mosaicText({})", to_camel_case_first_lower(name)))
        }
        LayoutPropValue::Expr(expression) => Some(format!(
            "_mosaicText({})",
            swift_collection_index_expr(expression.trim(), for_payload)
        )),
        LayoutPropValue::Number(number) => Some(format!("Text(verbatim: \"{number}\")")),
        _ => None,
    }
}

fn swift_collection_index_expr(
    expression: &str,
    for_payload: Option<ForPayloadScope<'_>>,
) -> String {
    let Some(index) = for_payload.and_then(|scope| scope.index) else {
        return expression.to_string();
    };
    let replacement = format!("[_swiftIdx{index}]");
    let mut lowered = expression.to_string();
    for authored in [
        format!("[{index}]"),
        format!("[ {index}]"),
        format!("[{index} ]"),
        format!("[ {index} ]"),
    ] {
        lowered = lowered.replace(&authored, &replacement);
    }
    lowered
}

// =====================================================================
// UI29 kernel partial — HostInput / HostButton emitters
// =====================================================================

/// The `.disabled(...)` modifier for a text field, shared by `HostInput`'s
/// `TextField` and the legacy multiline `TextEditor`.
///
/// UI58: `disabled` is checked first. SwiftUI has no read-only text field, so
/// `read-only` ALSO lowers to `.disabled(...)` — it over-restricts, stopping
/// focus when the author asked only that the field not be edited (UI58 §4.3).
fn text_field_disabled_modifier(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    for prop in ["disabled", "read-only"] {
        if let Some(slot) = find_slot_ref_prop(node, prop) {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            return Ok(Some(format!(".disabled({camel})")));
        }
        if let Some(kw) = find_keyword_prop(node, prop) {
            if kw == "true" || kw == "false" {
                return Ok(Some(format!(".disabled({kw})")));
            }
        }
    }
    Ok(None)
}

/// The event case a text field's `onCommit` dispatches, shared by the
/// single-line `.onSubmit` and the multi-line commit chord so both carry the
/// same payload: a void emit dispatches its bare case, and the canonical
/// one-text-parameter commit carries the field's bound value under the
/// authored label.
fn text_commit_case_call(
    emits: &[EmitDecl],
    emit_name: &str,
    value_expr: &str,
) -> Result<String, PipelineEmitError> {
    let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
    validate_emit_name(&case_name)?;
    Ok(emits
        .iter()
        .find(|emit| emit.name == emit_name)
        .and_then(|emit| match emit.params.as_slice() {
            [] => Some(format!(".{case_name}")),
            [param] if param.r#type == EmitPayloadType::Text => {
                let label = to_camel_case_first_lower(&param.name);
                Some(format!(".{case_name}({label}: {value_expr})"))
            }
            _ => None,
        })
        .unwrap_or_else(|| format!(".{case_name}")))
}

/// Does any text area commit (UI25 §4)? Gates [`COMMIT_CHORD_HELPER_SWIFT`].
fn layout_has_multiline_commit(node: &LayoutNode) -> bool {
    (matches!(node.tag.as_str(), "HostInput" | "Input")
        && find_keyword_prop(node, "multiline") == Some("true")
        && find_emit_ref_prop(node, "onCommit").is_some())
        || node.children.iter().any(layout_has_multiline_commit)
}

/// A text field's `placeholder`, as it reaches SwiftUI.
///
/// | authored form          | `TextField` title / `TextEditor` overlay                  |
/// |------------------------|-----------------------------------------------------------|
/// | `placeholder : "Text"` | `"Text"` / `Text("Text")` (a `LocalizedStringKey`, as before) |
/// | `placeholder : 3`      | `"3"` / `Text("3")`                                       |
/// | `placeholder : slot: s`| `String(describing: s)` / `Text(verbatim: …)`             |
/// | `placeholder : item`   | `String(describing: item)` (a `For` binding)              |
/// | `placeholder : ( e )`  | `String(describing: ( e ))`                               |
///
/// `String(describing:)` makes the bound forms a `String` whatever the slot
/// or binding's Swift type is, which is what `TextField`'s
/// `StringProtocol` title and `Text(verbatim:)` take. This read string
/// literals only, so every bound placeholder was dropped without a report.
enum SwiftPlaceholder {
    /// A Swift string literal, quotes included.
    Literal(String),
    /// A Swift expression of type `String`.
    Bound(String),
}

impl SwiftPlaceholder {
    /// The first argument of `TextField(_:text:)`.
    fn title(&self) -> String {
        match self {
            SwiftPlaceholder::Literal(literal) => literal.clone(),
            SwiftPlaceholder::Bound(expr) => expr.clone(),
        }
    }

    /// The `Text` view a `TextEditor` overlays while its value is empty.
    fn text(&self) -> String {
        match self {
            SwiftPlaceholder::Literal(literal) => format!("Text({literal})"),
            SwiftPlaceholder::Bound(expr) => format!("Text(verbatim: {expr})"),
        }
    }

    /// The argument of `.accessibilityLabel(...)` when the placeholder
    /// names an otherwise unlabelled `TextEditor`.
    fn accessibility_label(&self) -> String {
        match self {
            SwiftPlaceholder::Literal(literal) => literal.clone(),
            SwiftPlaceholder::Bound(_) => self.text(),
        }
    }
}

/// Read a text field's `placeholder` (see [`SwiftPlaceholder`]). An empty
/// literal is no placeholder; a slot or binding name that is not a Swift
/// identifier is an `UnsafeSlotName` error, never spliced into the source.
fn swift_placeholder(node: &LayoutNode) -> Result<Option<SwiftPlaceholder>, PipelineEmitError> {
    Ok(match find_prop_value(node, "placeholder") {
        Some(LayoutPropValue::String(text)) if !text.is_empty() => Some(
            SwiftPlaceholder::Literal(format!("\"{}\"", escape_swift_string(text))),
        ),
        Some(LayoutPropValue::Number(number)) => {
            Some(SwiftPlaceholder::Literal(format!("\"{number}\"")))
        }
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Some(SwiftPlaceholder::Bound(format!("String(describing: {camel})")))
        }
        Some(LayoutPropValue::Expr(expr)) if !expr.trim().is_empty() => Some(
            SwiftPlaceholder::Bound(format!("String(describing: {})", expr.trim())),
        ),
        _ => None,
    })
}

/// Lower a multiline text field — `HostInput` or the legacy `Input` with
/// `multiline: true` — to a SwiftUI `TextEditor`.
///
/// | Moslayout prop        | SwiftUI surface                                        |
/// |-----------------------|--------------------------------------------------------|
/// | `value` + `onChange`  | `TextEditor(text: Binding(get:set:))`, as `TextField`   |
/// | `placeholder: "..."`  | a `Text` overlay shown while the value is empty         |
/// | `placeholder: slot: x`| the same overlay, `Text(verbatim: String(describing: x))` |
/// | `a11y-label`          | `.accessibilityLabel(...)` (placeholder as a fallback)  |
/// | `disabled`/`read-only`| `.disabled(...)`, shared with `TextField`               |
/// | `onCommit`            | `.modifier(_MosaicCommitChord { ... })`: Cmd/Ctrl+Return |
/// | `onCancel`            | `.onExitCommand` on macOS, as `TextField`               |
///
/// Return inserts a newline in a `TextEditor`, so `.onSubmit` never fires
/// there. UI25 §4's multi-line commit key is Cmd+Return on macOS and iPadOS
/// (Ctrl+Return is accepted too, as every other backend accepts both); see
/// [`COMMIT_CHORD_HELPER_SWIFT`].
fn emit_text_editor(
    node: &LayoutNode,
    indent: usize,
    emits: &[EmitDecl],
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let child_pad = " ".repeat(indent + 4);
    let placeholder = swift_placeholder(node)?;

    let value_expr = match node.props.iter().find(|p| p.name == "value") {
        Some(p) => match &p.value {
            LayoutPropValue::SlotRef(slot) => {
                let camel = to_camel_case_first_lower(slot);
                validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
                camel
            }
            LayoutPropValue::Expr(text) => text.clone(),
            LayoutPropValue::String(text) => format!("\"{}\"", escape_swift_string(text)),
            _ => "\"\"".to_string(),
        },
        None => "\"\"".to_string(),
    };

    let max_length = node.props.iter().find_map(|prop| {
        if prop.name == "max-length" {
            if let LayoutPropValue::Number(value) = &prop.value {
                return Some(value.max(0.0) as u64);
            }
        }
        None
    });

    let text_binding = match find_emit_ref_prop(node, "onChange") {
        Some(emit_name) if find_slot_ref_prop(node, "value").is_some() => {
            let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
            validate_emit_name(&case_name)?;
            let new_value = max_length
                .map(|limit| format!("String($0.prefix({limit}))"))
                .unwrap_or_else(|| "$0".to_string());
            format!(
                "Binding(get: {{ {value_expr} }}, set: {{ dispatch(.{case_name}(value: {new_value})) }})"
            )
        }
        _ => format!(".constant({value_expr})"),
    };

    let mut output = format!("{pad}ZStack(alignment: .topLeading) {{\n");
    if let Some(placeholder) = &placeholder {
        let overlay = placeholder.text();
        output.push_str(&format!(
            "{child_pad}if {value_expr}.isEmpty {{\n{child_pad}    {overlay}\n{child_pad}        .foregroundColor(.secondary)\n{child_pad}        .padding(.horizontal, 5)\n{child_pad}        .padding(.vertical, 8)\n{child_pad}        .allowsHitTesting(false)\n{child_pad}        .accessibilityHidden(true)\n{child_pad}}}\n"
        ));
    }
    output.push_str(&format!("{child_pad}TextEditor(text: {text_binding})"));
    // The authored `a11y-label` is the name (UI29); the placeholder is only a
    // fallback for an unlabelled editor. This path used to use the
    // placeholder unconditionally and drop the authored name (J3b-pre).
    if let Some(label) = swift_accessibility_label(node) {
        output.push_str(&format!(".accessibilityLabel({label})"));
    } else if let Some(placeholder) = &placeholder {
        output.push_str(&format!(".accessibilityLabel({})", placeholder.accessibility_label()));
    }
    if let Some(part_name) = &node.part_name {
        output.push_str(&format!(
            ".accessibilityIdentifier(\"{}\")",
            escape_swift_string(part_name)
        ));
    }
    // UI58 `disabled`, then the `read-only` approximation — the same order as
    // HostInput. This path read only `read-only`, so `disabled` was dropped.
    if let Some(modifier) = text_field_disabled_modifier(node)? {
        output.push_str(&modifier);
    }
    // Return is a line break in a `TextEditor` (#15930), so `onCommit` rides
    // the Cmd/Ctrl+Return chord instead, with the single-line payload rule.
    if let Some(emit_name) = find_emit_ref_prop(node, "onCommit") {
        let case_call = text_commit_case_call(emits, emit_name, &value_expr)?;
        output.push_str(&format!(
            ".modifier(_MosaicCommitChord {{ dispatch({case_call}) }})"
        ));
    }
    // Escape cancels, as on the single-line `TextField`; macOS-only, so it is
    // guarded exactly as there.
    if let Some(emit_name) = find_emit_ref_prop(node, "onCancel") {
        let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
        validate_emit_name(&case_name)?;
        output.push_str(&format!(
            "\n{child_pad}#if os(macOS)\n{child_pad}.onExitCommand {{ dispatch(.{case_name}) }}\n{child_pad}#endif"
        ));
    }
    output.push_str(&format!("\n{pad}}}\n"));
    Ok(output)
}

/// Lower a UI29 `HostInput` node to a SwiftUI `TextField`.
///
/// ## Property handling
///
/// | Moslayout prop                | SwiftUI surface                                 |
/// |-------------------------------|-------------------------------------------------|
/// | `placeholder: "..."`          | First arg of `TextField("placeholder", ...)`    |
/// | `placeholder: slot: x`        | `TextField(String(describing: x), ...)`         |
/// | `value: slot: x`              | `text: .constant(x)` (see binding nuance below) |
/// | `read-only: slot: x`          | `.disabled(x)` modifier                         |
/// | `read-only: true` / `false`   | `.disabled(true)` / `.disabled(false)` modifier |
/// | `onChange: emit: onE`         | `.onChange(of: x) { dispatch(.e(value: x)) }`   |
/// | `onCommit: emit: onE`         | `.onSubmit { dispatch(.e(value: x)) }`          |
/// | `onCancel: emit: onE`         | `.onExitCommand { dispatch(.e) }` (macOS only)  |
///
/// ## Binding nuance — why `.constant(value)`
///
/// SwiftUI `TextField` requires `text: Binding<String>`. Mosaic components
/// receive slots as `let` properties, which cannot be the target of a
/// `Binding`. Two options exist:
///
/// 1. Wrap the slot in `.constant(value)` and accept that inline typing
///    will not echo back into the bound `let` — the host must push new
///    text back through `dispatch(.change(value: ...))`. This matches
///    UI24's dispatch-driven flux pattern.
/// 2. Wrap the body in a local `@State` buffer that proxies the slot.
///    More complex generated code; deferred to a follow-up PR.
///
/// This emitter ships option (1). The `onSubmit` path still carries the
/// (unchanged) `value` slot as a payload so the host can observe Enter
/// presses; a future `@State`-proxy lowering will swap in real
/// per-keystroke `value` payloads.
///
/// ## `onCancel` platform note
///
/// SwiftUI's `.onExitCommand` modifier is **macOS-only** (it observes
/// the Escape key via the AppKit responder chain). The same callsite on
/// iOS / iPadOS will compile but never fire; document this in the
/// crate's README as a known limitation.
fn emit_host_input(
    node: &LayoutNode,
    indent: usize,
    emits: &[EmitDecl],
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // First arg: the title — the placeholder, literal or bound (see
    // `swift_placeholder`), or `""` when there is none.
    let placeholder_arg = swift_placeholder(node)?
        .map(|placeholder| placeholder.title())
        .unwrap_or_else(|| "\"\"".to_string());

    // `value: slot: x` -> `text: .constant(x)`. If `value` is an Expr
    // (e.g. `value: ( v )` where `v` is a For-loop binding from the
    // mosaic-pkg-grid v0.2.0 Cell composition), pass the expression
    // text verbatim into `.constant(...)` — Swift evaluates it in the
    // surrounding closure's lexical scope. If no `value` is bound,
    // synthesise `.constant("")` so the file still type-checks.
    let value_expr = match node.props.iter().find(|p| p.name == "value") {
        Some(p) => match &p.value {
            LayoutPropValue::SlotRef(slot) => {
                let camel = to_camel_case_first_lower(slot);
                validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
                camel
            }
            LayoutPropValue::Expr(text) => text.clone(),
            _ => "\"\"".to_string(),
        },
        None => "\"\"".to_string(),
    };

    // Is this input EDITABLE? An input is editable when it has both an
    // `onChange` emit handler and a bound `value` slot. For an editable input
    // we synthesise a real two-way `Binding` whose setter dispatches the change
    // on every keystroke (the same pattern the `Toggle` lowering uses), so the
    // `TextField` can actually be typed into. Without an `onChange` handler
    // there is nowhere to write edits back to, so we keep the read-only
    // `.constant(...)` form (a label-like display).
    let editable_case = match find_emit_ref_prop(node, "onChange") {
        Some(emit_name) if find_slot_ref_prop(node, "value").is_some() => {
            let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
            validate_emit_name(&case_name)?;
            Some(case_name)
        }
        _ => None,
    };

    // `text:` binding — a writable `Binding(get:set:)` for editable inputs
    // (setter dispatches the `onChange` event with the new value `$0`), or the
    // read-only `.constant(...)` otherwise.
    let text_binding = match &editable_case {
        Some(case_name) => format!(
            "Binding(get: {{ {value_expr} }}, set: {{ dispatch(.{case_name}(value: $0)) }})"
        ),
        None => format!(".constant({value_expr})"),
    };

    // The opening `TextField` expression.
    let mut line = format!("{pad}TextField({placeholder_arg}, text: {text_binding})");

    // Keep the author-owned MLL part identity on the native control. This is
    // the stable cross-platform handle for accessibility and interaction
    // acceptance; hosts do not need to invent a parallel AppKit control tree.
    if let Some(part_name) = &node.part_name {
        line.push_str(&format!(
            ".accessibilityIdentifier(\"{}\")",
            escape_swift_string(part_name)
        ));
    }
    if let Some(label) = swift_accessibility_label(node) {
        line.push_str(&format!(".accessibilityLabel({label})"));
    }

    // Modifier chain. We deliberately keep each modifier on the same
    // line — Swift accepts chained modifiers without line breaks, and
    // the generated source stays compact and grep-friendly.

    // UI58 — a real `disabled` prop. SwiftUI has no read-only TextField, so
    // `read-only` below ALSO lowers to `.disabled(...)`: it over-restricts,
    // stopping focus when the author asked only that the field not be edited
    // (UI58 §4.3). `disabled` is checked first so a component that means
    // disabled says so, and only the genuinely-read-only case approximates.
    if let Some(modifier) = text_field_disabled_modifier(node)? {
        line.push_str(&modifier);
    }

    // The `onChange` handler is wired through the `text:` binding's setter
    // above (it dispatches the event with the new value on every keystroke),
    // so there is no separate `.onChange(of:)` modifier here. Emitting one in
    // addition would feed back: the setter dispatches -> the host updates the
    // bound slot -> `.onChange(of:)` fires -> dispatches again.

    // SwiftUI fires `onSubmit` when the user presses Enter / Return.
    // Preserve the interface contract: void emits dispatch a void enum case,
    // while the canonical one-text-field commit event carries the input's
    // current bound value under the authored parameter label.
    if let Some(emit_name) = find_emit_ref_prop(node, "onCommit") {
        let case_call = text_commit_case_call(emits, emit_name, &value_expr)?;
        line.push_str(&format!(".onSubmit {{ dispatch({case_call}) }}"));
    }

    // `.onExitCommand { dispatch(.e) }` — macOS Escape-key handler.
    //
    // `.onExitCommand` is a macOS-only modifier (it observes the
    // Escape key via the AppKit responder chain).  Emitting it
    // unconditionally breaks iOS / iPadOS / tvOS / watchOS builds
    // with "value of type ... has no member 'onExitCommand'".  We
    // wrap it in a `#if os(macOS)` compile-time guard so the same
    // generated file targets the whole Apple platform fleet.
    //
    // To keep the rest of the chain readable, we close the current
    // chain line, emit the guarded modifier on its own block, and
    // open a no-op continuation if any further chained modifiers
    // get added in the future.  Today `onCancel` is the last
    // modifier we emit, so the trailing newline pattern just
    // closes the expression.
    if let Some(emit_name) = find_emit_ref_prop(node, "onCancel") {
        let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
        validate_emit_name(&case_name)?;
        line.push('\n');
        line.push_str(&format!("{pad}    #if os(macOS)\n"));
        line.push_str(&format!(
            "{pad}    .onExitCommand {{ dispatch(.{case_name}) }}\n"
        ));
        line.push_str(&format!("{pad}    #endif"));
    }

    line.push('\n');
    Ok(line)
}

/// Lower a UI29 `HostButton` node to a SwiftUI `Button`.
///
/// ## Property handling
///
/// | Moslayout prop          | SwiftUI surface                                 |
/// |-------------------------|-------------------------------------------------|
/// | `label: "..."`          | `Text("...")` inside the label closure          |
/// | `label: slot: x`        | `Text(x)` inside the label closure              |
/// | `label: item`           | `Text(item)` for a scoped `For` binding         |
/// | `disabled: slot: x`     | `.disabled(x)` modifier                         |
/// | `disabled: true`/`false`| `.disabled(true)` / `.disabled(false)`          |
/// | `onTap: emit: onE`      | `action: { dispatch(.e) }`                      |
/// | `onClick: emit: onE`    | same, with single row payloads when declared    |
///
/// ## Generated shape
///
/// ```swift
/// _mosaicButton(label, action: { dispatch(.tap) })
///     .disabled(disabled)
/// ```
///
/// If no click/tap emit is bound the action closure is `{ }` (a no-op);
/// the file still compiles and the button is effectively decorative.
/// HostButton's accessible name. Unlike [`swift_accessibility_label_for`],
/// a name that is not a literal can be empty at run time, and
/// `.accessibilityLabel(Text(""))` would *replace* the visible label, so
/// dynamic names go through `_mosaicA11yName`, which falls back to the
/// button's own label (#15427). A literal `""` is treated as no name.
fn host_button_accessibility_label(
    node: &LayoutNode,
    label_expr: &str,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Option<String> {
    match find_prop_value(node, "a11y-label")? {
        LayoutPropValue::String(label) if label.is_empty() => None,
        LayoutPropValue::SlotRef(name) | LayoutPropValue::Keyword(name) => Some(format!(
            "_mosaicA11yName({}, fallback: {label_expr})",
            to_camel_case_first_lower(name)
        )),
        LayoutPropValue::Expr(expression) => Some(format!(
            "_mosaicA11yName({}, fallback: {label_expr})",
            swift_collection_index_expr(expression.trim(), for_payload)
        )),
        _ => swift_accessibility_label_for(node, for_payload),
    }
}

fn emit_host_button(
    node: &LayoutNode,
    indent: usize,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    // Action closure body.
    let action_body =
        match find_emit_ref_prop(node, "onClick").or_else(|| find_emit_ref_prop(node, "onTap")) {
            Some(emit_name) => {
                let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
                validate_emit_name(&case_name)?;
                let args = emits
                    .iter()
                    .find(|e| e.name == *emit_name)
                    .map(|e| host_button_event_args(e, for_payload))
                    .transpose()?
                    .unwrap_or_default();
                if args.is_empty() {
                    format!("dispatch(.{case_name})")
                } else {
                    format!("dispatch(.{case_name}({args}))")
                }
            }
            None => String::new(),
        };

    // Label value. The generated `_mosaicButton` helper turns this into a
    // concrete `AnyView`, keeping Button's generic label inference out of
    // deeply nested result-builder expressions in complete applications.
    let label_expr = match find_prop_value(node, "label") {
        Some(LayoutPropValue::String(s)) => format!("\"{}\"", escape_swift_string(s)),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            camel
        }
        Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            camel
        }
        Some(LayoutPropValue::Expr(text)) => text.trim().to_string(),
        _ => "\"\"".to_string(),
    };

    let mut out = String::new();
    let action = if action_body.is_empty() {
        "{ }".to_string()
    } else {
        format!("{{ {action_body} }}")
    };

    let mut closing = format!("{pad}_mosaicButton({label_expr}, action: {action})");
    if let Some(part_name) = &node.part_name {
        closing.push_str(&format!(
            ".accessibilityIdentifier(\"{}\")",
            escape_swift_string(part_name)
        ));
    }
    if let Some(label) = host_button_accessibility_label(node, &label_expr, for_payload) {
        closing.push_str(&format!(".accessibilityLabel({label})"));
    }
    // UI86: the application-owned selected state, after the name so both
    // apply. `_mosaicSelectedTraits` keeps a `Bool ? .isSelected : []`
    // ternary out of the result builder, where it slows type checking.
    if let Some(selected) = host_button_selected_expr(node, for_payload)? {
        closing.push_str(&format!(
            ".accessibilityAddTraits(_mosaicSelectedTraits({selected}))"
        ));
    }
    if let Some(slot) = find_slot_ref_prop(node, "disabled") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        closing.push_str(&format!(".disabled({camel})"));
    } else if let Some(kw) = find_keyword_prop(node, "disabled") {
        if kw == "true" || kw == "false" {
            closing.push_str(&format!(".disabled({kw})"));
        }
    }
    closing.push('\n');
    out.push_str(&closing);

    Ok(out)
}

/// The Swift `Bool` for a `HostButton`'s `selected:` (UI86), or `None` when
/// the prop is absent or has a shape that is not a state.
///
/// | authored                | Swift                                   |
/// |-------------------------|-----------------------------------------|
/// | `true` / `false`        | the literal                             |
/// | `slot: s` / loop `item` | `_mosaicTruthy(s)`                      |
/// | boolean expression      | the expression, indices rewritten       |
/// | other expression        | `_mosaicTruthy(expression)`             |
/// | string, number, absent  | `None` (reported by the artifact builder) |
///
/// [`host_button_selected_is_native`] asks this same function, so what the
/// package build reports cannot drift from what is emitted.
fn host_button_selected_expr(
    node: &LayoutNode,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<Option<String>, PipelineEmitError> {
    match find_prop_value(node, "selected") {
        Some(LayoutPropValue::Keyword(value)) if value == "true" || value == "false" => {
            Ok(Some(value.clone()))
        }
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let field = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(format!("_mosaicTruthy({field})")))
        }
        Some(LayoutPropValue::Expr(expression)) if !expression.trim().is_empty() => {
            let lowered = swift_collection_index_expr(expression.trim(), for_payload);
            if swift_expression_is_boolean(expression) {
                Ok(Some(lowered))
            } else {
                Ok(Some(format!("_mosaicTruthy({lowered})")))
            }
        }
        _ => Ok(None),
    }
}

/// Whether a `HostButton`'s authored `selected:` reaches the native
/// `.isSelected` trait. The artifact builder reports
/// `accessibility.button-selected-unsupported` when it does not.
pub fn host_button_selected_is_native(node: &LayoutNode) -> bool {
    matches!(host_button_selected_expr(node, None), Ok(Some(_)))
}

fn layout_has_button_selected(node: &LayoutNode) -> bool {
    (node.tag == "HostButton" && host_button_selected_is_native(node))
        || node.children.iter().any(layout_has_button_selected)
}

// =====================================================================
// UI29-2 kernel — HostCheckbox and HostRadio emitters
// =====================================================================

/// Lower a UI29-2 `HostCheckbox` node to a SwiftUI `Toggle`.
///
/// ## Property handling
///
/// | Moslayout prop          | SwiftUI surface                                          |
/// |---|---|
/// | `checked: slot: c`      | `isOn:` reads `c`, writes through `dispatch` (if onToggle)|
/// | `disabled: slot: d`     | `.disabled(d)` trailing modifier                         |
/// | `disabled: true`/`false`| `.disabled(true)` / `.disabled(false)` literal           |
/// | `label: "..."`          | `Toggle("...", isOn: …)` — string label argument         |
/// | `label: slot: x`        | `Toggle(x, isOn: …)` — slot label argument               |
/// | `onToggle: emit: onX`   | `Binding(get:set:)` form whose setter dispatches         |
///
/// ## Binding pattern
///
/// SwiftUI's `Toggle` expects a `Binding<Bool>`. Mosaic slots are read-
/// only `let`s, so we synthesise the binding with a `Binding(get:set:)`
/// closure pair:
///
/// ```swift
/// Toggle("label", isOn: Binding(
///     get: { isChecked },
///     set: { newValue in dispatch(.toggle(checked: newValue)) }
/// ))
/// ```
///
/// When `onToggle` is unbound we fall back to `.constant(checked)` so
/// the generated source still type-checks; the toggle then becomes
/// effectively read-only (user taps have no effect — the host has no
/// way to learn about them).
///
/// ## Indeterminate (`#13006`)
///
/// SwiftUI's `Toggle` has no tri-state visual, so when `indeterminate:`
/// is authored the emitter swaps the whole primitive for a manually
/// drawn mixed-checkbox: a `Button` wrapping an SF Symbol
/// (`minus.square.fill` / `checkmark.square.fill` / `square`) plus the
/// label, with `.buttonStyle(.plain)` so it doesn't pick up platform
/// button chrome. `Button` (unlike a bare `Image` + `.onTapGesture`)
/// correctly respects a trailing `.disabled(...)` modifier. See
/// `checkbox_indeterminate_expr` for how the condition is derived, and
/// `emit_host_checkbox_mixed` for the swapped-primitive emission.
fn emit_host_checkbox(
    node: &LayoutNode,
    indent: usize,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // Resolve `checked:`. A slot keeps its bare name (a Bool slot). Inside a
    // `For` the state is usually a row expression such as `row[4]`, a "1"/""
    // text marker, so a loop binding or expression is read by truthiness
    // (UI29-2 §2.1). Missing falls back to a `false` constant so the file
    // compiles.
    let checked_expr: String = match find_prop_value(node, "checked") {
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            camel
        }
        Some(LayoutPropValue::Keyword(k)) if k == "true" || k == "false" => k.clone(),
        Some(LayoutPropValue::Keyword(binding)) => {
            let camel = to_camel_case_first_lower(binding);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!("_mosaicTruthy({camel})")
        }
        Some(LayoutPropValue::Expr(expression)) if !expression.trim().is_empty() => format!(
            "_mosaicTruthy({})",
            swift_collection_index_expr(expression.trim(), for_payload)
        ),
        _ => "false".to_string(),
    };

    // Label argument — first positional argument to Toggle. String
    // literal → `"..."`; slot ref or loop binding → bare identifier (SwiftUI
    // accepts any `StringProtocol`); a row expression → the expression with
    // its loop index rewritten; missing → empty string literal.
    let label_arg: String = match find_prop_value(node, "label") {
        Some(LayoutPropValue::String(s)) => format!("\"{}\"", escape_swift_string(s)),
        Some(LayoutPropValue::SlotRef(name)) | Some(LayoutPropValue::Keyword(name)) => {
            let camel = to_camel_case_first_lower(name);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            camel
        }
        Some(LayoutPropValue::Expr(expression)) if !expression.trim().is_empty() => {
            swift_collection_index_expr(expression.trim(), for_payload)
        }
        _ => "\"\"".to_string(),
    };

    let mod_pad = " ".repeat(indent + 4);
    let disabled_modifier: Option<String> = if let Some(slot) = find_slot_ref_prop(node, "disabled")
    {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        Some(format!("{mod_pad}.disabled({camel})\n"))
    } else if let Some(kw) = find_keyword_prop(node, "disabled") {
        if kw == "true" || kw == "false" {
            Some(format!("{mod_pad}.disabled({kw})\n"))
        } else {
            None
        }
    } else {
        None
    };

    if let Some(indeterminate_cond) = checkbox_indeterminate_expr(node)? {
        let new_value_expr = format!("{indeterminate_cond} ? true : !{checked_expr}");
        let action_body = match find_emit_ref_prop(node, "onToggle") {
            Some(emit_name) => {
                checkbox_toggle_dispatch(emit_name, emits, for_payload, &new_value_expr)?
            }
            None => "()".to_string(),
        };
        return emit_host_checkbox_mixed(
            indent,
            &checked_expr,
            &label_arg,
            &indeterminate_cond,
            &action_body,
            disabled_modifier.as_deref(),
        );
    }

    // Binding form. With onToggle: a Binding(get:set:) whose setter
    // dispatches. Without: a .constant() that makes the toggle read-only but
    // still type-checks.
    let binding_expr: String = match find_emit_ref_prop(node, "onToggle") {
        Some(emit_name) => {
            let dispatch = checkbox_toggle_dispatch(emit_name, emits, for_payload, "newValue")?;
            let parameter = if dispatch.contains("newValue") { "newValue" } else { "_" };
            format!("Binding(get: {{ {checked_expr} }}, set: {{ {parameter} in {dispatch} }})")
        }
        None => format!(".constant({checked_expr})"),
    };

    let mut out = String::new();
    writeln!(out, "{pad}Toggle({label_arg}, isOn: {binding_expr})").unwrap();
    if let Some(modifier) = disabled_modifier {
        out.push_str(&modifier);
    }

    Ok(out)
}

/// The `dispatch(...)` a `HostCheckbox`'s `onToggle` runs (UI29-2 §2.1.1).
///
/// | target emit              | dispatched                              |
/// |--------------------------|-----------------------------------------|
/// | `onX ;`                  | `.x`                                    |
/// | `onX ( index : number )` | `.x(index: i)`, the `For`'s row index   |
/// | anything else            | `.x(checked: <new_checked>)`            |
///
/// The index form reuses `HostButton`'s payload builder, so a checkbox in a
/// list names its row exactly as a button there would; the toggle alone
/// cannot say which row changed.
fn checkbox_toggle_dispatch(
    emit_name: &str,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
    new_checked: &str,
) -> Result<String, PipelineEmitError> {
    let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
    validate_emit_name(&case_name)?;
    let emit = emits.iter().find(|e| e.name == emit_name);
    match emit.map(|e| e.params.as_slice()) {
        Some([]) => Ok(format!("dispatch(.{case_name})")),
        Some([param]) if param.r#type == EmitPayloadType::Number => {
            let args = host_button_event_args(emit.expect("matched above"), for_payload)?;
            Ok(format!("dispatch(.{case_name}({args}))"))
        }
        Some(_) | None => Ok(format!("dispatch(.{case_name}(checked: {new_checked}))")),
    }
}

/// Whether `indeterminate:` is authored in a form the emitter can act
/// on, and if so, the Swift boolean expression that is `true` while the
/// checkbox should render mixed. Mirrors XAML's `IsThreeState`
/// treatment (`mosaic-emit-xaml`'s `emit_host_checkbox`): a `SlotRef`
/// or `Expr` value can't be evaluated at compile time, so its *presence*
/// unconditionally routes to the mixed-capable primitive — the actual
/// runtime value decides whether the mixed glyph is shown. A literal
/// `Keyword("false")` (or absence) means "never mixed," so the caller
/// keeps the plain two-state `Toggle`.
fn checkbox_indeterminate_expr(node: &LayoutNode) -> Result<Option<String>, PipelineEmitError> {
    match find_prop_value(node, "indeterminate") {
        Some(LayoutPropValue::Keyword(k)) if k == "true" => Ok(Some("true".to_string())),
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(camel))
        }
        Some(LayoutPropValue::Expr(expr)) => Ok(Some(format!("({expr})"))),
        Some(LayoutPropValue::Keyword(_))
        | Some(LayoutPropValue::String(_))
        | Some(LayoutPropValue::Number(_))
        | Some(LayoutPropValue::EmitRef(_))
        | None => Ok(None),
    }
}

/// The mixed-capable `HostCheckbox` primitive, used whenever
/// `indeterminate:` is authored (see `checkbox_indeterminate_expr`).
///
/// ```swift
/// Button(action: {
///     dispatch(.toggle(checked: isMixed ? true : !isChecked))
/// }) {
///     HStack {
///         Image(systemName: isMixed ? "minus.square.fill" : (isChecked ? "checkmark.square.fill" : "square"))
///         Text("label")
///     }
/// }
/// .buttonStyle(.plain)
/// .disabled(isDisabled)
/// ```
///
/// Tapping always resolves *out of* mixed: a mixed checkbox becomes
/// fully checked, a checked one becomes unchecked, an unchecked one
/// becomes checked — the same "toggle away from indeterminate" rule
/// `mosaic-emit-compose`'s `TriStateCheckbox` lowering uses. Without
/// `onToggle` bound, the action is a no-op (matching the plain
/// `Toggle` path's `.constant()` fallback — the control renders but
/// taps have no effect).
fn emit_host_checkbox_mixed(
    indent: usize,
    checked_expr: &str,
    label_arg: &str,
    indeterminate_cond: &str,
    action_body: &str,
    disabled_modifier: Option<&str>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let inner_pad = " ".repeat(indent + 4);
    let content_pad = " ".repeat(indent + 8);
    let mod_pad = " ".repeat(indent + 4);

    let mut out = String::new();
    writeln!(out, "{pad}Button(action: {{ {action_body} }}) {{").unwrap();
    writeln!(out, "{inner_pad}HStack {{").unwrap();
    writeln!(
        out,
        "{content_pad}Image(systemName: {indeterminate_cond} ? \"minus.square.fill\" : ({checked_expr} ? \"checkmark.square.fill\" : \"square\"))"
    )
    .unwrap();
    writeln!(out, "{content_pad}Text({label_arg})").unwrap();
    writeln!(out, "{inner_pad}}}").unwrap();
    writeln!(out, "{pad}}}").unwrap();
    writeln!(out, "{mod_pad}.buttonStyle(.plain)").unwrap();
    if let Some(modifier) = disabled_modifier {
        out.push_str(modifier);
    }

    Ok(out)
}

/// Lower a UI29-2 `HostRadio` node to a SwiftUI `Toggle`.
///
/// ## Why also a `Toggle`?
///
/// SwiftUI exposes the canonical macOS radio-group via `Picker` with
/// `.pickerStyle(.radioGroup)`, but that is a *multi-option* primitive
/// driven from a single selection state — not a standalone radio
/// button. UI29-2 §2.2 keeps each `HostRadio` as a standalone primitive
/// in v1 (the proper `RadioGroup` userland composition is reserved for
/// UI29-2.1), so the SwiftUI lowering uses `Toggle` for visual parity
/// with `HostCheckbox` and surfaces the radio semantics through the
/// emit payload: `onSelect` carries the radio's `value:` string.
///
/// ## Property handling
///
/// | Moslayout prop          | SwiftUI surface                                          |
/// |---|---|
/// | `checked: slot: c`      | `isOn:` reads `c`                                        |
/// | `group: "..."` / `slot:`| recorded in source as a `// group: ...` comment for now  |
/// | `value: "..." `         | dispatched payload literal in onSelect closure           |
/// | `value: slot: v`        | dispatched payload reads `v` at dispatch time            |
/// | `disabled: slot|bool`   | `.disabled(...)` modifier                                |
/// | `label: ...`            | `Toggle(label, isOn: …)` argument                        |
/// | `onSelect: emit: onX`   | `Binding(get:set:)` whose setter dispatches IF new state |
///
/// ## `onSelect` fires only on positive transition
///
/// The kernel-canonical `onSelect` event represents "this radio was
/// chosen", not "this radio was toggled". When the user taps a checked
/// radio (no-op), or a sibling radio causes this one to flip off, we
/// must not dispatch. The setter wraps the dispatch in `if newValue`:
///
/// ```swift
/// Binding(get: { isSelected }, set: { newValue in
///     if newValue { dispatch(.select(value: "vanilla")) }
/// })
/// ```
///
/// ## Group coordination
///
/// SwiftUI radios have no implicit grouping. Host code is responsible
/// for tracking which radio in a logical group is currently selected
/// and toggling the others' `checked:` slot to `false`. The `group:`
/// prop is preserved in the generated source as a `// group: ...`
/// comment so it remains visible for future code that consumes it
/// (e.g. a structural pass that synthesises a `Picker` from a sibling
/// run of HostRadio with shared `group:`).
fn emit_host_radio(node: &LayoutNode, indent: usize) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // Resolve `checked:` (identical to HostCheckbox).
    let checked_expr: String = match find_slot_ref_prop(node, "checked") {
        Some(slot) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            camel
        }
        None => "false".to_string(),
    };

    // Resolve `value:` for the dispatch payload. String literal → JS
    // string literal in the dispatch call; slot ref → bare identifier
    // (host's responsibility to make the slot a `String`).
    let value_expr: String = if let Some(s) = find_string_prop(node, "value") {
        format!("\"{}\"", escape_swift_string(s))
    } else if let Some(slot) = find_slot_ref_prop(node, "value") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        camel
    } else {
        // No value: bound — fall back to an empty string. The radio
        // still works visually but the host can't distinguish it from
        // any other valueless radio in the same group.
        "\"\"".to_string()
    };

    // Label argument (same shape as HostCheckbox).
    let label_arg: String = if let Some(s) = find_string_prop(node, "label") {
        format!("\"{}\"", escape_swift_string(s))
    } else if let Some(slot) = find_slot_ref_prop(node, "label") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        camel
    } else {
        "\"\"".to_string()
    };

    let mut out = String::new();

    // `// group: ...` comment — preserves the group: prop in the
    // generated source for downstream tooling. Mirrors HostTable's
    // `// part: ...` comment pattern.
    //
    // Security: a raw newline (or CR) in the author's `group:` string
    // would terminate this `//` line comment and inject arbitrary Swift
    // source on the next line. `escape_swift_string` only escapes `"`
    // and `\` (it's tuned for string-literal contexts), so we have to
    // strip line terminators here ourselves. Replacing with a space
    // preserves the visible group name as best we can for human
    // readers while keeping the line-comment scope intact.
    fn escape_for_line_comment(s: &str) -> String {
        let escaped = escape_swift_string(s);
        escaped.replace(['\r', '\n'], " ")
    }
    if let Some(g) = find_string_prop(node, "group") {
        writeln!(out, "{pad}// group: {}", escape_for_line_comment(g)).unwrap();
    } else if let Some(slot) = find_slot_ref_prop(node, "group") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        writeln!(out, "{pad}// group: slot {camel}").unwrap();
    }

    // Binding form. With onSelect: dispatch only when newValue is true
    // (this radio was chosen). Without: read-only constant.
    let binding_expr: String = match find_emit_ref_prop(node, "onSelect") {
        Some(emit_name) => {
            let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
            validate_emit_name(&case_name)?;
            format!(
                "Binding(get: {{ {checked_expr} }}, set: {{ newValue in if newValue {{ dispatch(.{case_name}(value: {value_expr})) }} }})"
            )
        }
        None => format!(".constant({checked_expr})"),
    };

    writeln!(out, "{pad}Toggle({label_arg}, isOn: {binding_expr})").unwrap();

    let mod_pad = " ".repeat(indent + 4);
    if let Some(slot) = find_slot_ref_prop(node, "disabled") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        writeln!(out, "{mod_pad}.disabled({camel})").unwrap();
    } else if let Some(kw) = find_keyword_prop(node, "disabled") {
        if kw == "true" || kw == "false" {
            writeln!(out, "{mod_pad}.disabled({kw})").unwrap();
        }
    }

    Ok(out)
}

/// Lower `HostSlider` to SwiftUI's native adjustable `Slider`.
///
/// A generated state wrapper retains the exact live drag value until SwiftUI's
/// `onEditingChanged(false)` release callback. Rust-driven value changes still
/// synchronize into that buffer, preserving Mosaic's controlled-state model.
fn emit_host_slider(
    node: &LayoutNode,
    indent: usize,
    emits: &[EmitDecl],
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 4);
    let number_expr = |name: &str, default: &str| -> Result<String, PipelineEmitError> {
        Ok(match find_prop_value(node, name) {
            Some(LayoutPropValue::SlotRef(slot)) => {
                let field = to_camel_case_first_lower(slot);
                validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
                field
            }
            Some(LayoutPropValue::Number(number)) => number.to_string(),
            Some(LayoutPropValue::Expr(expression)) => expression.clone(),
            _ => default.to_string(),
        })
    };
    let callback = |prop: &str| -> Result<String, PipelineEmitError> {
        let Some(emit_name) = find_emit_ref_prop(node, prop) else {
            return Ok("nil".to_string());
        };
        let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
        validate_emit_name(&case_name)?;
        let args = emits
            .iter()
            .find(|emit| emit.name == *emit_name)
            .map(host_slider_event_args)
            .transpose()?
            .unwrap_or_default();
        let event = if args.is_empty() {
            format!(".{case_name}")
        } else {
            format!(".{case_name}({args})")
        };
        Ok(format!("{{ value in dispatch({event}) }}"))
    };

    let step = match find_prop_value(node, "step") {
        Some(LayoutPropValue::Number(step)) if *step > 0.0 => step.to_string(),
        Some(LayoutPropValue::Number(_)) => "nil".to_string(),
        Some(LayoutPropValue::SlotRef(_) | LayoutPropValue::Expr(_)) => number_expr("step", "1")?,
        _ => "1".to_string(),
    };
    let disabled = match find_prop_value(node, "disabled") {
        Some(LayoutPropValue::SlotRef(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            field
        }
        Some(LayoutPropValue::Keyword(value)) if value == "true" || value == "false" => {
            value.clone()
        }
        _ => "false".to_string(),
    };

    let mut out = String::new();
    writeln!(out, "{pad}_MosaicSlider(").unwrap();
    writeln!(out, "{inner}value: {},", number_expr("value", "0")?).unwrap();
    writeln!(out, "{inner}minimum: {},", number_expr("min", "0")?).unwrap();
    writeln!(out, "{inner}maximum: {},", number_expr("max", "100")?).unwrap();
    writeln!(out, "{inner}step: {step},").unwrap();
    writeln!(out, "{inner}disabled: {disabled},").unwrap();
    writeln!(out, "{inner}onChange: {},", callback("onChange")?).unwrap();
    writeln!(out, "{inner}onCommit: {}", callback("onCommit")?).unwrap();
    write!(out, "{pad})").unwrap();
    if let Some(part_name) = &node.part_name {
        write!(
            out,
            ".accessibilityIdentifier(\"{}\")",
            escape_swift_string(part_name)
        )
        .unwrap();
    }
    if let Some(label) = swift_accessibility_label(node) {
        write!(out, ".accessibilityLabel({label})").unwrap();
    }
    writeln!(out).unwrap();
    Ok(out)
}

fn host_slider_event_args(emit: &EmitDecl) -> Result<String, PipelineEmitError> {
    emit.params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            let value = match &param.r#type {
                EmitPayloadType::Number => "value",
                EmitPayloadType::Text | EmitPayloadType::Color => "String(value)",
                EmitPayloadType::Bool => "value != 0",
                EmitPayloadType::Component(_) => "AnyView(EmptyView())",
            };
            Ok(format!("{field}: {value}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(", "))
}

// =====================================================================
// UI35 — HostDraggable / HostDropTarget emitters
// =====================================================================

#[allow(clippy::too_many_arguments)]
fn emit_host_draggable(
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 4);
    let key = swift_drag_text_expr(node, "drag-key", "\"\"", for_payload)?;
    let kind = swift_drag_text_expr(node, "drag-kind", "\"\"", for_payload)?;
    let label = swift_drag_text_expr(node, "drag-label", &key, for_payload)?;
    let disabled = swift_drag_disabled_expr(node, "drag-disabled", for_payload)?;
    let start = swift_drag_event_dispatch(
        node,
        "onDragStart",
        emits,
        &[("key", key.as_str()), ("kind", kind.as_str())],
    )?
    .map(|dispatch| format!("{{ {dispatch} }}"))
    .unwrap_or_else(|| "nil".to_string());
    let end = swift_drag_event_dispatch(
        node,
        "onDragEnd",
        emits,
        &[
            ("key", key.as_str()),
            ("kind", kind.as_str()),
            ("dropped", "dropped"),
        ],
    )?
    .map(|dispatch| format!("{{ dropped in {dispatch} }}"))
    .unwrap_or_else(|| "nil".to_string());

    let mut out = String::new();
    writeln!(out, "{pad}_MosaicDraggable(").unwrap();
    writeln!(out, "{inner}scope: _mosaicDragScope,").unwrap();
    writeln!(out, "{inner}key: {key},").unwrap();
    writeln!(out, "{inner}kind: {kind},").unwrap();
    writeln!(out, "{inner}label: {label},").unwrap();
    writeln!(out, "{inner}disabled: {disabled},").unwrap();
    writeln!(out, "{inner}onDragStart: {start},").unwrap();
    writeln!(out, "{inner}onDragEnd: {end}").unwrap();
    writeln!(out, "{pad}) {{").unwrap();
    out.push_str(&container(
        "VStack",
        node,
        indent + 4,
        part_styles,
        emits,
        table_ctx,
        for_payload,
    )?);
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn emit_host_drop_target(
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 4);
    let target_key = swift_drag_text_expr(node, "drop-key", "\"\"", for_payload)?;
    let disabled = swift_drag_disabled_expr(node, "drop-disabled", for_payload)?;
    let accepts = swift_drag_accepts_expr(node, for_payload)?.unwrap_or_else(|| "nil".to_string());
    let enter_values = [("key", "data.key"), ("kind", "data.kind")];
    let drop_values = [
        ("key", "data.key"),
        ("kind", "data.kind"),
        ("targetKey", target_key.as_str()),
        ("position", "position"),
    ];

    let callback = |prop: &str,
                    signature: &str,
                    values: &[(&str, &str)]|
     -> Result<String, PipelineEmitError> {
        Ok(swift_drag_event_dispatch(node, prop, emits, values)?
            .map(|dispatch| format!("{{ {signature} in {dispatch} }}"))
            .unwrap_or_else(|| "nil".to_string()))
    };

    let mut out = String::new();
    writeln!(out, "{pad}_MosaicDropTarget(").unwrap();
    writeln!(out, "{inner}scope: _mosaicDragScope,").unwrap();
    writeln!(out, "{inner}targetKey: {target_key},").unwrap();
    writeln!(out, "{inner}acceptsKinds: {accepts},").unwrap();
    writeln!(out, "{inner}disabled: {disabled},").unwrap();
    writeln!(
        out,
        "{inner}onDragEnter: {},",
        callback("onDragEnter", "data", &enter_values)?
    )
    .unwrap();
    writeln!(
        out,
        "{inner}onDragLeave: {},",
        callback("onDragLeave", "data", &enter_values)?
    )
    .unwrap();
    writeln!(
        out,
        "{inner}onDropHover: {},",
        callback("onDropHover", "data, position", &drop_values)?
    )
    .unwrap();
    writeln!(
        out,
        "{inner}onDrop: {}",
        callback("onDrop", "data, position", &drop_values)?
    )
    .unwrap();
    writeln!(out, "{pad}) {{").unwrap();
    out.push_str(&container(
        "VStack",
        node,
        indent + 4,
        part_styles,
        emits,
        table_ctx,
        for_payload,
    )?);
    writeln!(out, "{pad}}}").unwrap();
    Ok(out)
}

fn swift_drag_text_expr(
    node: &LayoutNode,
    name: &str,
    fallback: &str,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    match find_prop_value(node, name) {
        Some(LayoutPropValue::String(value)) => Ok(format!("\"{}\"", escape_swift_string(value))),
        Some(LayoutPropValue::SlotRef(slot)) | Some(LayoutPropValue::Keyword(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(format!("String(describing: {field})"))
        }
        Some(LayoutPropValue::Expr(expression)) => Ok(format!(
            "String(describing: {})",
            swift_collection_index_expr(expression.trim(), for_payload)
        )),
        Some(LayoutPropValue::Number(number)) => Ok(format!("\"{number}\"")),
        Some(LayoutPropValue::EmitRef(_)) | None => Ok(fallback.to_string()),
    }
}

fn swift_drag_disabled_expr(
    node: &LayoutNode,
    specific: &str,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let value = find_prop_value(node, specific).or_else(|| find_prop_value(node, "disabled"));
    match value {
        Some(LayoutPropValue::Keyword(value)) if value == "true" || value == "false" => {
            Ok(value.clone())
        }
        Some(LayoutPropValue::SlotRef(slot)) | Some(LayoutPropValue::Keyword(slot)) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(format!("_mosaicTruthy({field})"))
        }
        Some(LayoutPropValue::Expr(expression)) => Ok(format!(
            "_mosaicTruthy({})",
            swift_collection_index_expr(expression.trim(), for_payload)
        )),
        Some(LayoutPropValue::Number(number)) => Ok((*number != 0.0).to_string()),
        Some(LayoutPropValue::String(value)) => Ok((value == "true").to_string()),
        Some(LayoutPropValue::EmitRef(_)) | None => Ok("false".to_string()),
    }
}

fn swift_drag_accepts_expr(
    node: &LayoutNode,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<Option<String>, PipelineEmitError> {
    let Some(value) = find_prop_value(node, "accepts") else {
        return Ok(None);
    };
    match value {
        LayoutPropValue::String(kind) => Ok(Some(format!("[\"{}\"]", escape_swift_string(kind)))),
        LayoutPropValue::SlotRef(slot) | LayoutPropValue::Keyword(slot) => {
            let field = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            Ok(Some(field))
        }
        LayoutPropValue::Expr(expression) => Ok(Some(swift_collection_index_expr(
            expression.trim(),
            for_payload,
        ))),
        LayoutPropValue::Number(_) | LayoutPropValue::EmitRef(_) => Ok(Some("[]".to_string())),
    }
}

fn swift_drag_event_dispatch(
    node: &LayoutNode,
    prop: &str,
    emits: &[EmitDecl],
    values: &[(&str, &str)],
) -> Result<Option<String>, PipelineEmitError> {
    let Some(emit_name) = find_emit_ref_prop(node, prop) else {
        return Ok(None);
    };
    let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
    validate_emit_name(&case_name)?;
    let Some(emit) = emits.iter().find(|emit| emit.name == emit_name) else {
        return Ok(Some(format!("dispatch(.{case_name})")));
    };
    if emit.params.is_empty() {
        return Ok(Some(format!("dispatch(.{case_name})")));
    }
    let args = emit
        .params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            let value = values
                .iter()
                .find_map(|(name, value)| (*name == field).then_some(*value))
                .map(ToString::to_string)
                .unwrap_or_else(|| match &param.r#type {
                    EmitPayloadType::Text | EmitPayloadType::Color => "\"\"".to_string(),
                    EmitPayloadType::Number => "0.0".to_string(),
                    EmitPayloadType::Bool => "false".to_string(),
                    EmitPayloadType::Component(_) => "AnyView(EmptyView())".to_string(),
                });
            Ok(format!("{field}: {value}"))
        })
        .collect::<Result<Vec<_>, PipelineEmitError>>()?;
    Ok(Some(format!("dispatch(.{case_name}({}))", args.join(", "))))
}

// =====================================================================
// UI29-4 — HostLink / HostTooltip / HostNumberInput emitters
// =====================================================================

/// Lower a `HostLink` node (UI29-4, 19th kernel primitive) to a
/// SwiftUI `Link(label, destination:)` view.
///
/// `Link` is iOS 14+/macOS 11+. It uses the OS-default URL-open
/// behavior (browser / Universal Links / scene-handler), which is
/// the right default for `target: same` and `target: new-tab` (iOS
/// has no in-window tab concept; both map to "open externally").
///
/// ## Property handling
///
/// | moslayout prop      | SwiftUI                                        |
/// |---|---|
/// | `href: "..."`       | `Link(label, destination: URL(string: "...")!)`|
/// | `label: "..."`      | first positional argument to Link              |
/// | `external: false`   | wrapped in `Button(action:)` instead, dispatches `onActivate` only (no URL open) |
/// | `onActivate: emit`  | dispatch in the Button's action closure (only when external:false) |
///
/// ## When `external: true` + `onActivate` are BOTH bound
///
/// SwiftUI's `Link` doesn't expose an "also call this closure when
/// clicked" hook. The host can observe environment changes if it
/// really needs to track activation, but the v1 emitter drops the
/// `onActivate` dispatch when `external != false` and documents
/// the limitation. The far-more-common in-app routing path
/// (`external: false`) gets the full Button-with-dispatch shape.
/// #13052: does `href` carry an explicit URI scheme outside the
/// `http`/`https`/`mailto` allowlist? A relative reference (no scheme
/// at all -- `"#"`) returns `false`. Only a *present, disallowed*
/// scheme (`javascript:`, `data:`, `file:`, a custom protocol
/// handler, ...) returns `true`. A colon appearing after a `/`, `?`,
/// or `#` is data, not a scheme separator.
///
/// Security-review hardening: normalizes exactly like the WHATWG URL
/// parser does before looking for a scheme -- trims leading/trailing
/// C0-control-or-space and strips every embedded tab/CR/LF. Without
/// this, `" javascript:alert(1)"` or `"java\tscript:alert(1)"` fails
/// the alphabetic-first-character check below and gets classified as
/// "no scheme, therefore a safe relative reference." A first review
/// pass of #13052 missed this; caught and fixed in the same PR.
fn has_disallowed_uri_scheme(href: &str) -> bool {
    let normalized: String = href
        .trim_matches(|c: char| (c as u32) <= 0x20)
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let href = normalized.as_str();
    let Some(colon) = href.find(':') else {
        return false;
    };
    let prefix = &href[..colon];
    if prefix.is_empty() || prefix.contains(['/', '?', '#']) {
        return false;
    }
    let mut chars = prefix.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.') {
        return false;
    }
    const ALLOWED: [&str; 3] = ["http", "https", "mailto"];
    !ALLOWED.iter().any(|s| s.eq_ignore_ascii_case(prefix))
}

/// #13110: `href:` can be a literal string OR (as of this fix) a
/// `slot:` reference -- previously only the literal form was
/// recognised, and a slot-bound href silently fell back to `"#"` with
/// no diagnostic (the epic's own recurring "silent drop" bug class).
/// `Swift(String)` carries the escaped Swift-string CONTENT of a
/// literal href; `Slot(String)` carries the camelCase Swift property
/// identifier the slot resolves to. [`HostLinkHref::as_swift_expr`]
/// turns either into a ready-to-splice Swift expression of type
/// `String` (a quoted literal or a bare identifier reference).
enum HostLinkHref {
    Literal(String),
    Slot(String),
}

impl HostLinkHref {
    fn as_swift_expr(&self) -> String {
        match self {
            HostLinkHref::Literal(escaped) => format!("\"{escaped}\""),
            HostLinkHref::Slot(ident) => ident.clone(),
        }
    }
}

fn emit_host_link(
    node: &LayoutNode,
    indent: usize,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let inner_pad = " ".repeat(indent + 4);

    let href = match find_string_prop(node, "href") {
        Some(literal) => HostLinkHref::Literal(escape_swift_string(literal)),
        None => match find_slot_ref_prop(node, "href") {
            Some(slot) => {
                let camel = to_camel_case_first_lower(slot);
                validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
                HostLinkHref::Slot(camel)
            }
            None => HostLinkHref::Literal(escape_swift_string("#")),
        },
    };
    let external_false = matches!(find_keyword_prop(node, "external"), Some("false"));
    // #13052: reject rather than escape. `href` is the exact value
    // `Link(destination:)` hands to the OS on tap (see below) -- no
    // escaping done further down makes an unsafe scheme safe. Only
    // checked when `external` can actually reach that call:
    // `external: false` routes through a Button + dispatch instead,
    // never constructing a URL, so a routing placeholder like
    // `href: "#"` stays valid there (mirrors the Qt/Compose backends'
    // identical scoping for #13052). A literal href is checked here,
    // at compile time; a slot-bound href is unknown until runtime, so
    // it's checked below via a generated safe-URL guard instead.
    //
    // The check reads the RAW literal, not the escaped one. It used to read
    // the escaped form, which only worked while the escaper left tabs and
    // line breaks raw: once they are escaped (#15428 review), `java<TAB>script:`
    // becomes `java\tscript:`, which the normaliser no longer recognises.
    if let Some(raw) = find_string_prop(node, "href") {
        if !external_false && has_disallowed_uri_scheme(raw) {
            return Err(PipelineEmitError::UnsafeUriScheme(raw.to_string()));
        }
    }
    let href_label_source = match &href {
        HostLinkHref::Literal(escaped) => escaped.as_str(),
        HostLinkHref::Slot(_) => "#",
    };
    let label_text = host_link_label_text_expr(node, href_label_source)?;
    let href_expr = href.as_swift_expr();

    let on_activate = find_emit_ref_prop(node, "onActivate");

    if external_false {
        // In-app routing: Button + dispatch only, no URL open.
        let mut out = String::new();
        let action_body: String = match on_activate {
            Some(emit_name) => {
                let case = to_camel_case_first_lower(&strip_on_prefix(emit_name));
                validate_emit_name(&case)?;
                let args = host_link_event_args(emit_name, emits, for_payload, &href_expr)?;
                if args.is_empty() {
                    format!("dispatch(.{case})")
                } else {
                    format!("dispatch(.{case}({args}))")
                }
            }
            None => "{ }".to_string(),
        };
        writeln!(out, "{pad}Button(action: {{ {action_body} }}) {{").unwrap();
        writeln!(out, "{inner_pad}{label_text}").unwrap();
        writeln!(out, "{pad}}}").unwrap();
        Ok(out)
    } else {
        // Default: SwiftUI Link with OS-default open behaviour.
        let mut out = String::new();
        let destination = match &href {
            // A literal href is validated above at compile time, so a
            // well-formed absolute URL is guaranteed here -- force-
            // unwrap is safe (the same value could never have reached
            // this point otherwise).
            HostLinkHref::Literal(escaped) => format!("URL(string: \"{escaped}\")!"),
            // A slot-bound href is an unknown runtime value, so it
            // needs BOTH a validity check (URL(string:) returns nil
            // for malformed input -- force-unwrapping that would
            // crash on click) AND the #13052 scheme allowlist. A
            // disallowed/unparseable value falls back to a fixed,
            // always-valid, inert URL rather than crashing or
            // navigating -- the same "no navigation target" outcome
            // the XAML/Compose backends settled on.
            HostLinkHref::Slot(ident) => format!(
                "{{ () -> URL in guard let u = URL(string: {ident}), \
                 [\"http\", \"https\", \"mailto\"].contains(u.scheme?.lowercased() ?? \"\") \
                 else {{ return URL(string: \"about:blank\")! }}; return u }}()"
            ),
        };
        writeln!(out, "{pad}Link(destination: {destination}) {{").unwrap();
        writeln!(out, "{inner_pad}{label_text}").unwrap();
        writeln!(out, "{pad}}}").unwrap();
        Ok(out)
    }
}

fn host_link_label_text_expr(
    node: &LayoutNode,
    fallback_href: &str,
) -> Result<String, PipelineEmitError> {
    if let Some(label) = find_string_prop(node, "label") {
        return Ok(format!("Text(\"{}\")", escape_swift_string(label)));
    }
    if let Some(slot) = find_slot_ref_prop(node, "label") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        return Ok(format!("Text({camel})"));
    }
    if let Some(keyword) = find_keyword_prop(node, "label") {
        let camel = to_camel_case_first_lower(keyword);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        return Ok(format!("Text({camel})"));
    }
    Ok(format!("Text(\"{}\")", escape_swift_string(fallback_href)))
}

fn host_link_event_args(
    emit_name: &str,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
    href_expr: &str,
) -> Result<String, PipelineEmitError> {
    let Some(emit) = emits.iter().find(|e| e.name == emit_name) else {
        return Ok(String::new());
    };
    if emit.params.is_empty() {
        return Ok(String::new());
    }
    if emit.params.len() == 1 {
        let param = &emit.params[0];
        let field = to_camel_case_first_lower(&param.name);
        validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
        let expr = host_link_payload_expr(&param.r#type, &field, for_payload, href_expr)
            .unwrap_or_else(|| "/* TODO: payload */ fatalError(\"TODO: payload\")".to_string());
        return Ok(format!("{field}: {expr}"));
    }

    emit.params
        .iter()
        .map(|param| {
            let field = to_camel_case_first_lower(&param.name);
            validate_slot_or_field_name(&field).map_err(PipelineEmitError::UnsafeSlotName)?;
            let expr = host_link_payload_expr(&param.r#type, &field, for_payload, href_expr)
                .unwrap_or_else(|| "/* TODO: payload */ fatalError(\"TODO: payload\")".to_string());
            Ok(format!("{field}: {expr}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(", "))
}

/// `href_expr` is already a complete Swift expression of type `String`
/// -- a quoted literal (`"..."`) or a bare slot-property identifier --
/// per [`HostLinkHref::as_swift_expr`]. It's spliced in as-is, not
/// re-quoted.
fn host_link_payload_expr(
    t: &EmitPayloadType,
    field: &str,
    for_payload: Option<ForPayloadScope<'_>>,
    href_expr: &str,
) -> Option<String> {
    if field == "href" {
        return match t {
            EmitPayloadType::Text => Some(href_expr.to_string()),
            _ => None,
        };
    }
    if let Some(expr) = host_button_payload_expr(t, for_payload) {
        return Some(expr);
    }
    match t {
        EmitPayloadType::Text => Some(href_expr.to_string()),
        _ => None,
    }
}

/// Lower a `HostTooltip` node (UI29-4, 20th kernel primitive) to
/// the SwiftUI `.help(...)` modifier on the wrapped child.
///
/// `.help(_:)` is macOS / iOS 16+. Hovering (macOS) or long-pressing
/// (iOS 16+) the modified view shows the tooltip; screen readers
/// announce it via `accessibilityHint`.
///
/// ## Generated shape
///
/// ```swift
/// VStack {
///     /* child(ren) */
/// }
/// .help("tooltip text")
/// ```
///
/// We wrap in a `VStack` (zero-frame) so the `.help` modifier
/// attaches to a single view even when multiple children are
/// present. Empty-children case emits an empty `VStack { }`.
fn emit_host_tooltip(
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let mod_pad = " ".repeat(indent + 4);

    let text = find_string_prop(node, "text").unwrap_or("");
    let escaped = escape_swift_string(text);

    let mut out = String::new();
    writeln!(out, "{pad}VStack {{").unwrap();
    if !node.children.is_empty() {
        out.push_str(&emit_children(
            &node.children,
            indent + 4,
            part_styles,
            emits,
            None,
            for_payload,
            None,
        )?);
    }
    writeln!(out, "{pad}}}").unwrap();
    writeln!(out, "{mod_pad}.help(\"{escaped}\")").unwrap();
    Ok(out)
}

/// Lower a `HostNumberInput` node (UI29-4, 21st kernel primitive)
/// to a SwiftUI `TextField` with the `.number` format binding
/// (iOS 15+/macOS 12+).
///
/// ## Generated shape
///
/// ```swift
/// TextField("placeholder", value: .constant(value), format: .number)
///     .disabled(disabled)
/// ```
///
/// A bound placeholder (`placeholder : slot: p`) is the title as
/// `String(describing: p)`, the same lowering `HostInput` uses.
///
/// `.constant(value)` is used when there is no `onChange` handler.
/// When `value` and `onChange` are both present, the field uses a
/// writable `Binding(get:set:)` whose setter dispatches the new
/// numeric value back to the host.
fn emit_host_number_input(node: &LayoutNode, indent: usize) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let mod_pad = " ".repeat(indent + 4);

    // The title is the placeholder, literal or bound (see
    // `swift_placeholder`; EM-14: this read literals only), or `""`.
    let title = swift_placeholder(node)?
        .map(|placeholder| placeholder.title())
        .unwrap_or_else(|| "\"\"".to_string());

    let value_prop = find_prop_value(node, "value");
    let value_expr: String = match value_prop {
        Some(LayoutPropValue::SlotRef(slot)) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            camel
        }
        Some(LayoutPropValue::Expr(text)) => text.clone(),
        Some(LayoutPropValue::Number(n)) => n.to_string(),
        _ => "0".to_string(),
    };

    let editable_case = match find_emit_ref_prop(node, "onChange") {
        Some(emit_name) if value_prop.is_some() => {
            let case = to_camel_case_first_lower(&strip_on_prefix(emit_name));
            validate_emit_name(&case)?;
            Some(case)
        }
        _ => None,
    };

    let value_binding = match &editable_case {
        Some(case) => {
            format!("Binding(get: {{ {value_expr} }}, set: {{ dispatch(.{case}(value: $0)) }})")
        }
        None => format!(".constant({value_expr})"),
    };

    let mut out = String::new();
    writeln!(
        out,
        "{pad}TextField({title}, value: {value_binding}, format: .number)"
    )
    .unwrap();

    // disabled — same shape HostInput uses.
    if let Some(slot) = find_slot_ref_prop(node, "disabled") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        writeln!(out, "{mod_pad}.disabled({camel})").unwrap();
    } else if let Some(kw) = find_keyword_prop(node, "disabled") {
        if kw == "true" || kw == "false" {
            writeln!(out, "{mod_pad}.disabled({kw})").unwrap();
        }
    }

    // `onChange` is wired through the Binding setter above. Emitting a
    // separate `.onChange(of:)` would double-dispatch after the host
    // reflects the edited number back into the slot.

    Ok(out)
}

// =====================================================================
// UI29 kernel — HostTable emitter
// =====================================================================

/// Canonical UI31/Grid structure that SwiftUI can lower to a native table.
///
/// SwiftUI's table columns are definitions rather than child views, so the
/// native path deliberately accepts the package shape whose data loops can be
/// re-bound as table rows and columns:
///
/// ```text
/// HostTable
///   HostTableHead > Row > For > <header cell>
///   HostTableBody > For > Row > For > <body cell>
/// ```
///
/// Other structural HostTables retain the existing VStack/HStack rendering
/// and remain visible to native-complete degradation analysis.
#[derive(Clone, Copy)]
struct SwiftUITableShape<'a> {
    header_cells: &'a LayoutNode,
    body_rows: &'a LayoutNode,
    body_row: &'a LayoutNode,
    body_cells: &'a LayoutNode,
}

fn safe_for_binding(node: &LayoutNode, prop: &str) -> Option<String> {
    let binding = to_camel_case_first_lower(find_keyword_prop(node, prop)?);
    is_safe_swift_identifier(&binding).then_some(binding)
}

fn swift_for_collection_expr(node: &LayoutNode) -> Option<String> {
    let prop = node.props.iter().find(|prop| prop.name == "each")?;
    match &prop.value {
        LayoutPropValue::SlotRef(slot) => {
            let slot = to_camel_case_first_lower(slot);
            is_safe_swift_identifier(&slot).then_some(slot)
        }
        LayoutPropValue::Expr(expression) => Some(expression.clone()),
        LayoutPropValue::Keyword(binding) => {
            let binding = to_camel_case_first_lower(binding);
            is_safe_swift_identifier(&binding).then_some(binding)
        }
        _ => None,
    }
}

fn swiftui_table_shape(host_table: &LayoutNode) -> Option<SwiftUITableShape<'_>> {
    if host_table.children.iter().any(|child| {
        !matches!(
            child.tag.as_str(),
            "HostTableColGroup" | "HostTableHead" | "HostTableBody"
        )
    }) {
        return None;
    }

    let mut heads = host_table
        .children
        .iter()
        .filter(|child| child.tag == "HostTableHead");
    let head = heads.next()?;
    if heads.next().is_some() {
        return None;
    }
    let mut bodies = host_table
        .children
        .iter()
        .filter(|child| child.tag == "HostTableBody");
    let body = bodies.next()?;
    if bodies.next().is_some() {
        return None;
    }

    let [header_row] = head.children.as_slice() else {
        return None;
    };
    if header_row.tag != "Row" {
        return None;
    }
    let [header_cells] = header_row.children.as_slice() else {
        return None;
    };
    if header_cells.tag != "For" || header_cells.children.len() != 1 {
        return None;
    }

    let [body_rows] = body.children.as_slice() else {
        return None;
    };
    if body_rows.tag != "For" {
        return None;
    }
    let [body_row] = body_rows.children.as_slice() else {
        return None;
    };
    if body_row.tag != "Row" {
        return None;
    }
    let [body_cells] = body_row.children.as_slice() else {
        return None;
    };
    if body_cells.tag != "For" || body_cells.children.len() != 1 {
        return None;
    }

    // The native adapter needs stable aliases for the same expressions the
    // ordinary For emitter exposes. Requiring explicit indexes also keeps row
    // identity and number-slot comparisons deterministic.
    let _header_item = safe_for_binding(header_cells, "as")?;
    let _header_index = safe_for_binding(header_cells, "index")?;
    let row_item = safe_for_binding(body_rows, "as")?;
    let row_index = safe_for_binding(body_rows, "index")?;
    let cell_item = safe_for_binding(body_cells, "as")?;
    let cell_index = safe_for_binding(body_cells, "index")?;
    let _header_collection = swift_for_collection_expr(header_cells)?;
    let _row_collection = swift_for_collection_expr(body_rows)?;

    // The inner loop must iterate the outer row binding. Accepting an
    // unrelated collection would render a different data model in the native
    // and fallback branches.
    let inner_collection = swift_for_collection_expr(body_cells)?;
    if inner_collection != row_item {
        return None;
    }
    let native_bindings = [&row_item, &row_index, &cell_item, &cell_index];
    for (index, binding) in native_bindings.iter().enumerate() {
        if native_bindings[..index].contains(binding) {
            return None;
        }
    }

    Some(SwiftUITableShape {
        header_cells,
        body_rows,
        body_row,
        body_cells,
    })
}

/// Returns whether a HostTable has the canonical dynamic structure lowered to
/// native SwiftUI `Table` / `TableColumnForEach` semantics.
///
/// Package capability analysis calls this same predicate so strict-profile
/// reporting cannot drift from the emitter's actual lowering.
pub fn host_table_has_native_semantics(host_table: &LayoutNode) -> bool {
    swiftui_table_shape(host_table).is_some()
}

/// Returns whether a HostCheckbox's authored `indeterminate:` value (if
/// any) lowers to real mixed-state rendering (`#13006`).
///
/// Package capability analysis calls this same predicate so strict-
/// profile reporting cannot drift from `emit_host_checkbox`'s actual
/// lowering — see `checkbox_indeterminate_expr`, which this mirrors
/// exactly (`Ok(Some(_))` there ⇔ `true` here).
pub fn host_checkbox_has_native_semantics(node: &LayoutNode) -> bool {
    matches!(checkbox_indeterminate_expr(node), Ok(Some(_)))
}

fn append_table_layout_direction(out: &mut String, node: &LayoutNode, indent: usize) {
    let pad = " ".repeat(indent);
    if let Some(slot) = find_slot_ref_prop(node, "dir") {
        let camel = to_camel_case_first_lower(slot);
        if is_safe_swift_identifier(&camel) {
            writeln!(out, "{pad}.environment(\\.layoutDirection, {camel})").unwrap();
        }
    } else if let Some(keyword) = find_keyword_prop(node, "dir") {
        match keyword {
            "rtl" => {
                writeln!(out, "{pad}.environment(\\.layoutDirection, .rightToLeft)").unwrap();
            }
            "ltr" => {
                writeln!(out, "{pad}.environment(\\.layoutDirection, .leftToRight)").unwrap();
            }
            _ => {}
        }
    }
}

/// Emit the canonical dynamic Grid as a native SwiftUI table.
///
/// `TableColumnForEach` is the first SwiftUI API that can preserve Mosaic's
/// runtime-sized column list without generating an arbitrary fixed maximum.
/// It is available on macOS 14.4 / iOS 17.4. Generated packages still target
/// macOS 13 / iOS 16, so the availability branch uses the UI31-required
/// native `List` fallback on older systems. Both branches keep the authored
/// cell subtree and semantic event dispatch; the table branch additionally
/// provides the host platform's table/header/cell accessibility model,
/// keyboard traversal, selection affordances, and column resizing.
fn emit_native_host_table(
    node: &LayoutNode,
    shape: SwiftUITableShape<'_>,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let closure_pad = " ".repeat(indent + 4);
    let return_pad = " ".repeat(indent + 8);
    let branch_pad = " ".repeat(indent + 12);
    let table_pad = " ".repeat(indent + 16);
    let column_pad = " ".repeat(indent + 20);
    let cell_pad = " ".repeat(indent + 24);
    let binding_pad = " ".repeat(indent + 28);

    let header_collection = swift_for_collection_expr(shape.header_cells)
        .expect("native table predicate checked the header collection");
    let row_collection = swift_for_collection_expr(shape.body_rows)
        .expect("native table predicate checked the row collection");
    let row_item = safe_for_binding(shape.body_rows, "as")
        .expect("native table predicate checked the row binding");
    let row_index = safe_for_binding(shape.body_rows, "index")
        .expect("native table predicate checked the row index");
    let cell_item = safe_for_binding(shape.body_cells, "as")
        .expect("native table predicate checked the cell binding");
    let cell_index = safe_for_binding(shape.body_cells, "index")
        .expect("native table predicate checked the cell index");
    let table_ctx = extract_table_context(node);

    // Preserve styling authored on the logical Row by applying the same part
    // and state props to each native table cell. SwiftUI owns the physical row
    // container, so a per-cell Group is the closest native equivalent and
    // keeps hover/selection colors visually continuous across columns.
    let styled_cell = LayoutNode {
        tag: "Box".to_string(),
        part_name: shape.body_row.part_name.clone(),
        props: shape.body_row.props.clone(),
        children: shape.body_cells.children.clone(),
    };
    let cell_payload = Some(ForPayloadScope {
        item: cell_item.as_str(),
        index: Some(cell_index.as_str()),
    });
    let native_cell = emit_view_tree(
        &styled_cell,
        indent + 32,
        part_styles,
        emits,
        None,
        cell_payload,
        None,
    )?;

    let mut out = String::new();
    if let Some(part) = &node.part_name {
        writeln!(out, "{pad}// part: {part}").unwrap();
    }
    writeln!(out, "{pad}({{ () -> AnyView in").unwrap();
    writeln!(
        out,
        "{closure_pad}let _mosaicTableRows = {row_collection}.enumerated().map {{ _MosaicTableRow(id: $0.offset, values: $0.element) }}"
    )
    .unwrap();
    writeln!(out, "{closure_pad}return AnyView(").unwrap();
    writeln!(out, "{return_pad}Group {{").unwrap();
    writeln!(out, "{branch_pad}if #available(macOS 14.4, iOS 17.4, *) {{").unwrap();
    writeln!(out, "{table_pad}SwiftUI.Table(_mosaicTableRows) {{").unwrap();
    writeln!(
        out,
        "{column_pad}TableColumnForEach(Array({header_collection}.enumerated()), id: \\.offset) {{ _mosaicColumn in"
    )
    .unwrap();
    writeln!(
        out,
        "{cell_pad}TableColumn(_mosaicColumn.element) {{ _mosaicRow in"
    )
    .unwrap();
    writeln!(
        out,
        "{binding_pad}if _mosaicColumn.offset < _mosaicRow.values.count {{"
    )
    .unwrap();
    writeln!(out, "{binding_pad}    let {row_item} = _mosaicRow.values").unwrap();
    writeln!(
        out,
        "{binding_pad}    let {row_index}: Double = Double(_mosaicRow.id)"
    )
    .unwrap();
    writeln!(
        out,
        "{binding_pad}    let {cell_item} = _mosaicRow.values[_mosaicColumn.offset]"
    )
    .unwrap();
    writeln!(
        out,
        "{binding_pad}    let {cell_index}: Double = Double(_mosaicColumn.offset)"
    )
    .unwrap();
    writeln!(
        out,
        "{binding_pad}    let _ = ({row_item}, {row_index}, {cell_item}, {cell_index})"
    )
    .unwrap();
    out.push_str(&native_cell);
    writeln!(out, "{binding_pad}}} else {{").unwrap();
    writeln!(out, "{binding_pad}    EmptyView()").unwrap();
    writeln!(out, "{binding_pad}}}").unwrap();
    writeln!(out, "{cell_pad}}}").unwrap();
    if let Some(widths) = table_ctx.column_widths_slot.as_deref() {
        writeln!(
            out,
            "{cell_pad}.width(_mosaicColumn.offset < {widths}.count ? {widths}[_mosaicColumn.offset] : nil)"
        )
        .unwrap();
    }
    writeln!(out, "{column_pad}}}").unwrap();
    writeln!(out, "{table_pad}}}").unwrap();
    writeln!(out, "{branch_pad}}} else {{").unwrap();

    // UI31's compatibility path is a List, never a grid of unrelated
    // containers. Reuse the ordinary For emitter so pre-17.4 systems keep
    // header/cell styling, explicit widths, row identity, and dispatch.
    writeln!(out, "{table_pad}List {{").unwrap();
    writeln!(out, "{column_pad}Section {{").unwrap();
    out.push_str(&emit_for_swift(
        shape.body_rows,
        indent + 24,
        part_styles,
        emits,
        Some(&table_ctx),
        for_payload,
        false,
    )?);
    writeln!(out, "{column_pad}}} header: {{").unwrap();
    writeln!(out, "{cell_pad}HStack(spacing: 0) {{").unwrap();
    out.push_str(&emit_for_swift(
        shape.header_cells,
        indent + 28,
        part_styles,
        emits,
        Some(&table_ctx),
        for_payload,
        true,
    )?);
    writeln!(out, "{cell_pad}}}").unwrap();
    writeln!(out, "{column_pad}}}").unwrap();
    writeln!(out, "{table_pad}}}").unwrap();
    writeln!(out, "{branch_pad}}}").unwrap();
    writeln!(out, "{return_pad}}}").unwrap();
    writeln!(out, "{closure_pad})").unwrap();
    writeln!(out, "{pad}}})()").unwrap();
    append_table_layout_direction(&mut out, node, indent);
    Ok(out)
}

/// Lower UI29 `HostTable` through the native or structural path.
///
/// [`swiftui_table_shape`] recognizes the canonical data-driven Grid and
/// delegates it to [`emit_native_host_table`]. Arbitrary static/mixed
/// HostTable trees cannot be represented faithfully by SwiftUI's declarative
/// column builder, so they retain the compatibility `VStack` of `HStack`
/// rows, with a `Divider` separating head from body and bold headers. Package
/// capability analysis uses the same native-shape predicate, so this fallback
/// remains an explicit table-semantics degradation.
///
/// ## Sub-tag handling
///
/// | Sub-tag             | Lowering                                    |
/// |---------------------|---------------------------------------------|
/// | `HostTableHead`     | `HStack` rows, each `Text` gets `.bold()`   |
/// | `HostTableBody`     | `HStack` rows, plain text                   |
/// | `HostTableFoot`     | `Divider` then `HStack` rows                |
/// | `HostTableColGroup` | Ignored (no SwiftUI analog) — emits comment |
///
/// Section ordering follows the IR (children are walked in source order),
/// with one structural rule: when a `HostTableHead` is followed by any
/// non-head section, a `Divider()` is inserted between them. This matches
/// the HTML `<thead>` / `<tbody>` visual convention.
///
/// `Row` children inside each section become `HStack`s; the `Row`'s
/// children are emitted via the normal walker, except inside
/// `HostTableHead` where we recursively wrap every emitted `Text(...)`
/// with `.bold()`.
///
/// ## `part_name` on the table itself
///
/// SwiftUI has no native concept matching CSS `part`. For now we emit a
/// Swift comment `// part: <name>` ahead of the VStack so the part
/// metadata survives in the generated source for downstream tooling.
/// A future PR can swap this for a SwiftUI modifier once the style
/// inlining lands.
fn emit_host_table(
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    if let Some(shape) = swiftui_table_shape(node) {
        return emit_native_host_table(node, shape, indent, part_styles, emits, for_payload);
    }

    let pad = " ".repeat(indent);
    let inner_pad = " ".repeat(indent + 4);

    let mut out = String::new();
    if let Some(part) = &node.part_name {
        writeln!(out, "{pad}// part: {part}").unwrap();
    }
    // The canonical data-driven shape returned above. This branch is the
    // compatibility renderer for static, mixed, or otherwise ambiguous trees.
    if node.children.is_empty() {
        writeln!(out, "{pad}VStack(alignment: .leading, spacing: 0) {{ }}").unwrap();
        return Ok(out);
    }
    writeln!(out, "{pad}VStack(alignment: .leading, spacing: 0) {{").unwrap();

    // Discover the column-widths slot from a nested `HostTableColGroup`
    // (if any).  When the For-Col shape isn't there, `ctx.column_widths_slot`
    // stays None and width threading is a no-op — only the
    // `HStack(spacing: 0)` rewrite kicks in (which still matches the
    // border-collapse semantics .msl declares on the sheet part).
    let ctx = extract_table_context(node);
    let table_ctx = Some(&ctx);

    // Walk sections in source order. We track whether we just emitted a
    // head section so we can insert a Divider before the first non-head
    // section that follows.
    let mut head_just_emitted = false;
    for section in &node.children {
        match section.tag.as_str() {
            "HostTableHead" => {
                emit_table_section_rows(
                    &mut out,
                    section,
                    indent + 4,
                    /*bold=*/ true,
                    part_styles,
                    emits,
                    table_ctx,
                    for_payload,
                )?;
                head_just_emitted = true;
            }
            "HostTableBody" => {
                if head_just_emitted {
                    writeln!(out, "{inner_pad}Divider()").unwrap();
                    head_just_emitted = false;
                }
                emit_table_section_rows(
                    &mut out,
                    section,
                    indent + 4,
                    /*bold=*/ false,
                    part_styles,
                    emits,
                    table_ctx,
                    for_payload,
                )?;
            }
            "HostTableFoot" => {
                // Per the brief, HostTableFoot is preceded by a Divider
                // unconditionally — it visually separates totals/summary
                // rows from the body above.
                writeln!(out, "{inner_pad}Divider()").unwrap();
                head_just_emitted = false;
                emit_table_section_rows(
                    &mut out,
                    section,
                    indent + 4,
                    /*bold=*/ false,
                    part_styles,
                    emits,
                    table_ctx,
                    for_payload,
                )?;
            }
            "HostTableColGroup" => {
                // The col-group itself emits no SwiftUI view — column
                // widths reach the cells via [`TableContext`] threading
                // discovered above.  The comment makes the intent
                // visible in the output for downstream tooling and
                // tracks the shape of the .mll source.
                writeln!(
                    out,
                    "{inner_pad}// HostTableColGroup — column widths threaded into cell .frame(width:)"
                )
                .unwrap();
                head_just_emitted = false;
            }
            other => {
                // Anything else nested directly under HostTable is not a
                // recognised table section. Mirror the orphan-sub-tag
                // path: emit a comment, don't error.
                writeln!(out, "{inner_pad}// unexpected child '{other}' in HostTable").unwrap();
                head_just_emitted = false;
            }
        }
    }

    writeln!(out, "{pad}}}").unwrap();

    // UI31 §3.2 RTL contract. SwiftUI's canonical layout-direction
    // knob is `.environment(\.layoutDirection, .rightToLeft)` (or
    // `.leftToRight`) attached as a modifier on the VStack. When
    // unset, the value inherits from the ambient `Environment` (the
    // system locale → window → ancestor view chain), which is the
    // correct default and matches what `dir: auto` should produce.
    //
    // | Source                 | Emits                                                              |
    // |------------------------|--------------------------------------------------------------------|
    // | `dir: rtl`             | `.environment(\.layoutDirection, .rightToLeft)`                    |
    // | `dir: ltr`             | `.environment(\.layoutDirection, .leftToRight)`                    |
    // | `dir: auto`            | (nothing — inherit ambient; matches "let the host decide")         |
    // | `dir: slot: layoutDir` | `.environment(\.layoutDirection, layoutDir)` — slot is a Swift     |
    // |                        | expression that must evaluate to `LayoutDirection`                 |
    // | unknown keyword        | (nothing — drops silently per allow-list security gate)            |
    //
    // The allow-list (`ltr` / `rtl` / `auto`) is the security gate:
    // an attacker-controlled keyword cannot break out of the Swift
    // expression position because it never reaches the format string.
    // Slot refs run through `is_safe_swift_identifier` so they can't
    // either.
    append_table_layout_direction(&mut out, node, indent);

    Ok(out)
}

// =====================================================================
// UI29-1 kernel — HostDialog emitter
// =====================================================================

/// Lower a UI29-1 `HostDialog` node to a SwiftUI `.sheet` (modal) or
/// `.popover` (non-modal) view modifier.
///
/// ## Why anchor the modifier to a `Color.clear` view?
///
/// SwiftUI exposes dialog-style presentation as a *view modifier*
/// (`.sheet(isPresented:onDismiss:content:)` /
/// `.popover(isPresented:content:)`), not as a standalone view. The
/// UI29 kernel emitter walks the layout tree as a stream of standalone
/// view nodes, so the simplest way to keep `HostDialog` implementable
/// as a single tree node is to emit an invisible anchor view —
/// `Color.clear.frame(width: 0, height: 0)` — that carries the
/// modifier. The anchor renders nothing visible; the actual dialog
/// content lives inside the modifier's trailing closure.
///
/// A future enhancement can hoist `HostDialog` modifiers up to the
/// nearest container parent (so they attach to a real view rather than
/// a Color.clear), but that requires a structural pass over the tree —
/// out of scope for this first cut.
///
/// ## Property handling
///
/// | Moslayout prop                  | SwiftUI                                                |
/// |---------------------------------|--------------------------------------------------------|
/// | `open: slot: x`                 | `isPresented: .constant(x)` (see binding note)         |
/// | `modal: true` (default)         | `.sheet(...)`                                          |
/// | `modal: false`                  | `.popover(...)`                                        |
/// | `title: "..."` / `title: slot:` | `.navigationTitle(...)` inside the content closure     |
/// | `dismiss-on-backdrop: false`    | `.interactiveDismissDisabled(true)` inside the closure |
/// | `onClose: emit: onX`            | `onDismiss: { dispatch(.x) }` (`.sheet` only)          |
///
/// ## Binding choice — `.constant(value)`
///
/// SwiftUI bindings need mutable state, but Mosaic components receive
/// slots as immutable `let`s. We follow the same `.constant(value)`
/// pattern `HostInput` uses: the host owns close-via-dispatch through
/// the UI24 Flux loop. A `@State` proxy that lifts the slot into
/// mutable local state is a documented future enhancement.
///
/// ## `.popover` and `onClose`
///
/// SwiftUI's `.popover(isPresented:content:)` does **not** accept an
/// `onDismiss:` closure (the API is `.popover(isPresented:attachmentAnchor:arrowEdge:content:)`).
/// When `modal: false`, the emitter still wires the content closure
/// but omits the `onDismiss` handler — the host should observe its own
/// `open` slot change and dispatch the close event itself.
///
/// ## Generated shape (modal)
///
/// ```swift
/// Color.clear.frame(width: 0, height: 0)
///     .sheet(isPresented: .constant(open), onDismiss: { dispatch(.close) }) {
///         VStack {
///             // children
///         }
///         .navigationTitle("Save changes?")
///         .interactiveDismissDisabled(true)
///     }
/// ```
fn emit_host_dialog(
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let mod_pad = " ".repeat(indent + 4);
    let inner_pad = " ".repeat(indent + 8);
    let body_pad = " ".repeat(indent + 12);

    // `open: slot: x` → `.constant(x)`. If unbound, fall back to
    // `.constant(false)` so the generated source still type-checks —
    // the host then has nothing to drive the dialog open, but the
    // file compiles.
    let open_binding = match find_slot_ref_prop(node, "open") {
        Some(slot) => {
            let camel = to_camel_case_first_lower(slot);
            validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
            format!(".constant({camel})")
        }
        None => ".constant(false)".to_string(),
    };

    // `modal: false` → `.popover(...)`; anything else (including unset
    // and `modal: true`) → `.sheet(...)`. The default is modal.
    let is_modal = !matches!(find_keyword_prop(node, "modal"), Some("false"));
    let presenter = if is_modal { "sheet" } else { "popover" };

    // `onClose` → `onDismiss:` closure. Only valid on `.sheet`;
    // `.popover` does not accept an `onDismiss` argument.
    let on_dismiss_clause = if is_modal {
        match find_emit_ref_prop(node, "onClose") {
            Some(emit_name) => {
                let case_name = to_camel_case_first_lower(&strip_on_prefix(emit_name));
                validate_emit_name(&case_name)?;
                format!(", onDismiss: {{ dispatch(.{case_name}) }}")
            }
            None => String::new(),
        }
    } else {
        String::new()
    };

    let mut out = String::new();
    // The invisible anchor view. `Color.clear` is a SwiftUI primitive
    // that renders nothing; `.frame(width: 0, height: 0)` shrinks it
    // to zero size so it occupies no layout space either.
    writeln!(out, "{pad}Color.clear.frame(width: 0, height: 0)").unwrap();
    writeln!(
        out,
        "{mod_pad}.{presenter}(isPresented: {open_binding}{on_dismiss_clause}) {{"
    )
    .unwrap();

    // Content closure: a VStack wrapping the children. Even with zero
    // children we emit the VStack so the modifier signature is correct.
    writeln!(out, "{inner_pad}VStack {{").unwrap();
    if !node.children.is_empty() {
        out.push_str(&emit_children(
            &node.children,
            indent + 12,
            part_styles,
            emits,
            None,
            for_payload,
            None,
        )?);
    }
    writeln!(out, "{inner_pad}}}").unwrap();

    // `title:` → `.navigationTitle(...)` on the VStack content. Accept
    // string literals and slot refs. The modifier is a no-op outside a
    // `NavigationStack` parent, so it's safe to always emit.
    if let Some(title) = find_string_prop(node, "title") {
        let escaped = escape_swift_string(title);
        writeln!(out, "{body_pad}.navigationTitle(\"{escaped}\")").unwrap();
    } else if let Some(slot) = find_slot_ref_prop(node, "title") {
        let camel = to_camel_case_first_lower(slot);
        validate_slot_or_field_name(&camel).map_err(PipelineEmitError::UnsafeSlotName)?;
        writeln!(out, "{body_pad}.navigationTitle({camel})").unwrap();
    }

    // `dismiss-on-backdrop: false` → `.interactiveDismissDisabled(true)`.
    // Any other value (including the default `true` and unset) lets
    // SwiftUI's default dismissal behaviour stand.
    if matches!(
        find_keyword_prop(node, "dismiss-on-backdrop"),
        Some("false")
    ) {
        writeln!(out, "{body_pad}.interactiveDismissDisabled(true)").unwrap();
    }

    writeln!(out, "{mod_pad}}}").unwrap();
    Ok(out)
}

/// Walk a `HostTableHead` / `HostTableBody` / `HostTableFoot` section,
/// emitting one `HStack { ... }` per `Row` child.
///
/// `bold` toggles whether each emitted `Text(...)` line inside the row
/// gets a `.bold()` modifier — true for header rows, false otherwise.
/// Non-`Row` children of a section are passed through the regular walker
/// so the file still compiles if an author puts (say) a `Divider` between
/// rows; an explicit comment is emitted documenting the unusual nesting.
// Threads the full row-lowering context through the section walk; splitting
// would obscure the flow.
#[allow(clippy::too_many_arguments)]
fn emit_table_section_rows(
    out: &mut String,
    section: &LayoutNode,
    indent: usize,
    bold: bool,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<(), PipelineEmitError> {
    let pad = " ".repeat(indent);

    for child in &section.children {
        if child.tag == "Row" {
            // Inside a HostTable every row is `HStack(spacing: 0)` so
            // cells sit flush — matching `border-collapse: collapse`
            // semantics from .msl.  Outside HostTable, `Row` keeps
            // SwiftUI's default 8pt HStack spacing (see [`emit_view_tree`]
            // and the regression test guarding that path).
            if child.children.is_empty() {
                writeln!(out, "{pad}HStack(spacing: 0) {{ }}").unwrap();
                continue;
            }
            writeln!(out, "{pad}HStack(spacing: 0) {{").unwrap();
            for cell in &child.children {
                // `emit_table_cell` dispatches to width-threading
                // [`emit_for_swift`] when the cell is a For with an
                // `index:` binding AND the table has a discovered
                // column-widths slot.  Other cells go through
                // [`emit_view_tree`] unchanged.
                let emitted =
                    emit_table_cell(cell, indent + 4, part_styles, emits, table_ctx, for_payload)?;
                if bold {
                    // Apply `.bold()` to every `Text(...)` line we just
                    // produced. We do this by string-rewriting the
                    // emitted child rather than threading a "bold" flag
                    // through the entire walker: header text content is
                    // the only case that needs it today, and keeping the
                    // bolding scope-local prevents the rest of the
                    // walker from carrying a styling parameter.
                    for line in emitted.lines() {
                        let trimmed = line.trim_start();
                        if trimmed.starts_with("Text(") || trimmed.starts_with("_mosaicText(") {
                            writeln!(out, "{line}.bold()").unwrap();
                        } else {
                            writeln!(out, "{line}").unwrap();
                        }
                    }
                } else {
                    out.push_str(&emitted);
                }
                // emit_view_tree already terminates each line with '\n';
                // the bold path uses writeln! which also terminates each
                // line. No additional newline needed here.
            }
            writeln!(out, "{pad}}}").unwrap();
        } else {
            // Non-Row child inside a table section. Pass through the
            // walker so e.g. a stray Divider still compiles, and prepend
            // a comment so the unusual nesting is visible.  We still
            // thread `table_ctx` so nested Rows (e.g. a `For
            // (each: viewport-rows) { Row [data-row] { For { Cell } } }`
            // body) can pick up `HStack(spacing: 0)` and width
            // threading on the inner cell Fors.
            writeln!(
                out,
                "{pad}// non-Row child '{}' in table section",
                child.tag
            )
            .unwrap();
            let emitted = emit_view_tree(
                child,
                indent,
                part_styles,
                emits,
                table_ctx,
                for_payload,
                None,
            )?;
            out.push_str(&emitted);
        }
    }
    Ok(())
}

// =====================================================================
// UI29 §3.1 / §3.2 — `For` / `If` meta-primitive emitters
// =====================================================================

/// Lower a UI29 `For` meta-primitive (§3.1) to SwiftUI's `ForEach`.
///
/// ## Lowering by shape
///
/// `For` accepts three structural props (validated upstream in
/// `moslayout-compiler::validate_for_node`):
///
/// - `each:`  a `SlotRef` or `Expr` evaluating to a list. SwiftUI's
///   `ForEach` needs an `id:` keypath so every element has a stable
///   identity across re-renders — we use `\.self` when only `as:` is
///   bound, and `\.offset` when `index:` is also bound (since we then
///   iterate `Array(<coll>.enumerated())`).
/// - `as:`    the per-element binding NAME visible inside the body.
/// - `index:` (optional) a second NAME bound to the integer index.
///
/// Two emission shapes, mirroring UI29 §3.1's example:
///
/// | shape              | SwiftUI                                                                 |
/// |--------------------|-------------------------------------------------------------------------|
/// | `as:` only         | `ForEach(<coll>, id: \.self) { <as> in <children> }`                    |
/// | `as:` + `index:`   | `ForEach(Array(<coll>.enumerated()), id: \.offset) { (<idx>, <as>) in <children> }` |
///
/// `<coll>` is either a camelCased Swift identifier (for `SlotRef`) or
/// the expression's source text verbatim (for `Expr`). The body is
/// recursed through [`emit_children`] so nested `If`/`Else` pairing
/// still works one level down.
/// `width_thread`: when true AND a [`TableContext::column_widths_slot`]
/// is live AND the For node has an `index:` binding, each iteration's
/// body gets a trailing `.frame(width: <slot>[Int(<idx>)])` modifier so
/// the generated SwiftUI cells take the column widths from the host's
/// `columnWidths` slot.  Callers set this flag only when the For is in
/// cell-position inside a HostTable Row; nested / outer Fors (e.g. the
/// `viewport-rows` iterator that produces rows, not cells) do not get
/// width threading.  See [`emit_table_cell`].
fn emit_for_swift(
    node: &LayoutNode,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
    width_thread: bool,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);

    // `each:` — required. `validate_for_node` guarantees SlotRef,
    // Expr, OR (UI29 §3.4) Keyword that names an enclosing For's
    // `as:`/`index:` binding. The emitter is defensive: if none of
    // those, fall back to an empty array literal so the generated
    // file still type-checks.
    let coll_expr = match node.props.iter().find(|p| p.name == "each") {
        Some(p) => match &p.value {
            LayoutPropValue::SlotRef(s) => to_camel_case_first_lower(s),
            LayoutPropValue::Expr(text) => text.clone(),
            // UI29 §3.4 — Keyword names an outer For's binding. The
            // moslayout validator has already verified the name is in
            // scope. The peer emitters (React, Qt, XAML) add an
            // explicit identifier check after camel-casing as
            // defense-in-depth; SwiftUI matches that pattern here.
            // Today's NAME lexer (`[a-zA-Z_][a-zA-Z0-9_-]*`) +
            // `to_camel_case_first_lower` cannot produce an unsafe
            // Swift identifier, but the explicit gate keeps the
            // emitter robust if the lexer's NAME ever loosens.
            LayoutPropValue::Keyword(name) => {
                let camel = to_camel_case_first_lower(name);
                if !is_safe_swift_identifier(&camel) {
                    return Err(PipelineEmitError::UnsafeSlotName(camel));
                }
                camel
            }
            _ => "[]".to_string(),
        },
        None => "[]".to_string(),
    };

    // `as:` — required, always a Keyword per UI29 §3.1 / `validate_for_node`.
    let as_name = find_keyword_prop(node, "as")
        .map(to_camel_case_first_lower)
        .unwrap_or_else(|| "item".to_string());

    // `index:` — optional, always a Keyword when present.
    let index_name = find_keyword_prop(node, "index").map(to_camel_case_first_lower);

    let (header, body_indent) = match &index_name {
        Some(idx) => (
            // With index: iterate over enumerated tuples and id on the
            // offset slot of `EnumeratedSequence.Element`.
            //
            // The closure parameter binds the offset as the
            // **Swift-shadowed** name `_swiftIdx<idx>` (an `Int`),
            // and we immediately re-bind `<idx>` itself to a `Double`
            // cast inside the body.  This sidesteps the Swift
            // type-checker's strict Int-vs-Double comparison: the
            // moslayout author typically writes expressions like
            // `( r == editRow && c == editCol )` where `editRow` is
            // a Double-typed `number` slot.  `Array.enumerated()`
            // yields an `Int` offset; Swift refuses
            // `Int == Double` without an explicit cast.  Shadowing
            // the binding as a Double lets the author's verbatim
            // expression text compile across every backend without
            // per-backend rewriting.
            //
            // The `_swiftIdx<idx>` binding is referenced exactly
            // once (in the `Double(...)` cast on the next line); the
            // moslayout NAME grammar `[a-zA-Z][a-zA-Z0-9]*(-...)*`
            // cannot produce a leading-underscore identifier, so
            // `_swiftIdx<idx>` is collision-free against any
            // author-supplied name.
            format!(
                "{pad}ForEach(Array({coll}.enumerated()), id: \\.offset) {{ (_swiftIdx{idx}, {asn}) in\n\
                 {pad}    let {idx}: Double = Double(_swiftIdx{idx})\n",
                coll = coll_expr,
                idx = idx,
                asn = as_name,
            ),
            indent + 4,
        ),
        None => (
            // Without index: iterate the collection directly, id on
            // self. `\.self` requires elements be `Hashable` — for
            // primitive Swift types this holds; for richer rows the
            // user is expected to switch to the indexed form.
            format!(
                "{pad}ForEach({coll}, id: \\.self) {{ {asn} in\n",
                coll = coll_expr,
                asn = as_name,
            ),
            indent + 4,
        ),
    };

    // -----------------------------------------------------------------
    // HostTable column-width threading.
    //
    // When this For sits in cell-position inside a HostTable Row AND the
    // enclosing TableContext carries a `column_widths_slot` AND we have
    // an `index:` binding, each iteration's cell view must take an
    // explicit column width (`columnWidths[Int(<idx>)]`) rather than
    // auto-sizing to its text content.
    //
    // We do NOT append a trailing `.frame(width:)` after the cell's own
    // modifier chain (that paints too late — the cell's `.background` /
    // `.border` would already have drawn around the text-sized box, and
    // a trailing width frame just re-centers that tiny painted box in a
    // wide invisible column).  Instead we thread the width EXPRESSION
    // into the body child's modifier chain via `injected_width`, where
    // it merges with the cell's own height + alignment and lands BEFORE
    // background/border.  See [`swiftui_modifier_chain`] and the
    // body-cell ordering fix in PR
    // feat/emit-swiftui-cell-fill-and-alignment.
    //
    // The injection is scoped to the For's DIRECT body children only;
    // anything nested deeper gets `None`.
    //
    // Discoverability gates (all must hold; otherwise existing behaviour
    // is preserved unchanged):
    //
    //   1. `width_thread` true (caller is [`emit_table_cell`]).
    //   2. `table_ctx` carries a `column_widths_slot`.
    //   3. The For has an `index:` binding (an `as:`-only For has no
    //      column index to address).
    //
    // The slot name has already been camel-cased and identifier-checked
    // when the TableContext was extracted in [`extract_table_context`].
    let width_expr: Option<String> = if width_thread {
        match (
            &index_name,
            table_ctx.and_then(|c| c.column_widths_slot.as_deref()),
        ) {
            (Some(idx), Some(slot)) => Some(format!("{slot}[Int({idx})]")),
            _ => None,
        }
    } else {
        None
    };

    let scoped_payload = Some(ForPayloadScope {
        item: as_name.as_str(),
        index: index_name
            .as_deref()
            .or(for_payload.and_then(|scope| scope.index)),
    });

    let mut out = header;
    if node.children.is_empty() {
        // Empty body — SwiftUI's view builder requires *something* in
        // the closure. `EmptyView()` is the canonical no-op.
        out.push_str(&format!("{}EmptyView()\n", " ".repeat(body_indent)));
    } else {
        out.push_str(&emit_children(
            &node.children,
            body_indent,
            part_styles,
            emits,
            table_ctx,
            scoped_payload,
            width_expr.as_deref(),
        )?);
    }

    out.push_str(&format!("{pad}}}\n"));
    Ok(out)
}

/// Lower a UI29 `If` (§3.2) — optionally paired with a following
/// `Else` sibling — to a Swift view-builder `if`/`else`.
///
/// SwiftUI's `ViewBuilder` supports `if cond { ... } else { ... }`
/// natively as long as the branches are themselves views; we lean on
/// that and emit Swift's control-flow form directly inside the
/// surrounding view block.
///
/// | shape                   | SwiftUI                                |
/// |-------------------------|----------------------------------------|
/// | `If { then }`           | `if cond { <then> }`                   |
/// | `If { then } Else { e }`| `if cond { <then> } else { <else> }`   |
///
/// `cond` is the camelCased name for a `SlotRef`, or the expression
/// source text for an `Expr`. Value expressions pass through the generated
/// `_mosaicTruthy` conversion because Mosaic permits text, number, list,
/// and node values in conditions while Swift only accepts `Bool`. Expressions
/// are isolated in a type-erased Group with collision-safe generated locals,
/// keeping Swift's constraint solver from absorbing the full `ViewBuilder`.
/// The branches are recursed through [`emit_children`] so nested
/// `If`/`Else` still pairs.
///
/// **The branch lives in a local function**, `func _mosaicBranch()`, inside
/// the immediately-invoked closure, exactly as ordinary nodes use
/// `func _mosaicNode()`. Swift type-checks a multi-statement closure together
/// with the expression that contains it (SE-0326). With the `if`/`else`
/// directly in the closure, an app shell's view chain
/// (`If a { } Else { If b { } Else { … } }`) grew the solver's problem at
/// every level. Trestle's seventh view tipped it over: "unable to type-check
/// this expression in reasonable time" in its SwiftUI release build. A local
/// function's body is checked on its own, so the chain's cost stops
/// compounding (`tests/nested_if_chain_typechecks.rs` pins a 10-deep chain).
///
/// ```swift
/// ({ () -> AnyView in
/// func _mosaicBranch() -> AnyView {
///     let _mosaicCondition: Bool = _mosaicTruthy(notesMode)
///     if _mosaicCondition { return AnyView(Group { … }) }
///     else { return AnyView(Group { … }) }
/// }
/// return _mosaicBranch()
/// })()
/// ```
fn emit_if_swift(
    if_node: &LayoutNode,
    else_node: Option<&LayoutNode>,
    indent: usize,
    part_styles: &PartStyleMap,
    emits: &[EmitDecl],
    table_ctx: Option<&TableContext>,
    for_payload: Option<ForPayloadScope<'_>>,
) -> Result<String, PipelineEmitError> {
    let pad = " ".repeat(indent);
    let closure_pad = " ".repeat(indent + 4);
    let return_pad = " ".repeat(indent + 8);
    let group_pad = " ".repeat(indent + 12);

    // `when:` — required. `validate_if_node` guarantees SlotRef or Expr,
    // but again be defensive: a missing `when:` becomes `false` so the
    // file still compiles (the body is unreachable but well-typed).
    let cond_bindings = match if_node.props.iter().find(|p| p.name == "when") {
        Some(p) => match &p.value {
            LayoutPropValue::SlotRef(s) => vec![format!(
                "let _mosaicCondition: Bool = _mosaicTruthy({})",
                to_camel_case_first_lower(s)
            )],
            LayoutPropValue::Expr(text) if swift_expression_is_boolean(text) => {
                swift_boolean_condition_bindings(text)
            }
            LayoutPropValue::Expr(text) => vec![
                format!("let _mosaicConditionValue = {text}"),
                "let _mosaicCondition: Bool = _mosaicTruthy(_mosaicConditionValue)".to_string(),
            ],
            _ => vec!["let _mosaicCondition: Bool = false".to_string()],
        },
        None => vec!["let _mosaicCondition: Bool = false".to_string()],
    };

    let mut out = format!("{pad}({{ () -> AnyView in\n{pad}func _mosaicBranch() -> AnyView {{\n");
    for binding in cond_bindings {
        writeln!(out, "{closure_pad}{binding}").unwrap();
    }
    out.push_str(&format!("{closure_pad}if _mosaicCondition {{\n"));
    if if_node.children.is_empty() {
        out.push_str(&format!("{return_pad}return AnyView(EmptyView())\n"));
    } else {
        out.push_str(&format!(
            "{return_pad}return AnyView(\n{group_pad}Group {{\n"
        ));
        out.push_str(&emit_children(
            &if_node.children,
            indent + 16,
            part_styles,
            emits,
            table_ctx,
            for_payload,
            None,
        )?);
        out.push_str(&format!("{group_pad}}}\n{return_pad})\n"));
    }

    if let Some(en) = else_node {
        out.push_str(&format!("{closure_pad}}} else {{\n"));
        if en.children.is_empty() {
            out.push_str(&format!("{return_pad}return AnyView(EmptyView())\n"));
        } else {
            out.push_str(&format!(
                "{return_pad}return AnyView(\n{group_pad}Group {{\n"
            ));
            out.push_str(&emit_children(
                &en.children,
                indent + 16,
                part_styles,
                emits,
                table_ctx,
                for_payload,
                None,
            )?);
            out.push_str(&format!("{group_pad}}}\n{return_pad})\n"));
        }
        out.push_str(&format!("{closure_pad}}}\n"));
    } else {
        out.push_str(&format!(
            "{closure_pad}}}\n{closure_pad}return AnyView(EmptyView())\n"
        ));
    }
    out.push_str(&format!("{pad}}}\n{pad}return _mosaicBranch()\n{pad}}})()\n"));

    Ok(out)
}

/// Mosaic allows scalar values in `If when:` but Swift only accepts `Bool`.
/// Comparisons and logical expressions already produce a Swift Bool and are
/// left untouched; wrapping those in an `Any` conversion inside a deeply
/// nested `ViewBuilder` can make Swift's constraint solver time out. This
/// scanner ignores quoted strings so a literal containing `==` is still
/// treated as a value that needs truthiness conversion.
fn swift_expression_is_boolean(text: &str) -> bool {
    let trimmed = text
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim();
    if trimmed == "true" || trimmed == "false" {
        return true;
    }

    let bytes = text.as_bytes();
    let mut in_string = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if byte == b'"' {
            in_string = true;
            i += 1;
            continue;
        }

        let next = bytes.get(i + 1).copied();
        if matches!(
            (byte, next),
            (b'=', Some(b'='))
                | (b'!', Some(b'='))
                | (b'<', Some(b'='))
                | (b'>', Some(b'='))
                | (b'&', Some(b'&'))
                | (b'|', Some(b'|'))
        ) || byte == b'<'
            || byte == b'>'
            || (byte == b'!' && next != Some(b'='))
        {
            return true;
        }
        i += 1;
    }
    false
}

/// Give every top-level logical operand its own explicitly typed local before
/// combining them. Large generated SwiftUI bodies otherwise make even a small
/// `a == b && c == d` expression exceed the constraint solver's time budget.
fn swift_boolean_condition_bindings(text: &str) -> Vec<String> {
    let text = strip_balanced_outer_parentheses(text);
    let (operands, operators) = split_top_level_logical_operators(text);
    let mut bindings = Vec::with_capacity(operands.len() + 1);
    for (index, operand) in operands.iter().enumerate() {
        bindings.push(format!(
            "let _mosaicCondition{index}: Bool = {}",
            operand.trim()
        ));
    }
    let mut combined = "let _mosaicCondition: Bool = ".to_string();
    for index in 0..operands.len() {
        if index > 0 {
            write!(combined, " {} ", operators[index - 1]).unwrap();
        }
        write!(combined, "_mosaicCondition{index}").unwrap();
    }
    bindings.push(combined);
    bindings
}

fn split_top_level_logical_operators(text: &str) -> (Vec<&str>, Vec<&'static str>) {
    let bytes = text.as_bytes();
    let mut operands = Vec::new();
    let mut operators = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut i = 0;
    while i + 1 < bytes.len() {
        let byte = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'&' if depth == 0 && bytes[i + 1] == b'&' => {
                operands.push(&text[start..i]);
                operators.push("&&");
                i += 1;
                start = i + 1;
            }
            b'|' if depth == 0 && bytes[i + 1] == b'|' => {
                operands.push(&text[start..i]);
                operators.push("||");
                i += 1;
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    operands.push(&text[start..]);
    (operands, operators)
}

fn strip_balanced_outer_parentheses(mut text: &str) -> &str {
    loop {
        let trimmed = text.trim();
        if !trimmed.starts_with('(') || !trimmed.ends_with(')') {
            return trimmed;
        }
        let bytes = trimmed.as_bytes();
        let mut depth = 0usize;
        let mut closes_at_end = false;
        let mut in_string = false;
        let mut escaped = false;
        for (index, byte) in bytes.iter().copied().enumerate() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == b'"' {
                    in_string = false;
                }
                continue;
            }
            match byte {
                b'"' => in_string = true,
                b'(' => depth += 1,
                b')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        closes_at_end = index == bytes.len() - 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        if !closes_at_end {
            return trimmed;
        }
        text = &trimmed[1..trimmed.len() - 1];
    }
}

// =====================================================================
// Type mapping (mosmodel SlotType -> Swift type)
// =====================================================================

/// Map a mosmodel slot type to its Swift surface type.
///
/// | mosmodel        | Swift              |
/// |-----------------|--------------------|
/// | `text`          | `String`           |
/// | `number`        | `Double`           |
/// | `bool`          | `Bool`             |
/// | `image`         | `String` (asset name or URL) |
/// | `color`         | `String` (hex / named) — `Color` once a parser lands |
/// | `node`          | `AnyView`          |
/// | `list<T>`       | `[<inner Swift type>]` |
/// | `<Component>`   | `AnyView` (named component types pass through) |
fn slot_type_to_swift(t: &SlotType) -> String {
    match t {
        SlotType::Text => "String".to_string(),
        // A one-of value is a name from a closed set, carried as a string.
        // Lowering it to a native enum is UI49 open question 2.
        SlotType::OneOf(_) => "String".to_string(),
        SlotType::Number => "Double".to_string(),
        SlotType::Bool => "Bool".to_string(),
        SlotType::Image => "String".to_string(),
        SlotType::Color => "String".to_string(),
        SlotType::Node => "AnyView".to_string(),
        SlotType::List(inner) => format!("[{}]", list_inner_to_swift(inner)),
        SlotType::Component(_) => "AnyView".to_string(),
    }
}

fn list_inner_to_swift(t: &ListInnerType) -> String {
    match t {
        ListInnerType::Text => "String".to_string(),
        ListInnerType::Number => "Double".to_string(),
        ListInnerType::Bool => "Bool".to_string(),
        ListInnerType::Image => "String".to_string(),
        ListInnerType::Color => "String".to_string(),
        ListInnerType::Node => "AnyView".to_string(),
        ListInnerType::Component(_) => "AnyView".to_string(),
        ListInnerType::List(deeper) => format!("[{}]", list_inner_to_swift(deeper)),
    }
}

/// Map a mosmodel emit payload type to its Swift type.
fn emit_payload_to_swift(t: &EmitPayloadType) -> String {
    match t {
        EmitPayloadType::Text => "String".to_string(),
        EmitPayloadType::Number => "Double".to_string(),
        EmitPayloadType::Bool => "Bool".to_string(),
        EmitPayloadType::Color => "String".to_string(),
        EmitPayloadType::Component(_) => "AnyView".to_string(),
    }
}

// =====================================================================
// Helpers — name conversion, safety, escaping
// =====================================================================

/// Find a prop on `node` whose value is a `String` literal. Returns the
/// unescaped inner text, or `None`.
fn find_prop_value<'a>(node: &'a LayoutNode, prop_name: &str) -> Option<&'a LayoutPropValue> {
    node.props
        .iter()
        .find(|p| p.name == prop_name)
        .map(|p| &p.value)
}

fn find_string_prop<'a>(node: &'a LayoutNode, prop_name: &str) -> Option<&'a str> {
    node.props.iter().find_map(|p| {
        if p.name == prop_name {
            if let LayoutPropValue::String(s) = &p.value {
                return Some(s.as_str());
            }
        }
        None
    })
}

/// Find a prop on `node` whose value is a `SlotRef`. Returns the slot's
/// kebab-case name (e.g. `display-name`), or `None`.
fn find_slot_ref_prop<'a>(node: &'a LayoutNode, prop_name: &str) -> Option<&'a str> {
    node.props.iter().find_map(|p| {
        if p.name == prop_name {
            if let LayoutPropValue::SlotRef(s) = &p.value {
                return Some(s.as_str());
            }
        }
        None
    })
}

/// Lower a host-owned native surface to the typed `AnyView` node supplied by
/// the component host. A missing binding remains an empty native view so
/// generated preview/project shells stay buildable before a host is attached.
fn emit_host_surface(node: &LayoutNode, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let expression = find_slot_ref_prop(node, "content")
        .map(to_camel_case_first_lower)
        .unwrap_or_else(|| "AnyView(EmptyView())".to_string());
    format!("{pad}{expression}\n")
}

/// Find a prop on `node` whose value is an `EmitRef`. Returns the emit's
/// camelCased name (e.g. `onTap`), or `None`.
fn find_emit_ref_prop<'a>(node: &'a LayoutNode, prop_name: &str) -> Option<&'a str> {
    node.props.iter().find_map(|p| {
        if p.name == prop_name {
            if let LayoutPropValue::EmitRef(s) = &p.value {
                return Some(s.as_str());
            }
        }
        None
    })
}

/// Find a prop on `node` whose value is a `Keyword`. Returns the keyword
/// string (e.g. `"true"`, `"false"`), or `None`.
fn find_keyword_prop<'a>(node: &'a LayoutNode, prop_name: &str) -> Option<&'a str> {
    node.props.iter().find_map(|p| {
        if p.name == prop_name {
            if let LayoutPropValue::Keyword(k) = &p.value {
                return Some(k.as_str());
            }
        }
        None
    })
}

/// Escape a string for embedding inside a Swift `"..."` literal.
///
/// Swift string literals escape `\` and `"` with a leading backslash;
/// newlines and tabs are preserved as the literal characters (Swift
/// accepts both).
fn escape_swift_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            // A single-line Swift string literal may not contain a raw line
            // break; one in a fixture or label used to break the generated
            // build (#15428 review). Escaped, it cannot end the literal.
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

/// Strip a leading `on` (case-insensitive). Mirrors React backend §5.
fn strip_on_prefix(s: &str) -> String {
    let bytes = s.as_bytes();
    if bytes.len() >= 2
        && (bytes[0] == b'o' || bytes[0] == b'O')
        && (bytes[1] == b'n' || bytes[1] == b'N')
    {
        s[2..].to_string()
    } else {
        s.to_string()
    }
}

/// Convert kebab-case to camelCase with the first character lowered.
///
/// | Input          | Output       |
/// |----------------|--------------|
/// | `avatar-url`   | `avatarUrl`  |
/// | `display-name` | `displayName`|
/// | `Navigate`     | `navigate`   |
/// | `formula`      | `formula`    |
fn to_camel_case_first_lower(s: &str) -> String {
    let mut out = String::new();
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

/// Validate that a slot or destructured-field name is a safe identifier.
/// Returns `Err(name)` on failure so the caller can wrap it in the
/// appropriate error variant.
fn validate_slot_or_field_name(s: &str) -> Result<(), String> {
    if is_safe_swift_identifier(s) {
        Ok(())
    } else {
        Err(s.to_string())
    }
}

/// Validate that an emit's lowered case name is a safe Swift identifier.
fn validate_emit_name(s: &str) -> Result<(), PipelineEmitError> {
    if !is_safe_swift_identifier(s) {
        return Err(PipelineEmitError::UnsafeEmitName(s.to_string()));
    }
    Ok(())
}

/// `true` iff `s` matches `[_a-zA-Z][_a-zA-Z0-9]*`. Swift allows a broader
/// identifier set (Unicode letters, etc.) but the safe ASCII subset is the
/// only thing the moslayout/mosmodel kebab-case grammar can produce after
/// camelCase conversion — anything else means the identifier was
/// hand-constructed and may be hostile.
fn is_safe_swift_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

// =====================================================================
// Tests
// =====================================================================

#[cfg(test)]
mod tests {
    // Tests build `EmitOptions::default()` then set one field; the sequential
    // form reads clearly and is behavior-identical to an initializer.
    #![allow(clippy::field_reassign_with_default)]
    use super::*;
    use moslayout_compiler::{LayoutNode, LayoutProp};
    use mosmodel_compiler::EmitParam;
    use mosstyle_compiler::{PartStyle, StateStyle, StyleDef, StyleProp, StyleTransition};

    /// A scratch-name nonce that is unique for every call in this process.
    ///
    /// The clock alone is not: macOS reports `SystemTime` in whole microseconds,
    /// so two tests running in parallel threads could read the same "nanos" and
    /// be handed the same directory, each seeing the other's files (this made
    /// `compose_fixtures` fail about one run in five). The counter makes every
    /// call distinct; the clock keeps names from a previous run apart.
    #[cfg(target_os = "macos")] // its only caller type-checks with the macOS SDK
    fn unique_nonce() -> String {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        format!("{nanos}-{n}")
    }

    // --- Story fixtures (#14459) ---------------------------------------

    /// A fixture value is written as a Swift literal of the slot's declared
    /// type. The fallback is passed to `MosaicHostValue.double`/`.bool`, so a
    /// numeric slot emitting `"42"` would not compile in the generated app.
    /// #15428: list fixtures render as Swift arrays; a mismatched shape keeps
    /// the sample.
    #[test]
    fn list_fixtures_render_as_swift_arrays() {
        let rows = mosmodel_compiler::SlotType::List(Box::new(mosmodel_compiler::ListInnerType::List(Box::new(mosmodel_compiler::ListInnerType::Text))));
        let text = mosmodel_compiler::SlotType::List(Box::new(mosmodel_compiler::ListInnerType::Text));
        assert_eq!(
            swift_literal_for_fixture(&rows, r#"[["Board","Board, selected"]]"#),
            r#"[["Board", "Board, selected"]]"#
        );
        assert_eq!(swift_literal_for_fixture(&text, r#"["a","b"]"#), r#"["a", "b"]"#);
        assert!(!swift_literal_for_fixture(&text, r#"["a\"b"]"#).contains("a\"b\""));
        assert_eq!(swift_literal_for_fixture(&rows, r#"["flat"]"#), "[]");
    }

    #[test]
    fn fixtures_render_as_typed_swift_literals() {
        assert_eq!(swift_literal_for_fixture(&SlotType::Bool, "true"), "true");
        assert_eq!(swift_literal_for_fixture(&SlotType::Number, "42"), "42");
        assert_eq!(
            swift_literal_for_fixture(&SlotType::Text, "hi"),
            "\"hi\"".to_string()
        );
        // Unparseable for its type becomes a quoted string rather than invalid
        // Swift. Rejecting it belongs to fixture validation (#14435).
        assert_eq!(
            swift_literal_for_fixture(&SlotType::Number, "abc"),
            "\"abc\"".to_string()
        );
    }

    /// A fixture containing a quote must be escaped, or it breaks out of the
    /// generated string literal.
    #[test]
    fn fixtures_are_escaped_in_swift_literals() {
        let out = swift_literal_for_fixture(&SlotType::Text, "a\"b");
        assert!(!out.contains("a\"b"), "raw quote must not survive: {out}");
    }

    /// A single-line Swift literal may not contain a raw line break; it must
    /// be escaped, or the generated app fails to build (#15428 review).
    #[test]
    fn line_breaks_are_escaped_in_swift_literals() {
        assert_eq!(escape_swift_string("a\nb\rc\td"), "a\\nb\\rc\\td");
    }


    // ---------------------------------------------------------------------
    // Test helpers — keep tests short by hiding the construction noise.
    // ---------------------------------------------------------------------

    fn typography_fixture(name: &str) -> (MosmodelComponent, LayoutDef, StyleDef) {
        let model = component(name, vec![slot("text-size", SlotType::Number, true)], vec![]);
        let nodes = ["Text", "HostInput", "HostButton", "HostTable"].into_iter().map(|tag| {
            let mut node = leaf(tag, vec![LayoutProp { name: "font-size".into(), value: LayoutPropValue::SlotRef("text-size".into()) }]);
            node.part_name = Some("type".into());
            if tag == "HostTable" { node.children.push(leaf("Text", vec![])); }
            node
        }).collect();
        let layout = layout_with(name, container_node("Column", nodes));
        let style = StyleDef { component_name: name.into(), parts: vec![PartStyle {
            name: "type".into(), base: vec![sp("font-size", "13px"), sp("font-family", "monospace")], states: vec![], transitions: vec![],
        }] };
        (model, layout, style)
    }

    #[test]
    fn typography_modifier_precedes_fallback_and_keeps_inherited_design() {
        let (m, l, s) = typography_fixture("Scaled");
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        assert_eq!(out.matches(".modifier(_MosaicFontSize(value: textSize))").count(), 4, "{out}");
        assert_eq!(out.matches(".environment(\\._mosaicFontDesign, .monospaced)").count(), 4, "{out}");
        assert!(out.find(".modifier(_MosaicFontSize(value: textSize))").unwrap() < out.find(".font(.system(size: 13").unwrap());
        assert!(out.contains("content.font(value.isFinite && value > 0"));
        assert!(out.contains(": inheritedFont)"));
    }

    #[test]
    fn invalid_typography_is_rejected_before_swift_emission() {
        for value in [LayoutPropValue::Number(0.0), LayoutPropValue::Number(-1.0), LayoutPropValue::Number(f64::NAN),
            LayoutPropValue::String("large".into()), LayoutPropValue::Expr("size * 2".into()), LayoutPropValue::SlotRef("bad;code".into())] {
            let l = layout_with("X", leaf("Text", vec![LayoutProp { name: "font-size".into(), value }]));
            assert!(matches!(from_pipeline(&component("X", vec![], vec![]), &l, &empty_style("X")), Err(PipelineEmitError::InvalidTypography(_))));
        }
        let mut node = leaf("Box", vec![LayoutProp { name: "font-size".into(), value: LayoutPropValue::Number(19.5) }]);
        assert!(!has_native_font_size(&node));
        node.tag = "Text".into();
        let out = from_pipeline(&component("X", vec![], vec![]), &layout_with("X", node), &empty_style("X")).unwrap().output;
        assert!(out.contains(".modifier(_MosaicFontSize(value: 19.5))"));
    }

    // Compile two generated files together: private helpers must coexist and
    // SwiftUI's real type checker must accept controls, fonts and key paths.
    #[cfg(target_os = "macos")]
    #[test]
    fn generated_typography_typechecks_with_swiftui() {
        let directory = std::env::temp_dir().join(format!("mosaic-swift-font-{}-{}", std::process::id(),
            unique_nonce()));
        std::fs::create_dir(&directory).unwrap();
        let mut paths = Vec::new();
        for name in ["ScaledFirst", "ScaledSecond"] {
            let (m, l, s) = typography_fixture(name);
            let path = directory.join(format!("{name}.swift"));
            std::fs::write(&path, from_pipeline(&m, &l, &s).unwrap().output).unwrap();
            paths.push(path);
        }
        let architecture = if std::env::consts::ARCH == "aarch64" { "arm64" } else { "x86_64" };
        let target = format!("{architecture}-apple-macosx14.0");
        let result = std::process::Command::new("xcrun").args(["swiftc", "-typecheck", "-parse-as-library", "-target", &target])
            .args(&paths).output().expect("macOS must provide SwiftUI and swiftc");
        std::fs::remove_dir_all(&directory).unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }

    fn empty_style(component: &str) -> StyleDef {
        StyleDef {
            component_name: component.to_string(),
            parts: Vec::new(),
        }
    }

    fn box_layout(component: &str) -> LayoutDef {
        LayoutDef {
            component_name: component.to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: None,
                props: Vec::new(),
                children: Vec::new(),
            },
        }
    }

    fn leaf(tag: &str, props: Vec<LayoutProp>) -> LayoutNode {
        LayoutNode {
            tag: tag.to_string(),
            part_name: None,
            props,
            children: Vec::new(),
        }
    }

    fn container_node(tag: &str, children: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: tag.to_string(),
            part_name: None,
            props: Vec::new(),
            children,
        }
    }

    fn layout_with(component: &str, root: LayoutNode) -> LayoutDef {
        LayoutDef {
            component_name: component.to_string(),
            root,
        }
    }

    fn component(name: &str, slots: Vec<SlotDecl>, emits: Vec<EmitDecl>) -> MosmodelComponent {
        MosmodelComponent {
            component: name.to_string(),
            slots,
            emits,
        }
    }

    fn slot(name: &str, t: SlotType, required: bool) -> SlotDecl {
        SlotDecl {
            name: name.to_string(),
            r#type: t,
            required,
            default: None,
        }
    }

    fn emit(name: &str, params: Vec<EmitParam>) -> EmitDecl {
        EmitDecl {
            name: name.to_string(),
            params,
        }
    }

    fn param(name: &str, t: EmitPayloadType) -> EmitParam {
        EmitParam {
            name: name.to_string(),
            r#type: t,
        }
    }

    fn prop_string(name: &str, value: &str) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value: LayoutPropValue::String(value.to_string()),
        }
    }

    fn prop_slot_ref(name: &str, slot: &str) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value: LayoutPropValue::SlotRef(slot.to_string()),
        }
    }

    fn prop_emit_ref(name: &str, emit_name: &str) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value: LayoutPropValue::EmitRef(emit_name.to_string()),
        }
    }

    fn prop_keyword(name: &str, keyword: &str) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value: LayoutPropValue::Keyword(keyword.to_string()),
        }
    }

    fn prop_expr(name: &str, text: &str) -> LayoutProp {
        LayoutProp {
            name: name.to_string(),
            value: LayoutPropValue::Expr(text.to_string()),
        }
    }

    fn navigation_split(props: Vec<LayoutProp>) -> LayoutNode {
        LayoutNode {
            tag: "HostNavigationSplit".to_string(),
            part_name: Some("app-shell".to_string()),
            props,
            children: vec![
                leaf("Text", vec![prop_string("content", "PANE-SIDE")]),
                leaf("Text", vec![prop_string("content", "DETAIL-SIDE")]),
            ],
        }
    }

    #[test]
    fn navigation_split_lowers_to_native_adaptive_swiftui_container() {
        let layout = layout_with(
            "Shell",
            navigation_split(vec![
                prop_string("pane-title", "Projects"),
                LayoutProp {
                    name: "pane-width".to_string(),
                    value: LayoutPropValue::Number(236.0),
                },
            ]),
        );
        let output = from_pipeline(
            &component("Shell", vec![], vec![]),
            &layout,
            &empty_style("Shell"),
        )
        .unwrap()
        .output;

        assert!(output.contains("NavigationSplitView {"), "{output}");
        assert!(output.contains(".navigationTitle(\"Projects\")"), "{output}");
        assert!(
            output.contains(".navigationSplitViewColumnWidth(ideal: 236)"),
            "{output}"
        );
        assert!(
            output.contains(".accessibilityIdentifier(\"app-shell\")"),
            "{output}"
        );

        let pane = output.find("PANE-SIDE").unwrap();
        let detail_boundary = output.find("} detail: {").unwrap();
        let detail = output.find("DETAIL-SIDE").unwrap();
        assert!(pane < detail_boundary && detail_boundary < detail, "{output}");
    }

    #[test]
    fn navigation_split_never_pins_all_columns_and_slot_title_stays_live() {
        let layout = layout_with(
            "Shell",
            navigation_split(vec![
                prop_slot_ref("pane-title", "pane-title"),
                prop_keyword("collapse", "never"),
            ]),
        );
        let output = from_pipeline(
            &component(
                "Shell",
                vec![slot("pane-title", SlotType::Text, true)],
                vec![],
            ),
            &layout,
            &empty_style("Shell"),
        )
        .unwrap()
        .output;

        assert!(
            output.contains("NavigationSplitView(columnVisibility: .constant(.all))"),
            "{output}"
        );
        assert!(output.contains(".navigationTitle(paneTitle)"), "{output}");
    }

    fn node_with_props(tag: &str, props: Vec<LayoutProp>, children: Vec<LayoutNode>) -> LayoutNode {
        LayoutNode {
            tag: tag.to_string(),
            part_name: None,
            props,
            children,
        }
    }

    // ---------------------------------------------------------------------
    // Test 1 — empty-layout component still produces a compilable file.
    //
    // A `Box {}` component with no slots must still emit a complete file
    // with `import SwiftUI`, the event enum, and the View struct.
    // ---------------------------------------------------------------------

    // UI48 ENV2: a layout variant shares an app with the default.
    #[test]
    fn variant_view_types_are_pascal_case_and_refuse_unusable_names() {
        assert_eq!(variant_view_type("EngramApp", "touch").as_deref(), Some("EngramAppTouchView"));
        assert_eq!(
            variant_view_type("TaskApp", "split-pane").as_deref(),
            Some("TaskAppSplitPaneView")
        );
        assert_eq!(variant_view_type("A", "v2").as_deref(), Some("AV2View"));
        for bad in ["", "-x", "x-", "a--b", "a.b", "a b", "a\"b", "ä"] {
            assert_eq!(variant_view_type("A", bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_variant_names_its_own_view_and_reuses_the_default_event_type() {
        let m = component("Grid", vec![], vec![]);
        let default = from_pipeline(&m, &box_layout("Grid"), &empty_style("Grid"))
            .unwrap()
            .output;
        let touch = from_pipeline_variant(&m, &box_layout("Grid"), &empty_style("Grid"), "touch")
            .unwrap()
            .output;
        assert!(default.contains("enum GridEvent"));
        assert!(default.contains("struct GridView: View {"));
        assert!(!touch.contains("enum GridEvent"), "{touch}");
        assert!(!touch.contains("extension GridEvent"), "{touch}");
        assert!(touch.contains("struct GridTouchView: View {"), "{touch}");
        assert!(touch.contains("let dispatch: (GridEvent) -> Void"), "{touch}");
        assert!(!touch.contains("struct GridView:"), "{touch}");
        assert!(matches!(
            from_pipeline_variant(&m, &box_layout("Grid"), &empty_style("Grid"), "bad name"),
            Err(PipelineEmitError::UnsafeVariantName(_))
        ));
    }

    #[test]
    fn empty_box_layout_compiles_clean() {
        let m = component("Empty", vec![], vec![]);
        let l = box_layout("Empty");
        let s = empty_style("Empty");
        let result = from_pipeline(&m, &l, &s).expect("emit ok");
        assert!(result.output.contains("import SwiftUI"));
        assert!(result.output.contains("enum EmptyEvent {}"));
        assert!(result.output.contains("struct EmptyView: View {"));
        assert!(result.output.contains("var body: some View {"));
        assert!(result.output.contains("Group { }"));
        assert_eq!(result.component_name, "Empty");
    }

    // ---------------------------------------------------------------------
    // Test 2 — slots become `let` properties with the right Swift types.
    //
    // Covers all primitive slot types in one pass: text, number, bool,
    // image, color, and list<text>.
    // ---------------------------------------------------------------------

    #[test]
    fn slots_render_as_let_properties_with_swift_types() {
        let m = component(
            "Profile",
            vec![
                slot("display-name", SlotType::Text, true),
                slot("age", SlotType::Number, true),
                slot("is-active", SlotType::Bool, true),
                slot("avatar-url", SlotType::Image, true),
                slot("tint", SlotType::Color, true),
                slot("tags", SlotType::List(Box::new(ListInnerType::Text)), true),
            ],
            vec![],
        );
        let l = box_layout("Profile");
        let out = from_pipeline(&m, &l, &empty_style("Profile"))
            .unwrap()
            .output;

        assert!(out.contains("let displayName: String"));
        assert!(out.contains("let age: Double"));
        assert!(out.contains("let isActive: Bool"));
        assert!(out.contains("let avatarUrl: String"));
        assert!(out.contains("let tint: String"));
        assert!(out.contains("let tags: [String]"));
        // Dispatch is always last (mirrors React backend convention).
        assert!(out.contains("let dispatch: (ProfileEvent) -> Void"));
    }

    // ---------------------------------------------------------------------
    // Test 3 — event enum: empty emit list produces `enum NameEvent {}`.
    //
    // Empty Swift enums cannot be instantiated, which is the SwiftUI
    // analog of TypeScript's `type NameEvent = never`.
    // ---------------------------------------------------------------------

    #[test]
    fn empty_emit_list_emits_uninhabitable_enum() {
        let m = component("Btn", vec![], vec![]);
        let out = from_pipeline(&m, &box_layout("Btn"), &empty_style("Btn"))
            .unwrap()
            .output;
        assert!(out.contains("enum BtnEvent {}"));
        assert!(out.contains("extension BtnEvent {"));
        assert!(out.contains("var mosaicName: String"));
        assert!(out.contains("var mosaicEnvelope: [String: Any]"));
        assert!(out.contains("switch self {"));
    }

    // ---------------------------------------------------------------------
    // Test 4 — event enum: one case per emit, in source order, with
    // payload-typed associated values.
    // ---------------------------------------------------------------------

    #[test]
    fn event_enum_has_one_case_per_emit_with_payloads() {
        let m = component(
            "Grid",
            vec![],
            vec![
                emit(
                    "onNavigate",
                    vec![
                        param("row", EmitPayloadType::Number),
                        param("col", EmitPayloadType::Number),
                    ],
                ),
                emit("onEditCommit", vec![param("value", EmitPayloadType::Text)]),
                emit("onClear", vec![]),
            ],
        );
        let out = from_pipeline(&m, &box_layout("Grid"), &empty_style("Grid"))
            .unwrap()
            .output;

        assert!(out.contains("case navigate(row: Double, col: Double)"));
        assert!(out.contains("case editCommit(value: String)"));
        assert!(out.contains("case clear"));
        assert!(out.contains("extension GridEvent {"));
        assert!(out.contains("var mosaicName: String"));
        assert!(out.contains("case .navigate(row: _, col: _): return \"onNavigate\""));
        assert!(out.contains("case .editCommit(value: _): return \"onEditCommit\""));
        assert!(out.contains("case .clear: return \"onClear\""));
        assert!(out.contains(
            "case let .navigate(row: row, col: col): return [\"row\": row, \"col\": col]"
        ));
        assert!(out.contains("case let .editCommit(value: value): return [\"value\": value]"));
        assert!(out.contains("case .clear: return [:]"));
        assert!(out.contains("envelope[\"event\"] = mosaicName"));
        // Source order is preserved.
        let nav = out.find("case navigate").expect("navigate present");
        let commit = out.find("case editCommit").expect("commit present");
        let clear = out.find("case clear").expect("clear present");
        assert!(nav < commit && commit < clear);
    }

    // ---------------------------------------------------------------------
    // Test 5 — primitive lowering: Box/Row/Column/Text/Spacer/Image/Divider.
    //
    // One assertion per primitive verifies the SwiftUI surface name. Box
    // → Group, Row → HStack, Column → VStack (legacy UI14 semantics —
    // see UI28 §2.2 TODO in the source), Text/Spacer/Image/Divider →
    // their corresponding SwiftUI built-ins.
    // ---------------------------------------------------------------------

    #[test]
    fn primitives_lower_to_correct_swiftui_views() {
        let cases: &[(&str, &str)] = &[
            ("Box", "Group {"),
            ("Row", "HStack {"),
            ("Column", "VStack {"),
            ("Spacer", "Spacer()"),
            ("Divider", "Divider()"),
        ];
        for (tag, expected) in cases {
            let layout = layout_with("X", container_node("Box", vec![leaf(tag, vec![])]));
            let out = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"))
                .unwrap()
                .output;
            // Containers print `{ }` for empty bodies (one space inside the
            // braces), so we use a strict prefix to allow either form.
            assert!(
                out.contains(expected)
                    || out.contains(&format!("{} }}", expected.trim_end_matches('{').trim())),
                "expected primitive {tag} to lower containing '{expected}', got:\n{out}"
            );
        }
    }

    // ---------------------------------------------------------------------
    // Test 6 — Text with a string-literal content prop emits a quoted
    // Swift literal with quotes / backslashes escaped.
    // ---------------------------------------------------------------------

    #[test]
    fn text_with_literal_content_emits_quoted_string() {
        let layout = layout_with(
            "Hello",
            container_node(
                "Box",
                vec![leaf("Text", vec![prop_string("content", "Hi \"world\"")])],
            ),
        );
        let out = from_pipeline(
            &component("Hello", vec![], vec![]),
            &layout,
            &empty_style("Hello"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(r#"Text("Hi \"world\"")"#),
            "expected escaped Swift literal, got:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 7 — Text with a slot-ref content prop references the camelCased
    // let property by name (no quotes — it's an identifier, not a literal).
    // ---------------------------------------------------------------------

    #[test]
    fn text_with_slot_ref_content_emits_identifier() {
        let layout = layout_with(
            "Label",
            container_node(
                "Box",
                vec![leaf("Text", vec![prop_slot_ref("content", "display-name")])],
            ),
        );
        let out = from_pipeline(
            &component(
                "Label",
                vec![slot("display-name", SlotType::Text, true)],
                vec![],
            ),
            &layout,
            &empty_style("Label"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("_mosaicText(displayName)"),
            "expected verbatim slot text, got:\n{out}"
        );
    }

    #[test]
    fn text_accessibility_metadata_lowers_to_native_modifiers() {
        let layout = layout_with(
            "Title",
            leaf(
                "Text",
                vec![
                    prop_string("content", "Visible title"),
                    prop_slot_ref("a11y-label", "spoken-title"),
                    prop_keyword("a11y-role", "heading"),
                ],
            ),
        );
        let out = from_pipeline(
            &component(
                "Title",
                vec![slot("spoken-title", SlotType::Text, true)],
                vec![],
            ),
            &layout,
            &empty_style("Title"),
        )
        .unwrap()
        .output;
        assert!(out.contains(
            "Text(\"Visible title\").accessibilityLabel(_mosaicText(spokenTitle)).accessibilityAddTraits(.isHeader)"
        ));

        let hidden = layout_with(
            "Decorative",
            leaf(
                "Text",
                vec![
                    prop_string("content", "Decoration"),
                    prop_keyword("a11y-hidden", "true"),
                ],
            ),
        );
        let hidden_out = from_pipeline(
            &component("Decorative", vec![], vec![]),
            &hidden,
            &empty_style("Decorative"),
        )
        .unwrap()
        .output;
        assert!(hidden_out.contains("Text(\"Decoration\").accessibilityHidden(true)"));
    }

    // ---------------------------------------------------------------------
    // Test 8 — Image lowers to `Image(systemName: "...")` placeholder,
    // pulling its symbol name from the `source` string prop if present, or
    // falling back to `photo` when no source is bound.
    // ---------------------------------------------------------------------

    #[test]
    fn image_lowers_to_system_name_with_source_fallback() {
        // Bound source.
        let layout = layout_with(
            "Pic",
            container_node(
                "Box",
                vec![leaf("Image", vec![prop_string("source", "star.fill")])],
            ),
        );
        let out = from_pipeline(
            &component("Pic", vec![], vec![]),
            &layout,
            &empty_style("Pic"),
        )
        .unwrap()
        .output;
        assert!(out.contains(r#"Image(systemName: "star.fill")"#));

        // Unbound source — falls back to "photo".
        let layout2 = layout_with("Pic2", container_node("Box", vec![leaf("Image", vec![])]));
        let out2 = from_pipeline(
            &component("Pic2", vec![], vec![]),
            &layout2,
            &empty_style("Pic2"),
        )
        .unwrap()
        .output;
        assert!(out2.contains(r#"Image(systemName: "photo")"#));
    }

    #[test]
    fn spinner_icon_uses_native_progress_with_accessible_default() {
        let layout = layout_with(
            "Spinner",
            container_node(
                "Stack",
                vec![leaf("Icon", vec![prop_string("glyph", "spinner")])],
            ),
        );
        let out = from_pipeline(
            &component("Spinner", vec![], vec![]),
            &layout,
            &empty_style("Spinner"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("ProgressView()"),
            "native spinner missing:\n{out}"
        );
        assert!(
            out.contains(".accessibilityLabel(Text(verbatim: \"Loading\"))"),
            "accessible spinner label missing:\n{out}"
        );
    }

    #[test]
    fn icon_maps_semantic_names_to_sf_symbols() {
        let layout = layout_with(
            "Favorite",
            container_node(
                "Box",
                vec![leaf("Icon", vec![prop_string("glyph", "favorite")])],
            ),
        );
        let out = from_pipeline(
            &component("Favorite", vec![], vec![]),
            &layout,
            &empty_style("Favorite"),
        )
        .unwrap()
        .output;
        assert!(out.contains("case \"star\", \"favorite\": return \"star.fill\""));
        assert!(out.contains("Image(systemName: _mosaicIconSymbol(\"favorite\"))"));
        assert!(out.contains(".accessibilityLabel(Text(verbatim: \"favorite\"))"));
    }

    #[test]
    fn icon_accepts_runtime_glyph_and_accessibility_label_slots() {
        let layout = layout_with(
            "RuntimeIcon",
            container_node(
                "Box",
                vec![leaf(
                    "Icon",
                    vec![
                        prop_slot_ref("glyph", "icon-name"),
                        prop_slot_ref("aria-label", "icon-label"),
                    ],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "RuntimeIcon",
                vec![
                    slot("icon-name", SlotType::Text, true),
                    slot("icon-label", SlotType::Text, true),
                ],
                vec![],
            ),
            &layout,
            &empty_style("RuntimeIcon"),
        )
        .unwrap()
        .output;
        assert!(out.contains("if iconName.trimmingCharacters"));
        assert!(out.contains("Image(systemName: _mosaicIconSymbol(iconName))"));
        assert!(out.contains(
            ".accessibilityLabel(Text(verbatim: (iconLabel.isEmpty ? iconName : iconLabel)))"
        ));
    }

    #[test]
    fn text_collection_access_uses_the_loops_int_index_shadow() {
        let indexed = leaf(
            "For",
            vec![
                prop_slot_ref("each", "headers"),
                LayoutProp {
                    name: "as".to_string(),
                    value: LayoutPropValue::Keyword("header".to_string()),
                },
                LayoutProp {
                    name: "index".to_string(),
                    value: LayoutPropValue::Keyword("i".to_string()),
                },
            ],
        );
        let mut indexed = indexed;
        indexed.children.push(leaf(
            "Text",
            vec![LayoutProp {
                name: "content".to_string(),
                value: LayoutPropValue::Expr("( bodies [ i ] )".to_string()),
            }],
        ));
        let layout = layout_with("Accordion", container_node("Column", vec![indexed]));
        let out = from_pipeline(
            &component(
                "Accordion",
                vec![
                    slot(
                        "headers",
                        SlotType::List(Box::new(ListInnerType::Text)),
                        false,
                    ),
                    slot(
                        "bodies",
                        SlotType::List(Box::new(ListInnerType::Text)),
                        false,
                    ),
                ],
                vec![],
            ),
            &layout,
            &empty_style("Accordion"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("_mosaicText(( bodies [_swiftIdxi] ))"),
            "collection access must use Swift's Int index shadow:\n{out}"
        );
        assert!(!out.contains("[ i ]"));
    }

    /// A bare-NAME `content:` becomes a Swift identifier, so a spelling that
    /// cannot be one is refused, the same gate the button-label and
    /// placeholder arms apply. The moslayout lexer cannot produce such a NAME
    /// today; this pins the defence if it ever loosens.
    #[test]
    fn text_bare_name_content_refuses_an_unsafe_identifier() {
        let layout = layout_with(
            "Hostile",
            container_node(
                "Column",
                vec![leaf("Text", vec![prop_keyword("content", "x\"); evil(\"")])],
            ),
        );
        let err = from_pipeline(
            &component("Hostile", vec![], vec![]),
            &layout,
            &empty_style("Hostile"),
        )
        .unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnsafeSlotName(_)),
            "unexpected error: {err:?}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 9 — kebab → camelCase across slot, emit, and emit-param names.
    //
    // The conversion rule is the same one the React backend ships, so the
    // generated property names line up byte-for-byte across backends.
    // ---------------------------------------------------------------------

    #[test]
    fn kebab_to_camel_case_across_names() {
        let m = component(
            "Form",
            vec![slot("first-name", SlotType::Text, true)],
            vec![emit(
                "onSubmit",
                vec![param("first-name", EmitPayloadType::Text)],
            )],
        );
        let out = from_pipeline(&m, &box_layout("Form"), &empty_style("Form"))
            .unwrap()
            .output;
        assert!(out.contains("let firstName: String"));
        // Emit case name: `onSubmit` strips `on` and lower-camels.
        assert!(out.contains("case submit(firstName: String)"));
    }

    // ---------------------------------------------------------------------
    // Test 10 — component name mismatch across the three IRs produces a
    // structured error rather than silently emitting a malformed file.
    // ---------------------------------------------------------------------

    #[test]
    fn component_name_mismatch_returns_error() {
        let m = component("Foo", vec![], vec![]);
        let l = box_layout("Bar");
        let s = empty_style("Foo");
        let err = from_pipeline(&m, &l, &s).expect_err("should reject");
        assert!(
            matches!(
                err,
                PipelineEmitError::ComponentNameMismatch { ref mosmodel, ref moslayout }
                    if mosmodel == "Foo" && moslayout == "Bar"
            ),
            "got: {err:?}"
        );
    }

    /// UI23 rule L2 comes first: a layout for another component that also
    /// has a bad `font-size` is reported as the wrong component.
    #[test]
    fn component_name_mismatch_is_reported_before_bad_typography() {
        let m = component("Foo", vec![], vec![]);
        let s = empty_style("Foo");
        let mut l = box_layout("Foo");
        l.root.props.push(LayoutProp {
            name: "font-size".into(),
            value: LayoutPropValue::Number(-1.0),
        });
        // The control: under matching names this tree is refused for its size.
        let err = from_pipeline(&m, &l, &s).expect_err("bad font-size");
        assert!(
            matches!(err, PipelineEmitError::InvalidTypography(_)),
            "got: {err:?}"
        );
        l.component_name = "Bar".into();
        let err = from_pipeline(&m, &l, &s).expect_err("wrong component");
        assert!(
            matches!(err, PipelineEmitError::ComponentNameMismatch { .. }),
            "got: {err:?}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 11 — unknown primitive (e.g. Scroll, Stack) returns
    // UnknownPrimitive rather than emitting a placeholder. The follow-up
    // PRs will add these one at a time; the error keeps callers honest
    // until then.
    // ---------------------------------------------------------------------

    #[test]
    fn unknown_primitive_returns_error() {
        let layout = layout_with("X", container_node("Box", vec![leaf("Scroll", vec![])]));
        let err = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"))
            .expect_err("Scroll is not yet supported");
        assert!(
            matches!(err, PipelineEmitError::UnknownPrimitive(ref t) if t == "Scroll"),
            "got: {err:?}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 12 — full smoke: a realistic component (Row containing Text +
    // Spacer + Text) produces a SwiftUI source string that begins with the
    // canonical header lines and contains every expected piece.
    // ---------------------------------------------------------------------

    #[test]
    fn full_smoke_test_realistic_component() {
        let m = component(
            "Header",
            vec![
                slot("title", SlotType::Text, true),
                slot("subtitle", SlotType::Text, true),
            ],
            vec![emit("onTap", vec![])],
        );
        let layout = layout_with(
            "Header",
            container_node(
                "Row",
                vec![
                    leaf("Text", vec![prop_slot_ref("content", "title")]),
                    leaf("Spacer", vec![]),
                    leaf("Text", vec![prop_slot_ref("content", "subtitle")]),
                ],
            ),
        );
        let out = from_pipeline(&m, &layout, &empty_style("Header"))
            .unwrap()
            .output;

        // Header lines in the expected order.
        let import_pos = out.find("import SwiftUI").expect("import present");
        let enum_pos = out.find("enum HeaderEvent {").expect("enum present");
        let struct_pos = out
            .find("struct HeaderView: View {")
            .expect("struct present");
        let body_pos = out.find("var body: some View {").expect("body present");
        assert!(import_pos < enum_pos && enum_pos < struct_pos && struct_pos < body_pos);

        // Emit case (void).
        assert!(out.contains("case tap"));
        // Slot properties.
        assert!(out.contains("let title: String"));
        assert!(out.contains("let subtitle: String"));
        // Dispatch property.
        assert!(out.contains("let dispatch: (HeaderEvent) -> Void"));
        // Layout body.
        assert!(out.contains("HStack {"));
        assert!(out.contains("_mosaicText(title)"));
        assert!(out.contains("Spacer()"));
        assert!(out.contains("_mosaicText(subtitle)"));
    }

    // ---------------------------------------------------------------------
    // Test 13 — version pin: the crate version is 0.5.0. Catches accidental
    // version bumps before they merge.
    // ---------------------------------------------------------------------

    #[test]
    fn version_is_0_5_0() {
        assert_eq!(env!("CARGO_PKG_VERSION"), "0.5.0");
    }

    // ---------------------------------------------------------------------
    // UI29 kernel partial — tests 14 through 21.
    //
    // These exercise the four primitives added in v0.2.0:
    // Stack → ZStack, HostScroll → ScrollView, HostInput → TextField,
    // HostButton → Button.
    // ---------------------------------------------------------------------

    // ---------------------------------------------------------------------
    // Test 14 — `Stack` primitive lowers to `ZStack { ... }`.
    //
    // Empty-children case mirrors the `Box → Group { }` empty-container
    // shape so the file still type-checks under SwiftUI's `some View`.
    // ---------------------------------------------------------------------

    #[test]
    fn stack_lowers_to_zstack() {
        let layout = layout_with("S", container_node("Box", vec![leaf("Stack", vec![])]));
        let out = from_pipeline(&component("S", vec![], vec![]), &layout, &empty_style("S"))
            .unwrap()
            .output;
        assert!(out.contains("ZStack { }"), "expected ZStack, got:\n{out}");
    }

    // ---------------------------------------------------------------------
    // Test 15 — `Stack` with children emits children inside the ZStack.
    //
    // Verifies the container path (not just the leaf path) and that the
    // child indent is +4 inside the ZStack body.
    // ---------------------------------------------------------------------

    #[test]
    fn stack_with_children_emits_children_inside() {
        let layout = layout_with(
            "Layered",
            container_node(
                "Stack",
                vec![
                    leaf("Text", vec![prop_string("content", "back")]),
                    leaf("Text", vec![prop_string("content", "front")]),
                ],
            ),
        );
        let out = from_pipeline(
            &component("Layered", vec![], vec![]),
            &layout,
            &empty_style("Layered"),
        )
        .unwrap()
        .output;
        assert!(out.contains("ZStack {"));
        assert!(out.contains(r#"Text("back")"#));
        assert!(out.contains(r#"Text("front")"#));
        // Ordering — back is layered first (z-order bottom), front on top.
        let back = out.find(r#"Text("back")"#).unwrap();
        let front = out.find(r#"Text("front")"#).unwrap();
        assert!(back < front);
    }

    // ---------------------------------------------------------------------
    // Test 16 — `HostInput` with `value` + `placeholder` emits
    // `TextField("placeholder", text: .constant(value))`.
    //
    // Documents the option-(a) binding choice: the slot flows through
    // `.constant(...)` so the host's flux dispatch loop owns updates.
    // ---------------------------------------------------------------------

    #[test]
    fn host_input_emits_textfield_with_constant_binding() {
        let layout = layout_with(
            "Form",
            container_node(
                "Box",
                vec![leaf(
                    "HostInput",
                    vec![
                        prop_string("placeholder", "Search…"),
                        prop_slot_ref("value", "query"),
                    ],
                )],
            ),
        );
        let out = from_pipeline(
            &component("Form", vec![slot("query", SlotType::Text, true)], vec![]),
            &layout,
            &empty_style("Form"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(r#"TextField("Search…", text: .constant(query))"#),
            "expected TextField with .constant binding, got:\n{out}"
        );
    }

    #[test]
    fn host_input_accessible_name_lowers_literal_and_slot_values() {
        let component = component(
            "Form",
            vec![slot("spoken-title", SlotType::Text, true)],
            vec![],
        );
        for (prop, expected) in [
            (
                prop_string("a11y-label", "Task name"),
                ".accessibilityLabel(Text(verbatim: \"Task name\"))",
            ),
            (
                prop_slot_ref("a11y-label", "spoken-title"),
                ".accessibilityLabel(_mosaicText(spokenTitle))",
            ),
        ] {
            let layout = layout_with(
                "Form",
                container_node("Box", vec![leaf("HostInput", vec![prop])]),
            );
            let out = from_pipeline(&component, &layout, &empty_style("Form"))
                .unwrap()
                .output;
            assert!(out.contains(expected), "expected {expected} in:\n{out}");
        }
    }

    #[test]
    fn host_input_part_name_becomes_accessibility_identifier() {
        let input = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: Some("address-input".to_string()),
            props: vec![prop_string("placeholder", "Enter a URL")],
            children: vec![],
        };
        let layout = layout_with("Form", container_node("Box", vec![input]));
        let out = from_pipeline(
            &component("Form", vec![], vec![]),
            &layout,
            &empty_style("Form"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(".accessibilityIdentifier(\"address-input\")"),
            "expected the MLL part name on the native TextField, got:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 16b — a `HostInput` with BOTH a `value` slot and an `onChange`
    // handler is EDITABLE: it lowers to a writable `Binding(get:set:)` whose
    // setter dispatches the change per keystroke (so the field can be typed
    // into), instead of the read-only `.constant(...)`. The separate
    // `.onChange(of:)` modifier is NOT emitted (the setter is the dispatch
    // path; emitting both would feed back).
    // ---------------------------------------------------------------------

    #[test]
    fn host_input_with_on_change_emits_editable_binding() {
        let layout = layout_with(
            "Form",
            container_node(
                "Box",
                vec![leaf(
                    "HostInput",
                    vec![
                        prop_string("placeholder", "Enter formula"),
                        prop_slot_ref("value", "formula"),
                        prop_emit_ref("onChange", "onFormulaChange"),
                    ],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "Form",
                vec![slot("formula", SlotType::Text, true)],
                vec![emit(
                    "onFormulaChange",
                    vec![param("value", EmitPayloadType::Text)],
                )],
            ),
            &layout,
            &empty_style("Form"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(
                "text: Binding(get: { formula }, set: { dispatch(.formulaChange(value: $0)) })"
            ),
            "expected an editable Binding setter, got:\n{out}"
        );
        assert!(
            !out.contains(".constant(formula)"),
            "editable input must not use a read-only .constant binding, got:\n{out}"
        );
        assert!(
            !out.contains(".onChange(of:"),
            "the setter is the dispatch path; no separate .onChange modifier, got:\n{out}"
        );
    }

    #[test]
    fn legacy_multiline_input_emits_accessible_text_editor() {
        let input = LayoutNode {
            tag: "Input".to_string(),
            part_name: Some("notes-body-input".to_string()),
            props: vec![
                prop_string("placeholder", "Write something…"),
                prop_slot_ref("value", "body-value"),
                prop_keyword("multiline", "true"),
                LayoutProp {
                    name: "max-length".to_string(),
                    value: LayoutPropValue::Number(2_000.0),
                },
                prop_emit_ref("onChange", "onBodyChange"),
            ],
            children: vec![],
        };
        let layout = layout_with("Notes", container_node("Box", vec![input]));
        let out = from_pipeline(
            &component(
                "Notes",
                vec![slot("body-value", SlotType::Text, true)],
                vec![emit(
                    "onBodyChange",
                    vec![param("value", EmitPayloadType::Text)],
                )],
            ),
            &layout,
            &empty_style("Notes"),
        )
        .unwrap()
        .output;

        assert!(out.contains("TextEditor(text: Binding(get: { bodyValue }"));
        assert!(out.contains("String($0.prefix(2000))"));
        assert!(out.contains("Text(\"Write something…\")"));
        assert!(out.contains(".accessibilityLabel(\"Write something…\")"));
        assert!(out.contains(".accessibilityIdentifier(\"notes-body-input\")"));
    }

    /// #15930 — a multiline `HostInput` is a `TextEditor`, like the legacy
    /// `Input`. SwiftUI sent every HostInput to the `TextField` path, so the
    /// note-type editor's card templates were single-line here.
    #[test]
    fn a_multiline_host_input_emits_a_text_editor_keeping_its_contract() {
        let input = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: Some("front-template-input".to_string()),
            props: vec![
                prop_slot_ref("value", "front-template"),
                prop_keyword("multiline", "true"),
                prop_string("placeholder", "{{Front}}"),
                prop_string("a11y-label", "Front template"),
                prop_keyword("auto-focus", "true"),
                prop_emit_ref("onChange", "onFrontChange"),
                prop_emit_ref("onCommit", "onSave"),
                prop_emit_ref("onCancel", "onDiscard"),
            ],
            children: vec![],
        };
        let out = from_pipeline(
            &component(
                "Editor",
                vec![slot("front-template", SlotType::Text, true)],
                vec![
                    emit("onFrontChange", vec![param("value", EmitPayloadType::Text)]),
                    emit("onSave", vec![]),
                    emit("onDiscard", vec![]),
                ],
            ),
            &layout_with("Editor", container_node("Box", vec![input])),
            &empty_style("Editor"),
        )
        .unwrap()
        .output;

        assert!(
            out.contains("TextEditor(text: Binding(get: { frontTemplate }, set: { dispatch(.frontChange(value: $0)) }))"),
            "got:\n{out}"
        );
        assert!(!out.contains("TextField("), "got:\n{out}");
        assert!(out.contains("Text(\"{{Front}}\")"), "placeholder overlay:\n{out}");
        assert!(
            out.contains(".accessibilityLabel(Text(verbatim: \"Front template\"))"),
            "got:\n{out}"
        );
        assert!(
            out.contains(".accessibilityIdentifier(\"front-template-input\")"),
            "got:\n{out}"
        );
        // Return is a line break in a TextEditor, so nothing commits on it;
        // Ctrl/Cmd+Return does instead (UI25 §4), through the generated
        // `_MosaicCommitChord` modifier.
        assert!(!out.contains(".onSubmit"), "got:\n{out}");
        assert!(
            out.contains(".modifier(_MosaicCommitChord { dispatch(.save) })"),
            "got:\n{out}"
        );
        assert_eq!(
            out.matches("private struct _MosaicCommitChord: ViewModifier {").count(),
            1,
            "got:\n{out}"
        );
        // Escape still cancels, guarded to macOS as on TextField.
        assert!(
            out.contains("#if os(macOS)\n") && out.contains(".onExitCommand { dispatch(.discard) }"),
            "got:\n{out}"
        );
        // `auto-focus` is keyed on the HostInput tag, not on TextField.
        assert!(out.contains(".focused($isFocused)"), "got:\n{out}");
    }

    /// UI25 §4 — the multi-line commit chord carries the same payload as
    /// the single-line `.onSubmit`: a text-payload `onCommit` gets the bound
    /// value. `onKeyPress` is macOS 14 / iOS 17, newer than the generated
    /// package's floor, so the helper checks availability itself and lets
    /// the chord through as `.ignored` unless Command or Control is held.
    #[test]
    fn a_multiline_field_commits_on_cmd_or_ctrl_return() {
        for tag in ["HostInput", "Input"] {
            let input = LayoutNode {
                tag: tag.to_string(),
                part_name: None,
                props: vec![
                    prop_slot_ref("value", "body"),
                    prop_keyword("multiline", "true"),
                    prop_emit_ref("onChange", "onBodyChange"),
                    prop_emit_ref("onCommit", "onSave"),
                ],
                children: vec![],
            };
            let out = from_pipeline(
                &component(
                    "Draft",
                    vec![slot("body", SlotType::Text, true)],
                    vec![
                        emit("onBodyChange", vec![param("value", EmitPayloadType::Text)]),
                        emit("onSave", vec![param("text", EmitPayloadType::Text)]),
                    ],
                ),
                &layout_with("Draft", container_node("Box", vec![input])),
                &empty_style("Draft"),
            )
            .unwrap()
            .output;
            assert!(
                out.contains(".modifier(_MosaicCommitChord { dispatch(.save(text: body)) })"),
                "{tag}: {out}"
            );
            for helper_line in [
                "if #available(macOS 14.0, iOS 17.0, *) {",
                "content.onKeyPress(keys: [.return, KeyEquivalent(\"\\u{3}\")], phases: .down) { press in",
                "guard press.modifiers.contains(.command) || press.modifiers.contains(.control) else {",
                "return .ignored",
                "return .handled",
            ] {
                assert!(out.contains(helper_line), "{tag}: `{helper_line}` in {out}");
            }
        }
    }

    /// The helper is emitted only when a text area commits.
    #[test]
    fn a_single_line_commit_emits_no_commit_chord_helper() {
        let input = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: None,
            props: vec![
                prop_slot_ref("value", "body"),
                prop_emit_ref("onCommit", "onSave"),
            ],
            children: vec![],
        };
        let out = from_pipeline(
            &component(
                "Draft",
                vec![slot("body", SlotType::Text, true)],
                vec![emit("onSave", vec![])],
            ),
            &layout_with("Draft", container_node("Box", vec![input])),
            &empty_style("Draft"),
        )
        .unwrap()
        .output;
        assert!(out.contains(".onSubmit { dispatch(.save) }"), "got:\n{out}");
        assert!(!out.contains("_MosaicCommitChord"), "got:\n{out}");
}

    /// Lower one text field with a slot-bound placeholder and return the
    /// generated Swift.
    fn text_field_with_placeholder(tag: &str, multiline: bool, placeholder: LayoutProp) -> String {
        let mut props = vec![prop_slot_ref("value", "front-template"), placeholder];
        if multiline {
            props.push(prop_keyword("multiline", "true"));
        }
        let input = LayoutNode {
            tag: tag.to_string(),
            part_name: Some("front-template-input".to_string()),
            props,
            children: vec![],
        };
        from_pipeline(
            &component(
                "Editor",
                vec![
                    slot("front-template", SlotType::Text, true),
                    slot("front-template-placeholder", SlotType::Text, true),
                ],
                vec![],
            ),
            &layout_with("Editor", container_node("Box", vec![input])),
            &empty_style("Editor"),
        )
        .unwrap()
        .output
    }

    /// A slot-bound placeholder is the `TextField` title. `TextField` takes
    /// any `StringProtocol` title, and `String(describing:)` makes that hold
    /// for whatever type the slot or binding has. This path read string
    /// literals only, so `placeholder : slot: x` (every toolkit `Input`)
    /// produced `TextField("", …)`, silently.
    #[test]
    fn a_slot_bound_placeholder_is_the_text_field_title() {
        for tag in ["HostInput", "Input"] {
            let out = text_field_with_placeholder(
                tag,
                false,
                prop_slot_ref("placeholder", "front-template-placeholder"),
            );
            assert!(
                out.contains(
                    "TextField(String(describing: frontTemplatePlaceholder), text: .constant(frontTemplate))"
                ),
                "{tag}:\n{out}"
            );
        }
    }

    /// The multiline (`TextEditor`) shape has no title, so the placeholder
    /// is an overlay shown while the value is empty, and the fallback
    /// accessible name. Both now come from the bound value; before, a
    /// slot-bound placeholder left the editor with neither
    /// (mosaic-pkg-note-type-editor's card templates).
    #[test]
    fn a_slot_bound_placeholder_is_the_text_editor_overlay_and_fallback_name() {
        for tag in ["HostInput", "Input"] {
            let out = text_field_with_placeholder(
                tag,
                true,
                prop_slot_ref("placeholder", "front-template-placeholder"),
            );
            assert!(
                out.contains("if frontTemplate.isEmpty {"),
                "{tag} overlay condition:\n{out}"
            );
            assert!(
                out.contains("Text(verbatim: String(describing: frontTemplatePlaceholder))\n"),
                "{tag} overlay text:\n{out}"
            );
            assert!(
                out.contains(
                    ".accessibilityLabel(Text(verbatim: String(describing: frontTemplatePlaceholder)))"
                ),
                "{tag} fallback name:\n{out}"
            );
        }
    }

    /// A `For` binding and a parenthesised expression reach the title the
    /// same way: `String(describing:)` around the authored expression.
    #[test]
    fn a_binding_or_expression_placeholder_is_the_text_field_title() {
        let out = text_field_with_placeholder("HostInput", false, prop_keyword("placeholder", "hint"));
        assert!(
            out.contains("TextField(String(describing: hint), text:"),
            "{out}"
        );
        let out = text_field_with_placeholder(
            "HostInput",
            false,
            prop_expr("placeholder", "( hints[0] )"),
        );
        assert!(
            out.contains("TextField(String(describing: ( hints[0] )), text:"),
            "{out}"
        );
    }

    /// A slot name that is not a Swift identifier is refused loudly, never
    /// spliced into the generated expression.
    #[test]
    fn an_unsafe_placeholder_slot_name_is_rejected() {
        let input = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: None,
            props: vec![prop_slot_ref("placeholder", "x), text: y); evil(")],
            children: vec![],
        };
        let err = from_pipeline(
            &component("Editor", vec![], vec![]),
            &layout_with("Editor", container_node("Box", vec![input])),
            &empty_style("Editor"),
        )
        .unwrap_err();
        assert!(
            matches!(err, PipelineEmitError::UnsafeSlotName(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn a_labelled_disabled_multiline_input_keeps_its_name_and_state() {
        // J3b-pre (#14416): the TextEditor path named itself with the
        // placeholder even when an `a11y-label` was authored, and read only
        // `read-only`, so `disabled` was dropped.
        let input = LayoutNode {
            tag: "Input".to_string(),
            part_name: None,
            props: vec![
                prop_string("placeholder", "Write…"),
                prop_string("a11y-label", "Entry body"),
                prop_slot_ref("value", "body"),
                prop_slot_ref("disabled", "locked"),
                prop_keyword("multiline", "true"),
            ],
            children: vec![],
        };
        let out = from_pipeline(
            &component(
                "Draft",
                vec![
                    slot("body", SlotType::Text, true),
                    slot("locked", SlotType::Bool, true),
                ],
                vec![],
            ),
            &layout_with("Draft", container_node("Box", vec![input])),
            &empty_style("Draft"),
        )
        .unwrap()
        .output;
        assert!(out.contains("TextEditor("), "got:\n{out}");
        assert!(
            out.contains(".accessibilityLabel(Text(verbatim: \"Entry body\"))"),
            "authored name:\n{out}"
        );
        assert!(!out.contains(".accessibilityLabel(\"Write…\")"), "not the placeholder:\n{out}");
        assert!(out.contains(".disabled(locked)"), "disabled honoured:\n{out}");
    }

    // ---------------------------------------------------------------------
    // Test 17 — `HostInput` with `read-only: true` emits the `.disabled(true)`
    // modifier on the TextField.
    //
    // Also exercises the slot-bound form (`read-only: slot: locked`) so
    // both branches of the `read-only` lookup are covered.
    // ---------------------------------------------------------------------

    #[test]
    fn host_input_read_only_emits_disabled_modifier() {
        // Literal `true` keyword form.
        let layout = layout_with(
            "F",
            container_node(
                "Box",
                vec![leaf(
                    "HostInput",
                    vec![
                        prop_slot_ref("value", "q"),
                        prop_keyword("read-only", "true"),
                    ],
                )],
            ),
        );
        let out = from_pipeline(
            &component("F", vec![slot("q", SlotType::Text, true)], vec![]),
            &layout,
            &empty_style("F"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(".disabled(true)"),
            "expected .disabled(true), got:\n{out}"
        );

        // Slot-bound form.
        let layout2 = layout_with(
            "G",
            container_node(
                "Box",
                vec![leaf(
                    "HostInput",
                    vec![
                        prop_slot_ref("value", "q"),
                        prop_slot_ref("read-only", "locked"),
                    ],
                )],
            ),
        );
        let out2 = from_pipeline(
            &component(
                "G",
                vec![
                    slot("q", SlotType::Text, true),
                    slot("locked", SlotType::Bool, true),
                ],
                vec![],
            ),
            &layout2,
            &empty_style("G"),
        )
        .unwrap()
        .output;
        assert!(
            out2.contains(".disabled(locked)"),
            "expected .disabled(locked), got:\n{out2}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 18 — `HostInput` with `onCommit: emit: onCommit` emits
    // `.onSubmit { dispatch(.commit(value: value)) }`.
    //
    // The `on` prefix is stripped + lower-camelCased, and the bound
    // `value` slot is threaded into the dispatch payload.
    // ---------------------------------------------------------------------

    #[test]
    fn host_input_on_commit_emits_on_submit_dispatch() {
        let layout = layout_with(
            "F",
            container_node(
                "Box",
                vec![leaf(
                    "HostInput",
                    vec![
                        prop_slot_ref("value", "value"),
                        prop_emit_ref("onCommit", "onCommit"),
                    ],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "F",
                vec![slot("value", SlotType::Text, true)],
                vec![emit(
                    "onCommit",
                    vec![param("value", EmitPayloadType::Text)],
                )],
            ),
            &layout,
            &empty_style("F"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(".onSubmit { dispatch(.commit(value: value)) }"),
            "expected payload-aware .onSubmit dispatch, got:\n{out}"
        );
    }

    #[test]
    fn host_input_void_commit_keeps_void_dispatch() {
        let layout = layout_with(
            "F",
            leaf(
                "HostInput",
                vec![
                    prop_slot_ref("value", "value"),
                    prop_emit_ref("onCommit", "onCommit"),
                ],
            ),
        );
        let out = from_pipeline(
            &component(
                "F",
                vec![slot("value", SlotType::Text, true)],
                vec![emit("onCommit", vec![])],
            ),
            &layout,
            &empty_style("F"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(".onSubmit { dispatch(.commit) }"),
            "expected void .onSubmit dispatch, got:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 18b — onCancel emits `.onExitCommand` guarded by
    // `#if os(macOS)`.
    //
    // `.onExitCommand` is macOS-only.  Emitting it unconditionally
    // broke iOS builds with "value of type ... has no member
    // 'onExitCommand'".  Now wrapped in a `#if os(macOS)` compile-time
    // guard so the same generated file targets the whole Apple
    // platform fleet — macOS, iOS, iPadOS, tvOS, watchOS.
    // ---------------------------------------------------------------------

    #[test]
    fn host_input_on_cancel_wraps_on_exit_command_in_os_macos_guard() {
        let layout = layout_with(
            "F",
            container_node(
                "Box",
                vec![leaf(
                    "HostInput",
                    vec![
                        prop_slot_ref("value", "value"),
                        prop_emit_ref("onCancel", "onCancel"),
                    ],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "F",
                vec![slot("value", SlotType::Text, true)],
                vec![emit("onCancel", vec![])],
            ),
            &layout,
            &empty_style("F"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("#if os(macOS)"),
            "expected #if os(macOS) guard around .onExitCommand, got:\n{out}"
        );
        assert!(
            out.contains(".onExitCommand { dispatch(.cancel) }"),
            "expected .onExitCommand dispatch inside the guard, got:\n{out}"
        );
        assert!(
            out.contains("#endif"),
            "expected #endif closing the guard, got:\n{out}"
        );
        // Regression: the guard must actually wrap onExitCommand,
        // not be elsewhere in the file.
        let if_pos = out.find("#if os(macOS)").unwrap();
        let cmd_pos = out.find(".onExitCommand").unwrap();
        let endif_pos = out.find("#endif").unwrap();
        assert!(
            if_pos < cmd_pos && cmd_pos < endif_pos,
            "expected #if/.onExitCommand/#endif in order:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 19 — `HostButton` with `label` + `onTap` produces the right
    // SwiftUI Button structure behind the concrete `_mosaicButton` helper.
    // The action closure dispatches `.tap`; the label is the slot value.
    // ---------------------------------------------------------------------

    #[test]
    fn host_button_emits_button_with_action_and_label() {
        let layout = layout_with(
            "Bar",
            container_node(
                "Box",
                vec![leaf(
                    "HostButton",
                    vec![
                        prop_slot_ref("label", "caption"),
                        prop_emit_ref("onTap", "onTap"),
                    ],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "Bar",
                vec![slot("caption", SlotType::Text, true)],
                vec![emit("onTap", vec![])],
            ),
            &layout,
            &empty_style("Bar"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("_mosaicButton(caption, action: { dispatch(.tap) })"),
            "expected concrete Button helper call, got:\n{out}"
        );
    }

    #[test]
    fn host_button_part_name_becomes_accessibility_identifier() {
        let button = LayoutNode {
            tag: "HostButton".to_string(),
            part_name: Some("go-button".to_string()),
            props: vec![prop_string("label", "Go")],
            children: vec![],
        };
        let layout = layout_with("Bar", container_node("Box", vec![button]));
        let out = from_pipeline(
            &component("Bar", vec![], vec![]),
            &layout,
            &empty_style("Bar"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(".accessibilityIdentifier(\"go-button\")"),
            "expected the MLL part name on the native Button, got:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 20 — `HostScroll` lowers to `ScrollView { ... }`.
    //
    // Like the other containers, the empty-children form prints
    // `ScrollView { }` so it still type-checks under SwiftUI's `some View`.
    // ---------------------------------------------------------------------

    #[test]
    fn host_button_on_click_emits_button_with_action_and_label() {
        let layout = layout_with(
            "Bar",
            container_node(
                "Box",
                vec![leaf(
                    "HostButton",
                    vec![
                        prop_slot_ref("label", "caption"),
                        prop_emit_ref("onClick", "onClick"),
                    ],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "Bar",
                vec![slot("caption", SlotType::Text, true)],
                vec![emit("onClick", vec![])],
            ),
            &layout,
            &empty_style("Bar"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("_mosaicButton(caption, action: { dispatch(.click) })"),
            "expected concrete Button helper call, got:\n{out}"
        );
    }

    #[test]
    fn host_button_inside_indexed_for_dispatches_index_payload() {
        let layout = layout_with(
            "ListGroup",
            container_node(
                "Column",
                vec![node_with_props(
                    "For",
                    vec![
                        prop_slot_ref("each", "items"),
                        prop_keyword("as", "item"),
                        prop_keyword("index", "i"),
                    ],
                    vec![leaf(
                        "HostButton",
                        vec![
                            prop_keyword("label", "item"),
                            prop_expr("a11y-label", "item"),
                            prop_emit_ref("onClick", "onSelect"),
                        ],
                    )],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "ListGroup",
                vec![slot(
                    "items",
                    SlotType::List(Box::new(ListInnerType::Text)),
                    true,
                )],
                vec![emit(
                    "onSelect",
                    vec![param("index", EmitPayloadType::Number)],
                )],
            ),
            &layout,
            &empty_style("ListGroup"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("let i: Double = Double(_swiftIdxi)"),
            "expected numeric For index binding, got:\n{out}"
        );
        assert!(
            out.contains("dispatch(.select(index: i))"),
            "expected HostButton to dispatch index payload, got:\n{out}"
        );
        assert!(
            out.contains("_mosaicButton(item, action:"),
            "expected HostButton label to use For item binding, got:\n{out}"
        );
        assert!(
            // An empty name falls back to the visible label (#15427).
            out.contains(".accessibilityLabel(_mosaicA11yName(item, fallback: item))"),
            "expected HostButton accessible name to use the For expression, got:\n{out}"
        );
    }

    /// UI29-2 §2.1.1: in a `For`, an `( index : number )` `onToggle` gets the
    /// row index, and a row expression drives the Toggle by truthiness.
    #[test]
    fn host_checkbox_inside_indexed_for_dispatches_index_payload() {
        let layout = layout_with(
            "Checklist",
            container_node(
                "Column",
                vec![node_with_props(
                    "For",
                    vec![
                        prop_slot_ref("each", "rows"),
                        prop_keyword("as", "row"),
                        prop_keyword("index", "i"),
                    ],
                    vec![leaf(
                        "HostCheckbox",
                        vec![
                            prop_expr("checked", "row[4]"),
                            prop_expr("label", "row[2]"),
                            prop_emit_ref("onToggle", "onToggle"),
                        ],
                    )],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "Checklist",
                vec![slot(
                    "rows",
                    SlotType::List(Box::new(ListInnerType::List(Box::new(
                        ListInnerType::Text,
                    )))),
                    true,
                )],
                vec![emit(
                    "onToggle",
                    vec![param("index", EmitPayloadType::Number)],
                )],
            ),
            &layout,
            &empty_style("Checklist"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(
                "Toggle(row[2], isOn: Binding(get: { _mosaicTruthy(row[4]) }, set: { _ in dispatch(.toggle(index: i)) }))"
            ),
            "expected an index-dispatching Toggle labelled by the row, got:\n{out}"
        );
    }

    #[test]
    fn host_button_inside_for_dispatches_text_item_payload() {
        let layout = layout_with(
            "SelectMenu",
            container_node(
                "Column",
                vec![node_with_props(
                    "For",
                    vec![
                        prop_slot_ref("each", "options"),
                        prop_keyword("as", "option"),
                    ],
                    vec![leaf(
                        "HostButton",
                        vec![
                            prop_keyword("label", "option"),
                            prop_emit_ref("onClick", "onChange"),
                        ],
                    )],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "SelectMenu",
                vec![slot(
                    "options",
                    SlotType::List(Box::new(ListInnerType::Text)),
                    true,
                )],
                vec![emit(
                    "onChange",
                    vec![param("value", EmitPayloadType::Text)],
                )],
            ),
            &layout,
            &empty_style("SelectMenu"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("dispatch(.change(value: option))"),
            "expected HostButton to dispatch item payload, got:\n{out}"
        );
        assert!(
            out.contains("_mosaicButton(option, action:"),
            "expected HostButton label to use For item binding, got:\n{out}"
        );
    }

    /// UI61 — the axis reaches the SwiftUI view. The vertical case must
    /// stay a BARE `ScrollView`: that is SwiftUI's own default and what
    /// every existing layout already emits, so a byte-identical vertical
    /// output is the promise that keeps shipped apps still.
    #[test]
    fn ui61_each_axis_selects_its_scroll_view_form() {
        let render = |axis: Option<&str>| {
            let mut root = container_node(
                "HostScroll",
                vec![leaf("Text", vec![prop_string("content", "row")])],
            );
            if let Some(a) = axis {
                root.props = vec![LayoutProp {
                    name: "axis".to_string(),
                    value: LayoutPropValue::Keyword(a.to_string()),
                }];
            }
            from_pipeline(
                &component("S", vec![], vec![]),
                &layout_with("S", root),
                &empty_style("S"),
            )
            .unwrap()
            .output
        };

        // Default and explicit `vertical` are the same text.
        assert_eq!(
            render(None),
            render(Some("vertical")),
            "an explicit `axis: vertical` must emit exactly the default"
        );
        let out = render(None);
        assert!(out.contains("ScrollView {"), "got:\n{out}");
        assert!(
            !out.contains("ScrollView(.horizontal)") && !out.contains("[.horizontal"),
            "the default must not name an axis, got:\n{out}"
        );

        let out = render(Some("horizontal"));
        assert!(out.contains("ScrollView(.horizontal) {"), "got:\n{out}");

        let out = render(Some("both"));
        assert!(
            out.contains("ScrollView([.horizontal, .vertical]) {"),
            "got:\n{out}"
        );
    }

    #[test]
    fn host_scroll_lowers_to_scroll_view() {
        let layout = layout_with(
            "S",
            container_node(
                "HostScroll",
                vec![leaf("Text", vec![prop_string("content", "row")])],
            ),
        );
        let out = from_pipeline(&component("S", vec![], vec![]), &layout, &empty_style("S"))
            .unwrap()
            .output;
        assert!(
            out.contains("ScrollView {"),
            "expected ScrollView, got:\n{out}"
        );
        assert!(out.contains(r#"Text("row")"#));
    }

    // ---------------------------------------------------------------------
    // Test 21 — the UI29 kernel primitives recognised through this PR
    // (Stack, HostScroll, HostInput, HostButton, HostTable, For, If, Else)
    // must NOT fire `UnknownPrimitive`. With U29-K-swiftui (this PR) the
    // For/If/Else meta-primitives now have lowerings too, so the
    // "deferred set" is empty. We still assert the recognised set so a
    // regression that drops a kernel tag is caught.
    // ---------------------------------------------------------------------

    #[test]
    fn ui29_kernel_recognised_set_and_deferred_set() {
        // Recognised leaf-shaped primitives — must NOT return
        // UnknownPrimitive. (For/If/Else require props to lower
        // cleanly, so they are exercised in their dedicated tests
        // above; here we just confirm the leaf-shaped kernel.)
        for tag in [
            "Stack",
            "HostScroll",
            "HostInput",
            "HostButton",
            "HostTable",
            "HostDialog",
        ] {
            let layout = layout_with("X", container_node("Box", vec![leaf(tag, vec![])]));
            let r = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"));
            assert!(
                r.is_ok(),
                "expected primitive {tag} to lower without error, got: {r:?}"
            );
        }

        // For/If/Else are now recognised; they no longer fire
        // UnknownPrimitive. We confirm propless For/If still lower
        // (defensively — `validate_for_node`/`validate_if_node` would
        // have flagged them upstream) and that orphan Else emits a
        // documenting comment instead of erroring.
        for tag in ["For", "If", "Else"] {
            let layout = layout_with("X", container_node("Box", vec![leaf(tag, vec![])]));
            let r = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"));
            assert!(
                r.is_ok(),
                "expected meta-primitive {tag} to lower (defensively) without error, got: {r:?}"
            );
        }
    }

    // ---------------------------------------------------------------------
    // UI29 kernel — HostTable tests (22 through 29).
    //
    // HostTable lowers to a `VStack(alignment: .leading, spacing: 0)` of
    // `HStack` rows. SwiftUI's data-driven `Table` view is deferred to a
    // follow-up that wires `For`-inside-table — see the doc comment on
    // [`emit_host_table`] for the rationale.
    // ---------------------------------------------------------------------

    /// Build a HostTable section node (`HostTableHead` / `HostTableBody` /
    /// `HostTableFoot`) from a list of `Row` children, where each row is
    /// itself a list of `Text` content cells.
    fn table_section(tag: &str, rows: Vec<Vec<&str>>) -> LayoutNode {
        let row_nodes = rows
            .into_iter()
            .map(|cells| {
                container_node(
                    "Row",
                    cells
                        .into_iter()
                        .map(|c| leaf("Text", vec![prop_string("content", c)]))
                        .collect(),
                )
            })
            .collect();
        container_node(tag, row_nodes)
    }

    fn canonical_dynamic_host_table() -> LayoutNode {
        let header_cells = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "headers"),
                prop_keyword("as", "header"),
                prop_keyword("index", "column"),
            ],
            vec![container_node(
                "Box",
                vec![leaf("Text", vec![prop_slot_ref("content", "header")])],
            )],
        );
        let body_cells = node_with_props(
            "For",
            vec![
                prop_keyword("each", "row"),
                prop_keyword("as", "value"),
                prop_keyword("index", "column"),
            ],
            vec![container_node(
                "Box",
                vec![leaf("Text", vec![prop_slot_ref("content", "value")])],
            )],
        );
        let mut body_row = container_node("Row", vec![body_cells]);
        body_row.part_name = Some("data-row".to_string());
        let body_rows = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "rows"),
                prop_keyword("as", "row"),
                prop_keyword("index", "row-index"),
            ],
            vec![body_row],
        );
        let column_widths = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "widths"),
                prop_keyword("as", "width"),
                prop_keyword("index", "column"),
            ],
            vec![leaf("Col", vec![])],
        );
        container_node(
            "HostTable",
            vec![
                container_node("HostTableColGroup", vec![column_widths]),
                container_node(
                    "HostTableHead",
                    vec![container_node("Row", vec![header_cells])],
                ),
                container_node("HostTableBody", vec![body_rows]),
            ],
        )
    }

    #[test]
    fn canonical_dynamic_host_table_emits_native_table_and_list_fallback() {
        let layout = layout_with(
            "Grid",
            container_node("Box", vec![canonical_dynamic_host_table()]),
        );
        let out = from_pipeline(
            &component(
                "Grid",
                vec![
                    slot(
                        "headers",
                        SlotType::List(Box::new(ListInnerType::Text)),
                        true,
                    ),
                    slot(
                        "rows",
                        SlotType::List(Box::new(ListInnerType::List(Box::new(
                            ListInnerType::Text,
                        )))),
                        true,
                    ),
                    slot(
                        "widths",
                        SlotType::List(Box::new(ListInnerType::Number)),
                        true,
                    ),
                ],
                vec![],
            ),
            &layout,
            &empty_style("Grid"),
        )
        .unwrap()
        .output;

        assert!(host_table_has_native_semantics(&layout.root.children[0]));
        assert!(out.contains("private struct _MosaicTableRow<Value>: Identifiable"));
        assert!(out.contains("if #available(macOS 14.4, iOS 17.4, *)"));
        assert!(out.contains("SwiftUI.Table(_mosaicTableRows)"));
        assert!(out.contains("TableColumnForEach(Array(headers.enumerated()), id: \\.offset)"));
        assert!(out.contains("TableColumn(_mosaicColumn.element)"));
        assert!(out.contains("let rowIndex: Double = Double(_mosaicRow.id)"));
        assert!(out.contains("let column: Double = Double(_mosaicColumn.offset)"));
        assert!(out.contains(
            ".width(_mosaicColumn.offset < widths.count ? widths[_mosaicColumn.offset] : nil)"
        ));
        assert!(out.contains("} else {"));
        assert!(out.contains("List {"));
    }

    #[test]
    fn unsupported_host_table_shape_keeps_structural_fallback_and_no_helper() {
        let table = container_node(
            "HostTable",
            vec![table_section("HostTableBody", vec![vec!["value"]])],
        );
        assert!(!host_table_has_native_semantics(&table));
        let layout = layout_with("Grid", container_node("Box", vec![table]));
        let out = from_pipeline(
            &component("Grid", vec![], vec![]),
            &layout,
            &empty_style("Grid"),
        )
        .unwrap()
        .output;
        assert!(out.contains("VStack(alignment: .leading, spacing: 0)"));
        assert!(!out.contains("_MosaicTableRow"));
        assert!(!out.contains("SwiftUI.Table"));

        let mut colliding_bindings = canonical_dynamic_host_table();
        let body_cells = &mut colliding_bindings.children[2].children[0].children[0].children[0];
        body_cells
            .props
            .iter_mut()
            .find(|prop| prop.name == "index")
            .expect("cell index")
            .value = LayoutPropValue::Keyword("row-index".to_string());
        assert!(
            !host_table_has_native_semantics(&colliding_bindings),
            "flattening nested loop scopes must not generate duplicate Swift locals"
        );
    }

    // ---------------------------------------------------------------------
    // Test 22 — empty HostTable emits an empty VStack.
    //
    // The `alignment: .leading, spacing: 0` arguments are part of the
    // generated source even for empty bodies, so downstream tooling can
    // grep for the canonical opener.
    // ---------------------------------------------------------------------

    #[test]
    fn host_table_empty_emits_vstack() {
        let layout = layout_with("T", container_node("Box", vec![leaf("HostTable", vec![])]));
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        assert!(
            out.contains("VStack(alignment: .leading, spacing: 0) { }"),
            "expected empty VStack, got:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 23 — HostTable with a HostTableHead emits an HStack whose Text
    // children carry a `.bold()` modifier.
    // ---------------------------------------------------------------------

    #[test]
    fn host_table_head_emits_bold_hstack() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![table_section("HostTableHead", vec![vec!["A", "B"]])],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        // HostTable rows now lower to `HStack(spacing: 0)` so cells sit
        // flush — matches the `border-collapse: collapse` semantics .msl
        // declares on the sheet part.  See the section walker for the
        // rationale.
        assert!(
            out.contains("HStack(spacing: 0) {"),
            "expected HStack(spacing: 0) opener, got:\n{out}"
        );
        assert!(
            out.contains(r#"Text("A")"#) && out.contains(".bold()"),
            "expected bold header text, got:\n{out}"
        );
        // Every header Text must carry `.bold()`.
        assert!(
            out.contains(r#"Text("A")"#) && out.contains(r#"Text("B")"#),
            "expected both header cells, got:\n{out}"
        );
        let bold_count = out.matches(".bold()").count();
        assert!(
            bold_count >= 2,
            "expected at least 2 .bold() modifiers (one per header cell), got {bold_count}:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 24 — HostTable with a HostTableBody emits HStack rows without
    // `.bold()`. Body rows are plain.
    // ---------------------------------------------------------------------

    #[test]
    fn host_table_body_emits_plain_hstack() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![table_section(
                        "HostTableBody",
                        vec![vec!["r1c1", "r1c2"], vec!["r2c1", "r2c2"]],
                    )],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        // Two HStacks (one per Row), four Texts total, no .bold().
        // HostTable rows use `HStack(spacing: 0)` per border-collapse
        // semantics — see [`emit_table_section_rows`].
        let hstack_count = out.matches("HStack(spacing: 0) {").count();
        assert_eq!(
            hstack_count, 2,
            "expected 2 HStacks, got {hstack_count}:\n{out}"
        );
        assert!(out.contains(r#"Text("r1c1")"#));
        assert!(out.contains(r#"Text("r2c2")"#));
        assert!(
            !out.contains(".bold()"),
            "body rows must not be bolded, got:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 25 — HostTable with a HostTableFoot is preceded by a `Divider`.
    //
    // The foot section is unconditionally separated from whatever came
    // before it (head, body, or nothing) by a visual divider.
    // ---------------------------------------------------------------------

    #[test]
    fn host_table_foot_is_preceded_by_divider() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![table_section("HostTableFoot", vec![vec!["total"]])],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        let divider_pos = out.find("Divider()").expect("Divider present");
        let foot_text = out.find(r#"Text("total")"#).expect("foot text present");
        assert!(
            divider_pos < foot_text,
            "Divider must precede foot row, got:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 26 — head + body together emit Head, then Divider, then Body.
    //
    // The Divider auto-inserts between head and the first non-head
    // section that follows it.
    // ---------------------------------------------------------------------

    #[test]
    fn host_table_head_then_body_emits_divider_between() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![
                        table_section("HostTableHead", vec![vec!["Name", "Age"]]),
                        table_section(
                            "HostTableBody",
                            vec![vec!["Alice", "30"], vec!["Bob", "25"]],
                        ),
                    ],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        let head_pos = out.find(r#"Text("Name")"#).expect("head present");
        let divider_pos = out.find("Divider()").expect("divider present");
        let body_pos = out.find(r#"Text("Alice")"#).expect("body present");
        assert!(
            head_pos < divider_pos && divider_pos < body_pos,
            "expected Head < Divider < Body ordering, got:\n{out}"
        );
        // Headers bolded, body rows not.
        assert!(out.contains(r#"Text("Name")"#) && out.contains(".bold()"));
        // The two body rows should not be bolded.
        let bold_count = out.matches(".bold()").count();
        assert_eq!(
            bold_count, 2,
            "expected 2 .bold() (one per header cell), got {bold_count}:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // Test 27 — HostTableColGroup nested under HostTable emits a Swift
    // comment (no SwiftUI analog) and does not break compilation.
    // ---------------------------------------------------------------------

    #[test]
    fn host_table_col_group_emits_comment() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![
                        container_node("HostTableColGroup", vec![]),
                        table_section("HostTableBody", vec![vec!["x"]]),
                    ],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        // ColGroup is now part of the column-widths threading pipeline;
        // the inline comment documents that intent (and that an empty
        // ColGroup falls back to no width threading).
        assert!(
            out.contains("// HostTableColGroup"),
            "expected ColGroup comment, got:\n{out}"
        );
        assert!(out.contains(r#"Text("x")"#));
    }

    // ---------------------------------------------------------------------
    // Test 28 — orphan HostTableHead (used outside any HostTable) emits a
    // self-documenting Swift comment rather than erroring. The Swift
    // comment is a statement-level no-op, so the file still type-checks.
    // ---------------------------------------------------------------------

    #[test]
    fn orphan_host_table_head_emits_comment_no_error() {
        let layout = layout_with(
            "T",
            container_node("Box", vec![leaf("HostTableHead", vec![])]),
        );
        let result = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"));
        let out = result.expect("orphan sub-tag must not error").output;
        assert!(
            out.contains("// HostTableHead outside HostTable — ignored"),
            "expected orphan sub-tag comment, got:\n{out}"
        );

        // Sanity: HostTableBody / HostTableFoot / HostTableColGroup
        // orphans take the same path.
        for tag in ["HostTableBody", "HostTableFoot", "HostTableColGroup"] {
            let layout = layout_with("T", container_node("Box", vec![leaf(tag, vec![])]));
            let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
                .expect("orphan sub-tag must not error")
                .output;
            assert!(
                out.contains(&format!("// {tag} outside HostTable — ignored")),
                "expected orphan comment for {tag}, got:\n{out}"
            );
        }
    }

    // ---------------------------------------------------------------------
    // Test 29 — `part_name` on a HostTable surfaces in the generated
    // source as a Swift comment `// part: <name>` directly preceding the
    // VStack. SwiftUI has no native equivalent of CSS `part`; a future
    // style-inlining PR can swap the comment for a real modifier.
    // ---------------------------------------------------------------------

    #[test]
    fn host_table_part_name_emits_comment_before_vstack() {
        let table_node = LayoutNode {
            tag: "HostTable".to_string(),
            part_name: Some("data-table".to_string()),
            props: Vec::new(),
            children: vec![table_section("HostTableBody", vec![vec!["x"]])],
        };
        let layout = layout_with("T", container_node("Box", vec![table_node]));
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        let part_pos = out
            .find("// part: data-table")
            .expect("part comment present");
        let vstack_pos = out
            .find("VStack(alignment: .leading, spacing: 0)")
            .expect("VStack present");
        assert!(
            part_pos < vstack_pos,
            "expected // part comment to precede VStack, got:\n{out}"
        );
    }

    // =================================================================
    // UI31 — HostTable a11y gate + RTL contract (SwiftUI backend)
    //
    // Mirrors the React (#4143), HTML (#4156), WebComponent (#4162),
    // Flutter (#4166), and Qt (#4185) precedents:
    //
    // - **A11y gate**: the SwiftUI lowering must continue to emit
    //   the structural VStack-of-HStack rows that VoiceOver and
    //   Switch Control walk as a coherent table. A flat ZStack
    //   would break that.
    // - **RTL gate**: when `dir:` is authored, the VStack carries
    //   `.environment(\.layoutDirection, .rightToLeft)` (or the
    //   matching `.leftToRight` / slot binding). Allow-list is
    //   `ltr|rtl|auto`; unknown keywords drop silently.
    // =================================================================

    /// Helper: build a `HostTable` with one `HostTableBody` row and a
    /// `dir:` prop set to the given value. Used as the fixture for
    /// the UI31 RTL tests.
    fn host_table_with_dir(value: LayoutPropValue) -> LayoutDef {
        let table_node = LayoutNode {
            tag: "HostTable".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "dir".to_string(),
                value,
            }],
            children: vec![table_section("HostTableBody", vec![vec!["x"]])],
        };
        layout_with("T", container_node("Box", vec![table_node]))
    }

    /// UI31 §3.1 a11y gate — `HostTable` MUST continue to lower to
    /// the structural `VStack(alignment: .leading, spacing: 0)` of
    /// `HStack` rows. A regression to a flat `ZStack` or `Group`
    /// would break VoiceOver's table-row traversal.
    #[test]
    fn ui31_a11y_host_table_uses_structural_vstack() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![table_section("HostTableBody", vec![vec!["a"]])],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        assert!(
            out.contains("VStack(alignment: .leading, spacing: 0)"),
            "HostTable must lower to VStack, got:\n{out}"
        );
        assert!(
            out.contains("HStack"),
            "HostTable body must include HStack rows, got:\n{out}"
        );
    }

    /// UI31 §3.2 RTL contract — `dir: rtl` keyword attaches
    /// `.environment(\.layoutDirection, .rightToLeft)` as a modifier
    /// on the VStack. SwiftUI's `Environment(\.layoutDirection)` is
    /// the canonical RTL knob; every horizontally-laid SwiftUI
    /// container respects it.
    #[test]
    fn ui31_rtl_host_table_dir_rtl_keyword_emits_environment_modifier() {
        let layout = host_table_with_dir(LayoutPropValue::Keyword("rtl".to_string()));
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        assert!(
            out.contains(".environment(\\.layoutDirection, .rightToLeft)"),
            "expected .environment(\\.layoutDirection, .rightToLeft), got:\n{out}"
        );
    }

    /// `dir: ltr` keyword emits the explicit-leftToRight form.
    /// Symmetry with the rtl test; explicit `.leftToRight` is the
    /// right thing when an author needs to override an ambient RTL
    /// ancestor (e.g. a HostTable inside a RTL window where they
    /// want this particular table to stay LTR — useful for data
    /// like number-heavy spreadsheets).
    #[test]
    fn ui31_rtl_host_table_dir_ltr_keyword_emits_left_to_right() {
        let layout = host_table_with_dir(LayoutPropValue::Keyword("ltr".to_string()));
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        assert!(
            out.contains(".environment(\\.layoutDirection, .leftToRight)"),
            "expected .environment(\\.layoutDirection, .leftToRight), got:\n{out}"
        );
    }

    /// `dir: auto` keyword is the spec-mandated "let the host
    /// decide". SwiftUI has no `.automatic` enum case for
    /// layoutDirection; the right behaviour is to NOT emit the
    /// modifier so the ambient `Environment(\.layoutDirection)`
    /// flows through unchanged. This matches the system locale → app
    /// → ancestor view cascade that SwiftUI uses by default.
    #[test]
    fn ui31_rtl_host_table_dir_auto_keyword_does_not_emit_modifier() {
        let layout = host_table_with_dir(LayoutPropValue::Keyword("auto".to_string()));
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        assert!(
            !out.contains(".environment(\\.layoutDirection"),
            "auto must NOT emit a layoutDirection modifier, got:\n{out}"
        );
        assert!(
            out.contains("VStack(alignment: .leading, spacing: 0)"),
            "bare VStack should still render, got:\n{out}"
        );
    }

    /// `dir: slot: layout-direction` interpolates the bound slot
    /// (camel-cased to `layoutDirection`) into the modifier. The
    /// slot is expected to evaluate to a `LayoutDirection`; this is
    /// the contract the host must honour. Slot name goes through
    /// `is_safe_swift_identifier` so it can't smuggle malicious
    /// Swift through the modifier's expression position.
    #[test]
    fn ui31_rtl_host_table_dir_slot_ref_interpolates_camel_case_identifier() {
        let table_node = LayoutNode {
            tag: "HostTable".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "dir".to_string(),
                value: LayoutPropValue::SlotRef("layout-direction".to_string()),
            }],
            children: vec![table_section("HostTableBody", vec![vec!["x"]])],
        };
        let layout = layout_with("T", container_node("Box", vec![table_node]));
        let out = from_pipeline(
            &component(
                "T",
                vec![slot("layout-direction", SlotType::Text, true)],
                vec![],
            ),
            &layout,
            &empty_style("T"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(".environment(\\.layoutDirection, layoutDirection)"),
            "expected .environment(\\.layoutDirection, layoutDirection), got:\n{out}"
        );
    }

    /// Unknown `dir:` keywords (anything outside the `ltr|rtl|auto`
    /// allow-list) MUST drop silently. This is the security gate:
    /// an attacker-controlled keyword cannot inject Swift code
    /// because it never reaches the format string. Test payload
    /// `".rightToLeft).onAppear { pwn() }"` is specifically shaped
    /// to break out of the modifier-call argument list if naively
    /// interpolated.
    #[test]
    fn ui31_rtl_host_table_unknown_dir_keyword_drops_silently() {
        let layout = host_table_with_dir(LayoutPropValue::Keyword(
            ".rightToLeft).onAppear { pwn() }".to_string(),
        ));
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        assert!(
            !out.contains("pwn()"),
            "unknown keyword payload must not appear, got:\n{out}"
        );
        assert!(
            !out.contains(".environment(\\.layoutDirection"),
            "unknown keyword must NOT emit a modifier, got:\n{out}"
        );
        assert!(
            out.contains("VStack(alignment: .leading, spacing: 0)"),
            "bare VStack should still render, got:\n{out}"
        );
    }

    /// Regression guard — `HostTable` with no `dir:` prop emits no
    /// `.environment(\.layoutDirection ...)` line. A future
    /// refactor that always-emits would break authors who rely on
    /// the ambient Environment value.
    #[test]
    fn ui31_rtl_host_table_without_dir_prop_emits_no_modifier() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![table_section("HostTableBody", vec![vec!["x"]])],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        assert!(
            !out.contains(".environment(\\.layoutDirection"),
            "no layoutDirection modifier expected when dir absent, got:\n{out}"
        );
    }

    // =================================================================
    // UI29 §3.1 — `For` meta-primitive tests
    // =================================================================

    // -----------------------------------------------------------------
    // Test 30 — `For (each: slot: rows, as: row) { Text "x" }` lowers
    // to `ForEach(rows, id: \.self) { row in Text("x") }`. The id
    // keypath is `\.self` (not `.offset`) because no `index:` is bound.
    // -----------------------------------------------------------------

    #[test]
    fn for_with_slot_each_emits_foreach_id_self() {
        let for_node = node_with_props(
            "For",
            vec![prop_slot_ref("each", "rows"), prop_keyword("as", "row")],
            vec![leaf("Text", vec![prop_string("content", "x")])],
        );
        let layout = layout_with("C", container_node("Box", vec![for_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("ForEach(rows, id: \\.self) { row in"),
            "expected ForEach with \\.self id, got:\n{out}"
        );
        assert!(
            out.contains("Text(\"x\")"),
            "expected body Text, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 31 — Adding `index: r` switches the lowering to
    // `ForEach(Array(rows.enumerated()), id: \.offset) { (r, row) in
    // ... }`. The enumerated form is the only way to get an integer
    // index out of SwiftUI's ForEach without a separate Range.
    // -----------------------------------------------------------------

    #[test]
    fn for_with_index_emits_enumerated_array() {
        let for_node = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "rows"),
                prop_keyword("as", "row"),
                prop_keyword("index", "r"),
            ],
            vec![leaf("Text", vec![prop_string("content", "x")])],
        );
        let layout = layout_with("C", container_node("Box", vec![for_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        // The closure parameter binds the offset under a
        // Swift-shadowed name and the body re-binds the
        // moslayout-author's `index:` identifier (here `r`) to a
        // `Double` cast.  See `emit_for_swift` for the rationale —
        // Swift refuses `Int == Double` so we lift the index into
        // `Double` to make verbatim Expr text like
        // `( r == editRow && c == editCol )` compile across every
        // backend.
        assert!(
            out.contains("ForEach(Array(rows.enumerated()), id: \\.offset) { (_swiftIdxr, row) in"),
            "expected enumerated ForEach with shadowed Int offset, got:\n{out}"
        );
        assert!(
            out.contains("let r: Double = Double(_swiftIdxr)"),
            "expected explicit Double cast of index binding, got:\n{out}"
        );
    }

    /// The Int→Double cast lets a verbatim Expr referencing both
    /// the index and a `number` slot compile cleanly.  Pins the
    /// fix on the visicalc-style cell-edit predicate shape.
    #[test]
    fn for_with_index_and_double_slot_comparison_compiles() {
        let cell = node_with_props(
            "Box",
            vec![LayoutProp {
                name: "state-when-editing".to_string(),
                value: LayoutPropValue::Expr("( r == editRow && c == editCol )".to_string()),
            }],
            vec![],
        );
        let inner = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "row"),
                prop_keyword("as", "v"),
                prop_keyword("index", "c"),
            ],
            vec![cell],
        );
        let outer = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "rows"),
                prop_keyword("as", "row"),
                prop_keyword("index", "r"),
            ],
            vec![inner],
        );
        let layout = layout_with("Grid", container_node("Box", vec![outer]));
        let out = from_pipeline(
            &component(
                "Grid",
                vec![
                    slot("edit-row", SlotType::Number, true),
                    slot("edit-col", SlotType::Number, true),
                    slot("rows", SlotType::List(Box::new(ListInnerType::Text)), true),
                ],
                vec![],
            ),
            &layout,
            &empty_style("Grid"),
        )
        .unwrap()
        .output;
        // Both outer and inner indices must be cast to Double so the
        // expression's `r == editRow && c == editCol` compares
        // Double-to-Double on both sides.
        assert!(out.contains("let r: Double = Double(_swiftIdxr)"));
        assert!(out.contains("let c: Double = Double(_swiftIdxc)"));
    }

    // -----------------------------------------------------------------
    // Test 32 — `each: <expr>` passes the expression source text
    // through verbatim. UI29 §3.3 stores Expr-valued props as the
    // reconstructed source substring; the backend cannot interpret
    // them, only embed them.
    // -----------------------------------------------------------------

    #[test]
    fn for_with_expr_each_emits_verbatim() {
        let for_node = node_with_props(
            "For",
            vec![prop_expr("each", "cols.visible"), prop_keyword("as", "col")],
            vec![leaf("Text", vec![prop_string("content", "x")])],
        );
        let layout = layout_with("C", container_node("Box", vec![for_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("ForEach(cols.visible, id: \\.self) { col in"),
            "expected expr passed verbatim into ForEach, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 33 — A body that references the `as`-bound name (here as a
    // `Text content: slot: row` placeholder, where the slot name
    // happens to match) emits the camelCased identifier. The point of
    // this test is to confirm the binding name `row` appears in the
    // generated closure header and is therefore usable from the body.
    // -----------------------------------------------------------------

    #[test]
    fn for_body_uses_as_bound_name_as_identifier() {
        let for_node = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "rows"),
                prop_keyword("as", "row-item"),
            ],
            vec![leaf("Text", vec![prop_slot_ref("content", "row-item")])],
        );
        let layout = layout_with("C", container_node("Box", vec![for_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        // `row-item` camelCases to `rowItem` for both the closure
        // parameter and the body reference.
        assert!(
            out.contains("{ rowItem in"),
            "expected camelCased as-binding in closure header, got:\n{out}"
        );
        assert!(
            out.contains("_mosaicText(rowItem)"),
            "expected camelCased as-binding referenced in body, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 34 — Nested `For`s. The outer loop's body contains an inner
    // For, and both should appear in the generated source with proper
    // nesting and distinct bindings.
    // -----------------------------------------------------------------

    #[test]
    fn nested_for_loops_compose() {
        let inner_for = node_with_props(
            "For",
            vec![prop_slot_ref("each", "cols"), prop_keyword("as", "col")],
            vec![leaf("Text", vec![prop_string("content", "c")])],
        );
        let outer_for = node_with_props(
            "For",
            vec![prop_slot_ref("each", "rows"), prop_keyword("as", "row")],
            vec![inner_for],
        );
        let layout = layout_with("C", container_node("Box", vec![outer_for]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        let outer = out
            .find("ForEach(rows, id: \\.self) { row in")
            .expect("outer ForEach present");
        let inner = out
            .find("ForEach(cols, id: \\.self) { col in")
            .expect("inner ForEach present");
        assert!(
            outer < inner,
            "expected outer ForEach to precede inner, got:\n{out}"
        );
    }

    // =================================================================
    // UI29 §3.2 — `If` / `Else` meta-primitive tests
    // =================================================================

    // -----------------------------------------------------------------
    // Test 35 — `If (when: slot: editing) { Text "x" }` with no Else
    // sibling lowers to a single `if cond { ... }` block.
    // -----------------------------------------------------------------

    #[test]
    fn if_without_else_emits_if_only() {
        let if_node = node_with_props(
            "If",
            vec![prop_slot_ref("when", "editing")],
            vec![leaf("Text", vec![prop_string("content", "x")])],
        );
        let layout = layout_with("C", container_node("Box", vec![if_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("let _mosaicCondition: Bool = _mosaicTruthy(editing)"),
            "expected truthiness-lowered if header, got:\n{out}"
        );
        assert!(
            out.contains("Text(\"x\")"),
            "expected then-branch Text, got:\n{out}"
        );
        assert!(
            !out.contains("} else {"),
            "expected no else clause, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 36 — `If { then } Else { else }` siblings are paired by
    // `emit_children` into a single `if cond { ... } else { ... }`
    // block. The Else is consumed when the If is processed; the
    // `emit_view_tree` walker never sees it as a standalone node.
    // -----------------------------------------------------------------

    #[test]
    fn if_with_else_emits_paired_block() {
        let if_node = node_with_props(
            "If",
            vec![prop_slot_ref("when", "editing")],
            vec![leaf("Text", vec![prop_string("content", "edit")])],
        );
        let else_node = node_with_props(
            "Else",
            vec![],
            vec![leaf("Text", vec![prop_string("content", "view")])],
        );
        let layout = layout_with("C", container_node("Box", vec![if_node, else_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("let _mosaicCondition: Bool = _mosaicTruthy(editing)"),
            "expected if header, got:\n{out}"
        );
        assert!(
            out.contains("} else {"),
            "expected else clause, got:\n{out}"
        );
        assert!(
            out.contains("Text(\"edit\")"),
            "expected then-branch Text, got:\n{out}"
        );
        assert!(
            out.contains("Text(\"view\")"),
            "expected else-branch Text, got:\n{out}"
        );
        // No "orphan Else" comment should appear — the Else was
        // consumed by its If sibling.
        assert!(
            !out.contains("orphan Else"),
            "expected no orphan-Else comment, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 37 — `If (when: <expr>) { ... }` emits the expression
    // source text directly as the already-Boolean Swift condition.
    // This matches For's expression passthrough.
    // -----------------------------------------------------------------

    #[test]
    fn if_with_expr_when_emits_verbatim() {
        let if_node = node_with_props(
            "If",
            vec![prop_expr("when", "editing && row == 0")],
            vec![leaf("Text", vec![prop_string("content", "x")])],
        );
        let layout = layout_with("C", container_node("Box", vec![if_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("let _mosaicCondition0: Bool = editing"),
            "expected Boolean expr isolated in the if header, got:\n{out}"
        );
        assert!(
            out.contains("let _mosaicCondition1: Bool = row == 0"),
            "expected each logical operand to get an isolated local, got:\n{out}"
        );
    }

    #[test]
    fn if_with_value_expr_uses_mosaic_truthiness() {
        let if_node = node_with_props(
            "If",
            vec![prop_expr("when", "row[2]")],
            vec![leaf("Text", vec![prop_string("content", "x")])],
        );
        let layout = layout_with("C", container_node("Box", vec![if_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("let _mosaicConditionValue = row[2]"),
            "expected indexed text value to be isolated, got:\n{out}"
        );
        assert!(
            out.contains("let _mosaicCondition: Bool = _mosaicTruthy(_mosaicConditionValue)"),
            "expected indexed text value to use Mosaic truthiness, got:\n{out}"
        );
    }

    #[test]
    fn boolean_expression_detection_ignores_operators_inside_strings() {
        assert!(swift_expression_is_boolean("row[0] == \"done\""));
        assert!(swift_expression_is_boolean("ready && enabled"));
        assert!(!swift_expression_is_boolean("\"not == an operator\""));
        assert!(!swift_expression_is_boolean("row[2]"));

        let bindings = swift_boolean_condition_bindings("(r == editRow && c == editCol)");
        assert_eq!(bindings[0], "let _mosaicCondition0: Bool = r == editRow");
        assert_eq!(bindings[1], "let _mosaicCondition1: Bool = c == editCol");
        assert_eq!(
            bindings[2],
            "let _mosaicCondition: Bool = _mosaicCondition0 && _mosaicCondition1"
        );
    }

    // -----------------------------------------------------------------
    // Test 38 — Orphan `Else` (Else not preceded by an If sibling)
    // is normally rejected by the moslayout analyzer, but if it
    // reaches the emitter we render a documenting Swift comment so
    // the generated file still compiles.
    // -----------------------------------------------------------------

    #[test]
    fn orphan_else_emits_swift_comment() {
        let else_node = node_with_props(
            "Else",
            vec![],
            vec![leaf("Text", vec![prop_string("content", "x")])],
        );
        let layout = layout_with("C", container_node("Box", vec![else_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("// orphan Else — ignored"),
            "expected orphan-Else comment, got:\n{out}"
        );
        // The orphan Else's body must NOT be emitted as Swift code,
        // since there is no surrounding if-block.
        assert!(
            !out.contains("Text(\"x\")"),
            "expected orphan Else body to be dropped, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 39 — An `If` whose Else sibling carries an Expr-valued
    // `when:` on the If (combined check that pairing + Expr both
    // work together, not redundant with 36 or 37).
    // -----------------------------------------------------------------

    #[test]
    fn if_else_pair_keeps_expr_condition() {
        let if_node = node_with_props(
            "If",
            vec![prop_expr("when", "r == 0")],
            vec![leaf("Text", vec![prop_string("content", "hdr")])],
        );
        let else_node = node_with_props(
            "Else",
            vec![],
            vec![leaf("Text", vec![prop_string("content", "body")])],
        );
        let layout = layout_with("C", container_node("Box", vec![if_node, else_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("let _mosaicCondition0: Bool = r == 0"),
            "expected expr condition, got:\n{out}"
        );
        assert!(
            out.contains("} else {"),
            "expected paired else, got:\n{out}"
        );
        assert!(
            out.contains("Text(\"hdr\")") && out.contains("Text(\"body\")"),
            "expected both branches present, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 40 — Two consecutive If-without-Else siblings each emit
    // their own standalone `if` block. The walker must NOT
    // accidentally pair the second If's "Else-or-nothing" against
    // the first If's "Else-or-nothing".
    // -----------------------------------------------------------------

    #[test]
    fn two_consecutive_ifs_each_emit_separate_blocks() {
        let if1 = node_with_props(
            "If",
            vec![prop_slot_ref("when", "a")],
            vec![leaf("Text", vec![prop_string("content", "1")])],
        );
        let if2 = node_with_props(
            "If",
            vec![prop_slot_ref("when", "b")],
            vec![leaf("Text", vec![prop_string("content", "2")])],
        );
        let layout = layout_with("C", container_node("Box", vec![if1, if2]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("let _mosaicCondition: Bool = _mosaicTruthy(a)"),
            "expected first if, got:\n{out}"
        );
        assert!(
            out.contains("let _mosaicCondition: Bool = _mosaicTruthy(b)"),
            "expected second if, got:\n{out}"
        );
        assert!(
            !out.contains("} else {"),
            "expected no else clauses, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 41 — `For` body containing an `If`/`Else` pair. The
    // pairing must work one level down inside the For closure.
    // -----------------------------------------------------------------

    #[test]
    fn for_body_pairs_inner_if_else() {
        let if_node = node_with_props(
            "If",
            vec![prop_slot_ref("when", "editing")],
            vec![leaf("Text", vec![prop_string("content", "edit")])],
        );
        let else_node = node_with_props(
            "Else",
            vec![],
            vec![leaf("Text", vec![prop_string("content", "view")])],
        );
        let for_node = node_with_props(
            "For",
            vec![prop_slot_ref("each", "rows"), prop_keyword("as", "row")],
            vec![if_node, else_node],
        );
        let layout = layout_with("C", container_node("Box", vec![for_node]));
        let out = from_pipeline(&component("C", vec![], vec![]), &layout, &empty_style("C"))
            .unwrap()
            .output;
        assert!(
            out.contains("ForEach(rows, id: \\.self) { row in"),
            "expected ForEach header, got:\n{out}"
        );
        assert!(
            out.contains("let _mosaicCondition: Bool = _mosaicTruthy(editing)")
                && out.contains("} else {"),
            "expected paired if/else inside For body, got:\n{out}"
        );
    }

    // =================================================================
    // UI29-1 — `HostDialog` kernel-primitive tests (42 through 49).
    //
    // HostDialog lowers to an invisible `Color.clear` anchor view
    // carrying a `.sheet(...)` (modal=true, default) or `.popover(...)`
    // (modal=false) view modifier. The dialog children become the
    // modifier's content closure, wrapped in a `VStack`.
    //
    // See [`emit_host_dialog`] for the lowering rationale and the
    // full prop→modifier mapping.
    // =================================================================

    // -----------------------------------------------------------------
    // Test 42 — Empty HostDialog emits a Color.clear anchor and a
    // `.sheet` modifier. The content closure still contains a VStack
    // so the modifier signature is well-formed under SwiftUI's
    // `@ViewBuilder` rules even when no children are present.
    // -----------------------------------------------------------------

    #[test]
    fn host_dialog_empty_emits_color_clear_anchor_and_sheet() {
        let layout = layout_with("D", container_node("Box", vec![leaf("HostDialog", vec![])]));
        let out = from_pipeline(&component("D", vec![], vec![]), &layout, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            out.contains("Color.clear.frame(width: 0, height: 0)"),
            "expected Color.clear anchor, got:\n{out}"
        );
        assert!(
            out.contains(".sheet(isPresented: .constant(false)) {"),
            "expected .sheet modifier with .constant(false) fallback, got:\n{out}"
        );
        assert!(
            out.contains("VStack {"),
            "expected content-closure VStack, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 43 — `open: slot: x` lowers to `.constant(x)` where `x` is
    // the camelCased slot identifier. This mirrors HostInput's
    // immutable-slot-via-.constant lowering choice (see the binding
    // note in the emitter doc).
    // -----------------------------------------------------------------

    #[test]
    fn host_dialog_open_slot_drives_constant_binding() {
        let dialog = leaf("HostDialog", vec![prop_slot_ref("open", "dialog-open")]);
        let layout = layout_with("D", container_node("Box", vec![dialog]));
        let out = from_pipeline(&component("D", vec![], vec![]), &layout, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            out.contains(".sheet(isPresented: .constant(dialogOpen)) {"),
            "expected .constant(dialogOpen) binding from open slot, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 44 — `modal: true` (the default) selects `.sheet(...)`.
    // Even when the keyword is explicit, we get the modal presenter.
    // -----------------------------------------------------------------

    #[test]
    fn host_dialog_modal_true_uses_sheet() {
        let dialog = leaf(
            "HostDialog",
            vec![prop_slot_ref("open", "open"), prop_keyword("modal", "true")],
        );
        let layout = layout_with("D", container_node("Box", vec![dialog]));
        let out = from_pipeline(&component("D", vec![], vec![]), &layout, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            out.contains(".sheet(isPresented: .constant(open)) {"),
            "expected modal .sheet presenter, got:\n{out}"
        );
        assert!(
            !out.contains(".popover("),
            "expected no .popover when modal=true, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 45 — `modal: false` switches to `.popover(...)`. Per the
    // emitter doc and SwiftUI's API, `.popover` does NOT accept an
    // `onDismiss:` argument, so even if `onClose` is bound, the
    // popover form must NOT emit one.
    // -----------------------------------------------------------------

    #[test]
    fn host_dialog_modal_false_uses_popover_without_on_dismiss() {
        let dialog = leaf(
            "HostDialog",
            vec![
                prop_slot_ref("open", "open"),
                prop_keyword("modal", "false"),
                prop_emit_ref("onClose", "onClose"),
            ],
        );
        let layout = layout_with("D", container_node("Box", vec![dialog]));
        let out = from_pipeline(&component("D", vec![], vec![]), &layout, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            out.contains(".popover(isPresented: .constant(open)) {"),
            "expected .popover presenter, got:\n{out}"
        );
        assert!(
            !out.contains("onDismiss:"),
            ".popover does not accept onDismiss; must not be emitted, got:\n{out}"
        );
        assert!(
            !out.contains(".sheet("),
            "expected no .sheet when modal=false, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 46 — children render inside the content closure's VStack,
    // walked through `emit_children` so nested kernel primitives lower
    // the same way they do anywhere else.
    // -----------------------------------------------------------------

    #[test]
    fn host_dialog_children_render_inside_content_vstack() {
        let dialog = node_with_props(
            "HostDialog",
            vec![prop_slot_ref("open", "open")],
            vec![
                leaf("Text", vec![prop_string("content", "Save changes?")]),
                leaf("HostButton", vec![prop_string("label", "Cancel")]),
            ],
        );
        let layout = layout_with("D", container_node("Box", vec![dialog]));
        let out = from_pipeline(&component("D", vec![], vec![]), &layout, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            out.contains("VStack {"),
            "expected content VStack, got:\n{out}"
        );
        assert!(
            out.contains(r#"Text("Save changes?")"#),
            "expected child Text inside dialog, got:\n{out}"
        );
        assert!(
            out.contains(r#"_mosaicButton("Cancel", action: { })"#),
            "expected child HostButton's label inside dialog, got:\n{out}"
        );
        // The VStack must appear AFTER the sheet opener, not before.
        let sheet_idx = out.find(".sheet(isPresented:").expect("sheet present");
        let vstack_idx = out.find("VStack {").expect("vstack present");
        assert!(
            sheet_idx < vstack_idx,
            "expected VStack to follow .sheet opener, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 47 — `onClose: emit: onClose` wires the `onDismiss:`
    // argument on `.sheet`. The emit name follows the same
    // strip-`on`-prefix + camelCase convention as every other emit
    // in this backend, so `onClose` becomes `.close` in dispatch.
    // -----------------------------------------------------------------

    #[test]
    fn host_dialog_on_close_wires_on_dismiss_callback() {
        let dialog = leaf(
            "HostDialog",
            vec![
                prop_slot_ref("open", "open"),
                prop_emit_ref("onClose", "onDialogClose"),
            ],
        );
        let layout = layout_with("D", container_node("Box", vec![dialog]));
        let out = from_pipeline(&component("D", vec![], vec![]), &layout, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            out.contains(
                ".sheet(isPresented: .constant(open), onDismiss: { dispatch(.dialogClose) })"
            ),
            "expected onDismiss wired to dispatch(.dialogClose), got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test 48 — `title: slot: t` emits a `.navigationTitle(t)`
    // modifier inside the content closure. The slot is camelCased
    // (kebab → camel) before reaching the Swift source.
    // -----------------------------------------------------------------

    #[test]
    fn host_dialog_title_slot_emits_navigation_title() {
        let dialog = leaf(
            "HostDialog",
            vec![
                prop_slot_ref("open", "open"),
                prop_slot_ref("title", "dialog-title"),
            ],
        );
        let layout = layout_with("D", container_node("Box", vec![dialog]));
        let out = from_pipeline(&component("D", vec![], vec![]), &layout, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            out.contains(".navigationTitle(dialogTitle)"),
            "expected .navigationTitle(dialogTitle) modifier, got:\n{out}"
        );

        // Sanity: a string-literal title also lowers to .navigationTitle.
        let dialog2 = leaf(
            "HostDialog",
            vec![
                prop_slot_ref("open", "open"),
                prop_string("title", "Save changes?"),
            ],
        );
        let layout2 = layout_with("D", container_node("Box", vec![dialog2]));
        let out2 = from_pipeline(&component("D", vec![], vec![]), &layout2, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            out2.contains(r#".navigationTitle("Save changes?")"#),
            "expected string-literal navigation title, got:\n{out2}"
        );
    }

    // -----------------------------------------------------------------
    // Test 49 — `dismiss-on-backdrop: false` emits
    // `.interactiveDismissDisabled(true)` inside the content closure.
    // The default (unset, or `true`) does NOT emit the modifier — we
    // let SwiftUI's built-in dismissal behaviour stand.
    // -----------------------------------------------------------------

    #[test]
    fn host_dialog_dismiss_on_backdrop_false_disables_interactive_dismiss() {
        let dialog = leaf(
            "HostDialog",
            vec![
                prop_slot_ref("open", "open"),
                prop_keyword("dismiss-on-backdrop", "false"),
            ],
        );
        let layout = layout_with("D", container_node("Box", vec![dialog]));
        let out = from_pipeline(&component("D", vec![], vec![]), &layout, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            out.contains(".interactiveDismissDisabled(true)"),
            "expected .interactiveDismissDisabled(true), got:\n{out}"
        );

        // Negative: without the keyword (default), the modifier must
        // NOT appear.
        let default_dialog = leaf("HostDialog", vec![prop_slot_ref("open", "open")]);
        let layout2 = layout_with("D", container_node("Box", vec![default_dialog]));
        let out2 = from_pipeline(&component("D", vec![], vec![]), &layout2, &empty_style("D"))
            .unwrap()
            .output;
        assert!(
            !out2.contains(".interactiveDismissDisabled("),
            "default backdrop behaviour must not emit modifier, got:\n{out2}"
        );
    }

    // =====================================================================
    // UI29-2 — HostCheckbox + HostRadio (SwiftUI Toggle)
    // =====================================================================

    /// UI29-2 SwiftUI test 1 — a bare `HostCheckbox` (no props) emits a
    /// `Toggle("", isOn: .constant(false))` line. The empty label and
    /// `.constant(false)` binding form is the type-checking degraded
    /// shape; a real component will bind `checked:` and `onToggle:`.
    #[test]
    fn host_checkbox_empty_emits_toggle_with_constant_binding() {
        let checkbox = leaf("HostCheckbox", vec![]);
        let layout = layout_with("X", container_node("Box", vec![checkbox]));
        let out = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"))
            .unwrap()
            .output;
        assert!(
            out.contains("Toggle(\"\", isOn: .constant(false))"),
            "expected `Toggle(\"\", isOn: .constant(false))`, got:\n{out}"
        );
    }

    /// UI29-2 SwiftUI test 2 — `checked: slot: c` flows the camelCased
    /// slot name into the `.constant(c)` getter when no onToggle is
    /// bound. The toggle is read-only but type-checks.
    #[test]
    fn host_checkbox_checked_slot_drives_constant_binding() {
        let checkbox = leaf("HostCheckbox", vec![prop_slot_ref("checked", "is-checked")]);
        let layout = layout_with("X", container_node("Box", vec![checkbox]));
        let out = from_pipeline(
            &component("X", vec![slot("is-checked", SlotType::Bool, true)], vec![]),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(".constant(isChecked)"),
            "expected `.constant(isChecked)` binding, got:\n{out}"
        );
    }

    /// UI29-2 SwiftUI test 3 — `onToggle: emit: onChange` plus a
    /// `checked:` slot produces the Binding(get:set:) pair whose setter
    /// dispatches the new value. The `checked: bool` payload field is
    /// kernel-canonical (UI29-2 §2.2).
    #[test]
    fn host_checkbox_on_toggle_dispatches_via_binding_setter() {
        let checkbox = leaf(
            "HostCheckbox",
            vec![
                prop_slot_ref("checked", "is-checked"),
                prop_emit_ref("onToggle", "onChange"),
            ],
        );
        let layout = layout_with("X", container_node("Box", vec![checkbox]));
        let out = from_pipeline(
            &component(
                "X",
                vec![slot("is-checked", SlotType::Bool, true)],
                vec![emit(
                    "onChange",
                    vec![param("checked", EmitPayloadType::Bool)],
                )],
            ),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(
                "Binding(get: { isChecked }, set: { newValue in dispatch(.change(checked: newValue)) })"
            ),
            "expected Binding(get:set:) dispatching change(checked:), got:\n{out}"
        );
    }

    /// UI29-2 SwiftUI test 4 — `label: "Remember me"` becomes the first
    /// positional argument to `Toggle(...)` as a Swift string literal.
    #[test]
    fn host_checkbox_string_label_becomes_first_argument() {
        let checkbox = leaf("HostCheckbox", vec![prop_string("label", "Remember me")]);
        let layout = layout_with("X", container_node("Box", vec![checkbox]));
        let out = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"))
            .unwrap()
            .output;
        assert!(
            out.contains("Toggle(\"Remember me\", isOn:"),
            "expected `Toggle(\"Remember me\", isOn: …)`, got:\n{out}"
        );
    }

    /// UI29-2 SwiftUI test 5 — `disabled: slot: d` adds a trailing
    /// `.disabled(d)` modifier to the Toggle.
    #[test]
    fn host_checkbox_disabled_slot_emits_disabled_modifier() {
        let checkbox = leaf("HostCheckbox", vec![prop_slot_ref("disabled", "locked")]);
        let layout = layout_with("X", container_node("Box", vec![checkbox]));
        let out = from_pipeline(
            &component("X", vec![slot("locked", SlotType::Bool, true)], vec![]),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(".disabled(locked)"),
            "expected `.disabled(locked)` modifier, got:\n{out}"
        );
    }

    /// #13006 — `indeterminate: true` swaps `Toggle` for the mixed-
    /// capable `Button` + `Image(systemName:)` primitive, keyed off the
    /// literal `minus.square.fill` glyph.
    #[test]
    fn host_checkbox_indeterminate_true_emits_mixed_button() {
        let checkbox = leaf(
            "HostCheckbox",
            vec![
                prop_slot_ref("checked", "done"),
                prop_keyword("indeterminate", "true"),
            ],
        );
        let layout = layout_with("X", container_node("Box", vec![checkbox]));
        let out = from_pipeline(
            &component("X", vec![slot("done", SlotType::Bool, true)], vec![]),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(
            !out.contains("Toggle("),
            "expected no Toggle(...), got:\n{out}"
        );
        assert!(
            out.contains("Image(systemName: true ? \"minus.square.fill\" : (done ? \"checkmark.square.fill\" : \"square\"))"),
            "expected the mixed-state Image(systemName:), got:\n{out}"
        );
        assert!(
            out.contains(".buttonStyle(.plain)"),
            "expected .buttonStyle(.plain), got:\n{out}"
        );
    }

    /// #13006 — `indeterminate: slot: mixed` (an unknowable-at-compile-
    /// time value) also routes to the mixed primitive, and `onToggle`'s
    /// dispatched value resolves out of mixed (`mixed ? true : !done`).
    #[test]
    fn host_checkbox_indeterminate_slot_dispatches_resolved_value() {
        let checkbox = leaf(
            "HostCheckbox",
            vec![
                prop_slot_ref("checked", "done"),
                prop_slot_ref("indeterminate", "mixed"),
                prop_emit_ref("onToggle", "onChange"),
            ],
        );
        let layout = layout_with("X", container_node("Box", vec![checkbox]));
        let out = from_pipeline(
            &component(
                "X",
                vec![
                    slot("done", SlotType::Bool, true),
                    slot("mixed", SlotType::Bool, true),
                ],
                vec![emit(
                    "onChange",
                    vec![param("checked", EmitPayloadType::Bool)],
                )],
            ),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("dispatch(.change(checked: mixed ? true : !done))"),
            "expected dispatch resolving out of mixed, got:\n{out}"
        );
    }

    /// #13006 — `indeterminate: false` (the explicit opt-out) keeps the
    /// plain two-state `Toggle` unchanged.
    #[test]
    fn host_checkbox_indeterminate_false_keeps_plain_toggle() {
        let checkbox = leaf(
            "HostCheckbox",
            vec![
                prop_slot_ref("checked", "done"),
                prop_keyword("indeterminate", "false"),
            ],
        );
        let layout = layout_with("X", container_node("Box", vec![checkbox]));
        let out = from_pipeline(
            &component("X", vec![slot("done", SlotType::Bool, true)], vec![]),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("Toggle(\"\", isOn:"),
            "expected the plain Toggle to survive `indeterminate: false`, got:\n{out}"
        );
    }

    // ── #13007 — radio-group mutual exclusion via Picker ─────────────────────

    /// Two radios sharing a literal group become ONE `Picker`, whose single
    /// selection is exclusive by construction. Two independent `Toggle`s are
    /// not: nothing stops both being on except the host echoing back
    /// consistent state.
    #[test]
    fn sibling_radios_sharing_a_literal_group_become_one_picker() {
        let radios = vec![
            leaf(
                "HostRadio",
                vec![
                    prop_slot_ref("checked", "suspend-on"),
                    prop_string("value", "suspend"),
                    prop_string("group", "leech"),
                    prop_emit_ref("onSelect", "onPick"),
                ],
            ),
            leaf(
                "HostRadio",
                vec![
                    prop_slot_ref("checked", "tag-on"),
                    prop_string("value", "tag-only"),
                    prop_string("group", "leech"),
                    prop_emit_ref("onSelect", "onPick"),
                ],
            ),
        ];
        let layout = layout_with("X", container_node("Row", radios));
        let out = from_pipeline(
            &component(
                "X",
                vec![
                    slot("suspend-on", SlotType::Bool, true),
                    slot("tag-on", SlotType::Bool, true),
                ],
                vec![emit("onPick", vec![param("value", EmitPayloadType::Text)])],
            ),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;

        assert!(
            out.contains("Picker(\"\", selection:"),
            "expected a Picker, got:\n{out}"
        );
        assert!(
            out.contains(".tag(\"suspend\")") && out.contains(".tag(\"tag-only\")"),
            "both options should be tagged by their value, got:\n{out}"
        );
        // The selection is DERIVED from the members' own checked slots. A
        // local @State would be a second source of truth that drifts the
        // moment the host changes the selection itself.
        assert!(
            out.contains("suspendOn ? \"suspend\" : tagOn ? \"tag-only\" : \"\""),
            "selection should project the bound slots, got:\n{out}"
        );
        assert!(
            !out.contains("@State"),
            "the Picker must not introduce local state, got:\n{out}"
        );
        // The radio *appearance* is macOS-only; exclusivity is not, so the
        // style is guarded rather than the whole control.
        assert!(
            out.contains("#if os(macOS)") && out.contains(".pickerStyle(.radioGroup)"),
            "expected a guarded radioGroup style, got:\n{out}"
        );
        assert!(
            !out.contains("Toggle("),
            "the radios should have been replaced, not duplicated, got:\n{out}"
        );
    }

    /// A `slot:`-bound group cannot be resolved at compile time, so the run
    /// stays as Toggles and keeps reporting the degradation. This is the
    /// toolkit `Radio` component's own shape, and it is why its allowlist
    /// entries remain correct on every backend.
    #[test]
    fn a_slot_bound_group_is_not_grouped() {
        let radios = vec![
            leaf(
                "HostRadio",
                vec![
                    prop_string("value", "a"),
                    prop_slot_ref("group", "group-name"),
                ],
            ),
            leaf(
                "HostRadio",
                vec![
                    prop_string("value", "b"),
                    prop_slot_ref("group", "group-name"),
                ],
            ),
        ];
        let layout = layout_with("X", container_node("Row", radios));
        let out = from_pipeline(
            &component("X", vec![slot("group-name", SlotType::Text, true)], vec![]),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(!out.contains("Picker("), "should not group, got:\n{out}");
        assert!(out.contains("Toggle("), "should stay Toggles, got:\n{out}");
    }

    /// Members dispatching DIFFERENT events cannot merge: a Picker reports one
    /// selection change, so one of the two events would silently vanish.
    #[test]
    fn radios_with_different_emits_are_not_grouped() {
        let radios = vec![
            leaf(
                "HostRadio",
                vec![
                    prop_string("value", "a"),
                    prop_string("group", "g"),
                    prop_emit_ref("onSelect", "onFirst"),
                ],
            ),
            leaf(
                "HostRadio",
                vec![
                    prop_string("value", "b"),
                    prop_string("group", "g"),
                    prop_emit_ref("onSelect", "onSecond"),
                ],
            ),
        ];
        let layout = layout_with("X", container_node("Row", radios));
        let out = from_pipeline(
            &component(
                "X",
                vec![],
                vec![
                    emit("onFirst", vec![param("value", EmitPayloadType::Text)]),
                    emit("onSecond", vec![param("value", EmitPayloadType::Text)]),
                ],
            ),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(
            !out.contains("Picker("),
            "should not merge two events, got:\n{out}"
        );
    }

    /// A lone radio has nothing to be exclusive with, matching the 2+ member
    /// rule the other three backends already apply.
    #[test]
    fn a_single_radio_is_not_grouped() {
        let radio = leaf(
            "HostRadio",
            vec![prop_string("value", "a"), prop_string("group", "g")],
        );
        let layout = layout_with("X", container_node("Row", vec![radio]));
        let out = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"))
            .unwrap()
            .output;
        assert!(
            !out.contains("Picker("),
            "a lone radio is not a group, got:\n{out}"
        );
        assert!(out.contains("Toggle("), "should stay a Toggle, got:\n{out}");
    }

    /// What the emitter claims and what it emits come from one predicate.
    #[test]
    fn the_reported_groups_are_exactly_the_ones_lowered_to_a_picker() {
        let radios = vec![
            leaf(
                "HostRadio",
                vec![prop_string("value", "a"), prop_string("group", "real")],
            ),
            leaf(
                "HostRadio",
                vec![prop_string("value", "b"), prop_string("group", "real")],
            ),
            // A lone radio in a different group: emitted, never grouped.
            leaf(
                "HostRadio",
                vec![prop_string("value", "c"), prop_string("group", "lonely")],
            ),
        ];
        let root = container_node("Row", radios);
        let groups = radio_groups_with_native_semantics(&root);
        assert!(groups.contains("real"), "{groups:?}");
        assert!(!groups.contains("lonely"), "{groups:?}");
    }

    #[test]
    /// UI29-2 SwiftUI test 6 — a bare `HostRadio` (no props) emits the
    /// same degraded-but-compiling shape as a bare HostCheckbox:
    /// `Toggle("", isOn: .constant(false))`.
    fn host_radio_empty_emits_toggle_with_constant_binding() {
        let radio = leaf("HostRadio", vec![]);
        let layout = layout_with("X", container_node("Box", vec![radio]));
        let out = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"))
            .unwrap()
            .output;
        assert!(
            out.contains("Toggle(\"\", isOn: .constant(false))"),
            "expected bare Toggle shape, got:\n{out}"
        );
    }

    /// UI29-2 SwiftUI test 7 — `group: "flavor"` is preserved as a
    /// `// group: flavor` comment ahead of the Toggle. SwiftUI has no
    /// implicit radio grouping, so the comment is the canonical place
    /// to keep the group metadata visible until a structural pass
    /// synthesises a Picker from sibling radios.
    #[test]
    fn host_radio_group_string_emits_comment() {
        let radio = leaf("HostRadio", vec![prop_string("group", "flavor")]);
        let layout = layout_with("X", container_node("Box", vec![radio]));
        let out = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"))
            .unwrap()
            .output;
        assert!(
            out.contains("// group: flavor"),
            "expected `// group: flavor` comment, got:\n{out}"
        );
    }

    /// UI29-2 SwiftUI test 8 — `onSelect: emit: onPick` + `value:
    /// "vanilla"` produces the positive-transition Binding(get:set:)
    /// whose setter dispatches `.pick(value: "vanilla")` only when
    /// `newValue` is true (the radio was chosen, not deselected).
    #[test]
    fn host_radio_on_select_dispatches_only_on_positive_transition() {
        let radio = leaf(
            "HostRadio",
            vec![
                prop_slot_ref("checked", "is-selected"),
                prop_string("value", "vanilla"),
                prop_emit_ref("onSelect", "onPick"),
            ],
        );
        let layout = layout_with("X", container_node("Box", vec![radio]));
        let out = from_pipeline(
            &component(
                "X",
                vec![slot("is-selected", SlotType::Bool, true)],
                vec![emit("onPick", vec![param("value", EmitPayloadType::Text)])],
            ),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(
                "Binding(get: { isSelected }, set: { newValue in if newValue { dispatch(.pick(value: \"vanilla\")) } })"
            ),
            "expected positive-transition Binding, got:\n{out}"
        );
    }

    #[test]
    fn host_slider_lowers_native_range_step_disabled_and_events() {
        let m = component(
            "Volume",
            vec![
                slot("value", SlotType::Number, true),
                slot("disabled", SlotType::Bool, true),
                slot("label", SlotType::Text, true),
                slot("step", SlotType::Number, true),
            ],
            vec![
                emit("onChange", vec![param("value", EmitPayloadType::Number)]),
                emit("onCommit", vec![param("value", EmitPayloadType::Number)]),
            ],
        );
        let l = layout_with(
            "Volume",
            leaf(
                "HostSlider",
                vec![
                    prop_slot_ref("value", "value"),
                    LayoutProp {
                        name: "min".to_string(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "max".to_string(),
                        value: LayoutPropValue::Number(100.0),
                    },
                    prop_slot_ref("step", "step"),
                    prop_slot_ref("disabled", "disabled"),
                    prop_slot_ref("a11y-label", "label"),
                    prop_emit_ref("onChange", "onChange"),
                    prop_emit_ref("onCommit", "onCommit"),
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Volume"))
            .expect("emit native SwiftUI slider")
            .output;
        assert!(out.contains("private struct _MosaicSlider: View"));
        assert!(out.contains("Slider(\n                    value: binding"));
        assert!(out.contains("value: value,"));
        assert!(out.contains("minimum: 0,"));
        assert!(out.contains("maximum: 100,"));
        assert!(out.contains("step: step,"));
        assert!(out.contains("disabled: disabled,"));
        assert!(out.contains(".accessibilityLabel(_mosaicText(label))"));
        assert!(out.contains("onChange: { value in dispatch(.change(value: value)) },"));
        assert!(out.contains("onCommit: { value in dispatch(.commit(value: value)) }"));
        assert!(out.contains("if !editing { onCommit?(liveValue) }"));
        assert!(out.contains(".onChange(of: value) { liveValue = $0 }"));
    }

    #[test]
    fn host_slider_step_zero_is_continuous_and_callbacks_are_optional() {
        let m = component("Opacity", vec![], vec![]);
        let l = layout_with(
            "Opacity",
            leaf(
                "HostSlider",
                vec![
                    LayoutProp {
                        name: "step".to_string(),
                        value: LayoutPropValue::Number(0.0),
                    },
                    LayoutProp {
                        name: "a11y-label".to_string(),
                        value: LayoutPropValue::String("Opacity".to_string()),
                    },
                ],
            ),
        );
        let out = from_pipeline(&m, &l, &empty_style("Opacity"))
            .expect("emit continuous SwiftUI slider")
            .output;
        assert!(out.contains("step: nil,"));
        assert!(out.contains(".accessibilityLabel(Text(verbatim: \"Opacity\"))"));
        assert!(out.contains("onChange: nil,"));
        assert!(out.contains("onCommit: nil"));
    }

    /// UI29-2 SwiftUI test 9a — regression: a `group:` string with an
    /// embedded newline must not break out of the `//` line comment.
    /// Pre-fix, `group: "x\nimport Foo"` would emit:
    /// ```swift
    /// // group: x
    /// import Foo
    /// Toggle(...)
    /// ```
    /// which lets an attacker-controlled group prop inject arbitrary
    /// Swift code into the generated output. The fix replaces `\n` and
    /// `\r` with spaces in the comment text only (the line-comment
    /// scope ends at the next newline, so collapsing them is the
    /// minimal change that closes the vector).
    #[test]
    fn host_radio_group_string_with_newline_is_neutralised_in_comment() {
        let radio = leaf(
            "HostRadio",
            vec![prop_string("group", "x\nimport Foo\nstruct Evil {}")],
        );
        let layout = layout_with("X", container_node("Box", vec![radio]));
        let out = from_pipeline(&component("X", vec![], vec![]), &layout, &empty_style("X"))
            .unwrap()
            .output;
        // The line-comment scope ends at the FIRST \n in the output, so
        // requiring `// group:` and `import Foo` on the SAME line is
        // the tight invariant: there must be no newline between them.
        let comment_line = out
            .lines()
            .find(|l| l.contains("// group:"))
            .expect("group comment present");
        assert!(
            comment_line.contains("import Foo"),
            "newline injection must be neutralised — `import Foo` must \
             stay on the same line as `// group:`, got line:\n{comment_line}"
        );
        // Belt-and-suspenders: the literal `\nimport Foo` substring
        // (real newline byte) must not appear anywhere in the output.
        assert!(
            !out.contains("\nimport Foo"),
            "found a raw newline followed by `import Foo` — injection \
             vector still open, got:\n{out}"
        );
    }

    /// UI29-2 SwiftUI test 9 — `value: slot: v` flows the slot
    /// identifier into the dispatch payload, allowing the value to be
    /// computed at runtime by the host rather than baked into the
    /// generated source.
    #[test]
    fn host_radio_value_slot_flows_into_dispatch_payload() {
        let radio = leaf(
            "HostRadio",
            vec![
                prop_slot_ref("value", "radio-value"),
                prop_emit_ref("onSelect", "onPick"),
            ],
        );
        let layout = layout_with("X", container_node("Box", vec![radio]));
        let out = from_pipeline(
            &component(
                "X",
                vec![slot("radio-value", SlotType::Text, true)],
                vec![emit("onPick", vec![param("value", EmitPayloadType::Text)])],
            ),
            &layout,
            &empty_style("X"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("dispatch(.pick(value: radioValue))"),
            "expected dispatch with `radioValue` bare identifier, got:\n{out}"
        );
    }

    // =====================================================================
    // UI35 — HostDraggable / HostDropTarget (SwiftUI)
    // =====================================================================

    #[test]
    fn drag_family_emits_native_pointer_keyboard_and_accessibility_runtime() {
        let draggable = LayoutNode {
            tag: "HostDraggable".into(),
            part_name: None,
            props: vec![
                prop_slot_ref("drag-key", "drag-key"),
                prop_string("drag-kind", "task"),
                prop_slot_ref("drag-label", "drag-label"),
                prop_emit_ref("onDragStart", "onDragStart"),
                prop_emit_ref("onDragEnd", "onDragEnd"),
            ],
            children: vec![leaf("Text", vec![prop_string("content", "Card")])],
        };
        let target = LayoutNode {
            tag: "HostDropTarget".into(),
            part_name: None,
            props: vec![
                prop_string("drop-key", "lane-a"),
                prop_slot_ref("accepts", "accepted-kinds"),
                prop_emit_ref("onDrop", "onDrop"),
            ],
            children: vec![draggable],
        };
        let out = from_pipeline(
            &component(
                "Board",
                vec![
                    slot("drag-key", SlotType::Text, true),
                    slot("drag-label", SlotType::Text, true),
                    slot(
                        "accepted-kinds",
                        SlotType::List(Box::new(ListInnerType::Text)),
                        true,
                    ),
                ],
                vec![
                    emit(
                        "onDragStart",
                        vec![
                            param("key", EmitPayloadType::Text),
                            param("kind", EmitPayloadType::Text),
                        ],
                    ),
                    emit(
                        "onDragEnd",
                        vec![
                            param("key", EmitPayloadType::Text),
                            param("kind", EmitPayloadType::Text),
                            param("dropped", EmitPayloadType::Bool),
                        ],
                    ),
                    emit(
                        "onDrop",
                        vec![
                            param("key", EmitPayloadType::Text),
                            param("kind", EmitPayloadType::Text),
                            param("target-key", EmitPayloadType::Text),
                            param("position", EmitPayloadType::Text),
                        ],
                    ),
                ],
            ),
            &layout_with("Board", container_node("Column", vec![target])),
            &empty_style("Board"),
        )
        .expect("emit SwiftUI drag family")
        .output;

        for expected in [
            "import UniformTypeIdentifiers",
            "private final class _MosaicDragScope: ObservableObject",
            ".onDrag {",
            ".onDrop(",
            "private struct _MosaicDropDelegate: DropDelegate",
            "data.scopeID == scope.id",
            "Press Space or Enter to grab",
            ".accessibilityAction(named: Text(\"Next drop target\"))",
            ".onMoveCommand",
            ".onExitCommand",
            "layoutDirection == .leftToRight",
            "NSAccessibility.post(",
            "UIAccessibility.post(notification: .announcement",
            "acceptsKinds: acceptedKinds",
            "dispatch(.dragStart(key: String(describing: dragKey), kind: \"task\"))",
            "dispatch(.dragEnd(key: String(describing: dragKey), kind: \"task\", dropped: dropped))",
            "dispatch(.drop(key: data.key, kind: data.kind, targetKey: \"lane-a\", position: position))",
        ] {
            assert!(out.contains(expected), "missing `{expected}`:\n{out}");
        }
    }

    #[test]
    fn non_drag_component_omits_drag_runtime_and_platform_imports() {
        let out = from_pipeline(
            &component("Plain", vec![], vec![]),
            &layout_with("Plain", container_node("Column", vec![])),
            &empty_style("Plain"),
        )
        .unwrap()
        .output;
        assert!(!out.contains("_MosaicDragScope"));
        assert!(!out.contains("UniformTypeIdentifiers"));
        assert!(!out.contains("import AppKit"));
    }

    // =====================================================================
    // UI29-4 — HostLink / HostTooltip / HostNumberInput (SwiftUI)
    // =====================================================================

    /// UI29-4 SwiftUI test 1 — bare `HostLink href + label` lowers
    /// to SwiftUI's `Link(label, destination: URL(string: href)!)`.
    /// Default behavior is OS-managed URL open.
    #[test]
    fn host_link_string_href_and_label_emits_swiftui_link() {
        let m = component("X", vec![], vec![]);
        let l = layout_with(
            "X",
            container_node(
                "Box",
                vec![leaf(
                    "HostLink",
                    vec![
                        prop_string("href", "https://example.com"),
                        prop_string("label", "Click me"),
                    ],
                )],
            ),
        );
        let r = from_pipeline(&component("X", vec![], vec![]), &l, &empty_style("X"))
            .unwrap()
            .output;
        let _ = m;
        assert!(
            r.contains("Link(destination: URL(string: \"https://example.com\")!) {"),
            "expected SwiftUI Link with URL, got:\n{r}"
        );
        assert!(
            r.contains("Text(\"Click me\")"),
            "expected SwiftUI Link label, got:\n{r}"
        );
    }

    /// #13052: a literal `href` carrying an explicit disallowed URI
    /// scheme is rejected at compile time when it can reach
    /// `Link(destination:)` (the default, `external` not `false`).
    #[test]
    fn host_link_disallowed_scheme_href_is_rejected() {
        for hostile in [
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
        ] {
            let l = layout_with(
                "X",
                container_node(
                    "Box",
                    vec![leaf("HostLink", vec![prop_string("href", hostile)])],
                ),
            );
            let err =
                from_pipeline(&component("X", vec![], vec![]), &l, &empty_style("X")).unwrap_err();
            assert!(
                matches!(err, PipelineEmitError::UnsafeUriScheme(ref h) if h == hostile),
                "expected UnsafeUriScheme for {hostile:?}, got: {err:?}"
            );
        }
    }

    /// #13052 security-review finding: a scheme hidden behind leading
    /// whitespace or an embedded tab/CR/LF must still be rejected --
    /// a naive scan sees no alphabetic first character and
    /// misclassifies it as "no scheme, therefore safe," but a real
    /// consumer normalizes that whitespace away before parsing the
    /// scheme, so it's really a disallowed scheme.
    #[test]
    fn host_link_scheme_hidden_by_whitespace_is_still_rejected() {
        for hostile in [
            " javascript:alert(1)",
            "java\tscript:alert(1)",
            "java\nscript:alert(1)",
            "\tjavascript:alert(1)",
        ] {
            let l = layout_with(
                "X",
                container_node(
                    "Box",
                    vec![leaf("HostLink", vec![prop_string("href", hostile)])],
                ),
            );
            let err =
                from_pipeline(&component("X", vec![], vec![]), &l, &empty_style("X")).unwrap_err();
            assert!(
                matches!(err, PipelineEmitError::UnsafeUriScheme(ref h) if h == hostile),
                "expected UnsafeUriScheme for whitespace-obscured {hostile:?}, got: {err:?}"
            );
        }
    }

    /// #13052: allowed schemes (including case-insensitively) still
    /// compile to the same `Link(destination:)` shape as before.
    #[test]
    fn host_link_allowed_scheme_hrefs_still_emit_link() {
        for allowed in [
            "http://example.com",
            "https://example.com",
            "HTTPS://example.com",
            "mailto:hello@example.com",
        ] {
            let l = layout_with(
                "X",
                container_node(
                    "Box",
                    vec![leaf("HostLink", vec![prop_string("href", allowed)])],
                ),
            );
            let r = from_pipeline(&component("X", vec![], vec![]), &l, &empty_style("X"))
                .unwrap()
                .output;
            assert!(
                r.contains(&format!("URL(string: \"{allowed}\")!")),
                "expected {allowed:?} to still compile, got:\n{r}"
            );
        }
    }

    /// #13052: a routing placeholder like `href: "#"` (the default
    /// when no href is bound) and a disallowed scheme both stay valid
    /// when `external: false`, since that path never constructs a
    /// `URL` at all -- it's Button + dispatch only.
    #[test]
    fn host_link_disallowed_scheme_href_stays_valid_with_external_false() {
        let m = component(
            "X",
            vec![],
            vec![emit(
                "onNavigate",
                vec![param("href", EmitPayloadType::Text)],
            )],
        );
        let l = layout_with(
            "X",
            container_node(
                "Box",
                vec![leaf(
                    "HostLink",
                    vec![
                        prop_string("href", "javascript:alert(1)"),
                        prop_keyword("external", "false"),
                        prop_emit_ref("onActivate", "onNavigate"),
                    ],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X"));
        assert!(
            r.is_ok(),
            "expected a disallowed scheme with external:false to compile, got: {r:?}"
        );
    }

    /// UI29-4 SwiftUI test 2 — `external: false` + `onActivate` swaps
    /// to a Button wrapper that dispatches the named emit without
    /// opening the URL (host's in-app router takes over). Pins the
    /// in-app routing path.
    #[test]
    fn host_link_external_false_with_on_activate_emits_button_dispatch() {
        let m = component(
            "X",
            vec![],
            vec![emit(
                "onNavigate",
                vec![param("href", EmitPayloadType::Text)],
            )],
        );
        let l = layout_with(
            "X",
            container_node(
                "Box",
                vec![leaf(
                    "HostLink",
                    vec![
                        prop_string("href", "/about"),
                        prop_keyword("external", "false"),
                        prop_emit_ref("onActivate", "onNavigate"),
                    ],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            r.contains("Button(action: { dispatch(.navigate(href: \"/about\")) })"),
            "expected Button + dispatch, got:\n{r}"
        );
        assert!(
            !r.contains("URL(string:"),
            "in-app routing path must NOT emit URL open, got:\n{r}"
        );
    }

    /// #13110: a slot-bound `href` (previously silently ignored,
    /// falling back to `"#"`) now resolves to the slot's live value,
    /// wrapped in a runtime scheme-validated safe-URL closure rather
    /// than a bare `URL(string:)!` force-unwrap -- a malformed or
    /// disallowed-scheme runtime value must not crash the app on tap.
    #[test]
    fn host_link_slot_bound_href_emits_runtime_safe_url() {
        let m = component("X", vec![slot("target", SlotType::Text, true)], vec![]);
        let l = layout_with(
            "X",
            container_node(
                "Box",
                vec![leaf(
                    "HostLink",
                    vec![
                        prop_slot_ref("href", "target"),
                        prop_string("label", "Click me"),
                    ],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            r.contains("URL(string: target)"),
            "expected the slot's live value to be used, not a literal, got:\n{r}"
        );
        assert!(
            r.contains(
                "[\"http\", \"https\", \"mailto\"].contains(u.scheme?.lowercased() ?? \"\")"
            ),
            "expected the runtime scheme allowlist guard, got:\n{r}"
        );
        assert!(
            !r.contains("URL(string: \"#\")!"),
            "must not silently fall back to the literal \"#\" placeholder, got:\n{r}"
        );
    }

    /// #13110: a slot-bound `href` with `external: false` dispatches
    /// the slot's live value (a bare identifier), not a hardcoded
    /// literal string.
    #[test]
    fn host_link_slot_bound_href_with_external_false_dispatches_slot_value() {
        let m = component(
            "X",
            vec![slot("target", SlotType::Text, true)],
            vec![emit(
                "onNavigate",
                vec![param("href", EmitPayloadType::Text)],
            )],
        );
        let l = layout_with(
            "X",
            container_node(
                "Box",
                vec![leaf(
                    "HostLink",
                    vec![
                        prop_slot_ref("href", "target"),
                        prop_keyword("external", "false"),
                        prop_emit_ref("onActivate", "onNavigate"),
                    ],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            r.contains("Button(action: { dispatch(.navigate(href: target)) })"),
            "expected dispatch with the bare slot identifier (not a quoted literal), got:\n{r}"
        );
    }

    #[test]
    fn host_link_inside_indexed_for_dispatches_index_payload() {
        let layout = layout_with(
            "Nav",
            container_node(
                "Column",
                vec![node_with_props(
                    "For",
                    vec![
                        prop_slot_ref("each", "items"),
                        prop_keyword("as", "item"),
                        prop_keyword("index", "i"),
                    ],
                    vec![leaf(
                        "HostLink",
                        vec![
                            prop_string("href", "#"),
                            prop_keyword("label", "item"),
                            prop_keyword("external", "false"),
                            prop_emit_ref("onActivate", "onSelect"),
                        ],
                    )],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "Nav",
                vec![slot(
                    "items",
                    SlotType::List(Box::new(ListInnerType::Text)),
                    true,
                )],
                vec![emit(
                    "onSelect",
                    vec![param("index", EmitPayloadType::Number)],
                )],
            ),
            &layout,
            &empty_style("Nav"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains("let i: Double = Double(_swiftIdxi)"),
            "expected numeric For index binding, got:\n{out}"
        );
        assert!(
            out.contains("dispatch(.select(index: i))"),
            "expected HostLink to dispatch index payload, got:\n{out}"
        );
        assert!(
            out.contains("Text(item)"),
            "expected HostLink label to use For item binding, got:\n{out}"
        );
    }

    /// UI29-4 SwiftUI test 3 — `HostTooltip` wraps its child in a
    /// `VStack` and attaches `.help("text")` to it. The `.help`
    /// modifier is macOS / iOS 16+.
    #[test]
    fn host_tooltip_wraps_child_in_vstack_with_help_modifier() {
        let m = component("X", vec![], vec![]);
        let l = layout_with(
            "X",
            container_node(
                "Box",
                vec![LayoutNode {
                    tag: "HostTooltip".to_string(),
                    part_name: None,
                    props: vec![prop_string("text", "Click to submit")],
                    children: vec![leaf("HostButton", vec![prop_string("label", "Submit")])],
                }],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(r.contains("VStack {"), "expected VStack wrapper, got:\n{r}");
        assert!(
            r.contains(".help(\"Click to submit\")"),
            "expected .help modifier, got:\n{r}"
        );
    }

    /// UI29-4 SwiftUI test 4 — bare `HostNumberInput` with
    /// `placeholder` + `value` slot lowers to `TextField(placeholder,
    /// value: .constant(slot), format: .number)`.
    #[test]
    fn host_number_input_with_placeholder_and_value_slot_emits_textfield() {
        let m = component("X", vec![slot("count", SlotType::Number, true)], vec![]);
        let l = layout_with(
            "X",
            container_node(
                "Box",
                vec![leaf(
                    "HostNumberInput",
                    vec![
                        prop_string("placeholder", "Enter a number"),
                        prop_slot_ref("value", "count"),
                    ],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            r.contains("TextField(\"Enter a number\", value: .constant(count), format: .number)"),
            "expected TextField with .number format, got:\n{r}"
        );
    }

    /// EM-14 — a bound `placeholder` is the `TextField` title, as a
    /// `String` (`String(describing:)`), so `init(_:value:format:)` takes
    /// it through its `StringProtocol` overload. This read string literals
    /// only, so mosaic-pkg-toolkit's `NumberInput` (`placeholder : slot:
    /// placeholder`) emitted `TextField("", …)` with nothing reported.
    #[test]
    fn host_number_input_bound_placeholder_is_the_textfield_title() {
        let m = component(
            "X",
            vec![
                slot("count", SlotType::Number, true),
                slot("amount-hint", SlotType::Text, false),
            ],
            vec![],
        );
        for (placeholder, title) in [
            (
                prop_slot_ref("placeholder", "amount-hint"),
                "String(describing: amountHint)",
            ),
            (prop_keyword("placeholder", "hint"), "String(describing: hint)"),
            (
                prop_expr("placeholder", "( hints[0] )"),
                "String(describing: ( hints[0] ))",
            ),
        ] {
            let l = layout_with(
                "X",
                container_node(
                    "Box",
                    vec![leaf(
                        "HostNumberInput",
                        vec![placeholder, prop_slot_ref("value", "count")],
                    )],
                ),
            );
            let r = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
            let expected = format!("TextField({title}, value: .constant(count), format: .number)");
            assert!(r.contains(&expected), "expected `{expected}`, got:\n{r}");
        }
    }

    /// EM-14 — a slot name that is not a Swift identifier is refused
    /// instead of being spliced into the title expression.
    #[test]
    fn host_number_input_placeholder_unsafe_slot_name_is_rejected() {
        let m = component("X", vec![], vec![]);
        let l = layout_with(
            "X",
            container_node(
                "Box",
                vec![leaf(
                    "HostNumberInput",
                    vec![prop_slot_ref("placeholder", "x) + evil(")],
                )],
            ),
        );
        let err = from_pipeline(&m, &l, &empty_style("X")).unwrap_err();
        assert!(matches!(err, PipelineEmitError::UnsafeSlotName(_)), "got {err:?}");
    }

    /// UI29-4 SwiftUI test 5 — `onChange: emit: onSet` makes the
    /// number TextField editable by routing writes through a binding
    /// setter that dispatches the new numeric value.
    #[test]
    fn host_number_input_on_change_emits_binding_setter_dispatch() {
        let m = component(
            "X",
            vec![slot("count", SlotType::Number, true)],
            vec![emit("onSet", vec![param("value", EmitPayloadType::Number)])],
        );
        let l = layout_with(
            "X",
            container_node(
                "Box",
                vec![leaf(
                    "HostNumberInput",
                    vec![
                        prop_slot_ref("value", "count"),
                        prop_emit_ref("onChange", "onSet"),
                    ],
                )],
            ),
        );
        let r = from_pipeline(&m, &l, &empty_style("X")).unwrap().output;
        assert!(
            r.contains(
                "TextField(\"\", value: Binding(get: { count }, set: { dispatch(.set(value: $0)) }), format: .number)"
            ),
            "expected Binding setter with dispatch, got:\n{r}"
        );
        assert!(
            !r.contains(".onChange(of:"),
            "HostNumberInput should dispatch through the binding setter only, got:\n{r}"
        );
    }

    // =================================================================
    // UI32-K-swiftui — `--emit-project` SwiftPM shell tests
    //
    // Covers UI32 spec §3.1-§3.8 per-PR gates:
    //   §3.4 Composable     : default options = no project shell.
    //   §3.5 Banner          : every emitted file starts with banner.
    //   §3.1 Reproducible    : two runs produce byte-identical output.
    //   §3.6.1 Validation    : Swift keyword collision → fail-loud.
    //   §3.6.2 SwiftUI row   : keyword reject-list enforced.
    //   §3.6.3 Pinning       : Package.swift carries pinned versions.
    //   §3.7 Output paths    : only the spec §2.2 enumeration.
    //   §3.8 No env reads    : no /Users/, $HOME, etc. in output.
    // =================================================================

    #[test]
    fn ui32_emit_project_false_is_backward_compatible_with_from_pipeline() {
        let m = component("X", vec![], vec![]);
        let l = layout_with("X", container_node("Box", vec![]));
        let s = empty_style("X");

        let legacy = from_pipeline(&m, &l, &s).unwrap();
        let extended = from_pipeline_with_options(&m, &l, &s, &EmitOptions::default()).unwrap();

        assert_eq!(legacy.output, extended.output, ".swift bytes diverged");
        assert_eq!(legacy.component_name, extended.component_name);
        assert!(
            extended.project.is_none(),
            "default options must NOT emit a project shell"
        );
    }

    fn shell_with_variants(variants: Vec<LayoutChoice>) -> Result<String, PipelineEmitError> {
        let m = component("Hello", vec![], vec![]);
        let l = layout_with("Hello", container_node("Box", vec![]));
        let options = EmitOptions {
            emit_project: true,
            layout_variants: variants,
            ..EmitOptions::default()
        };
        Ok(from_pipeline_with_options(&m, &l, &empty_style("Hello"), &options)?
            .project
            .expect("project")
            .app_swift)
    }

    #[test]
    fn a_shell_without_variants_has_no_selector() {
        let app = shell_with_variants(vec![]).unwrap();
        assert!(!app.contains("MosaicEnvironmentReader"), "{app}");
        assert!(app.contains("      HelloView("), "{app}");
    }

    #[test]
    fn a_shell_with_variants_selects_by_the_rules_in_order() {
        let app = shell_with_variants(vec![
            LayoutChoice {
                variant: "compact".into(),
                conditions: vec![("size-class".into(), "compact".into())],
            },
            LayoutChoice {
                variant: "touch".into(),
                conditions: vec![
                    ("pointer".into(), "coarse".into()),
                    ("hover".into(), "none".into()),
                ],
            },
        ])
        .unwrap();
        assert!(app.contains("MosaicEnvironmentReader { environment in"), "{app}");
        assert!(app.contains("case \"compact\":\n      HelloCompactView("), "{app}");
        assert!(app.contains("case \"touch\":\n      HelloTouchView("), "{app}");
        assert!(app.contains("default:\n      HelloView("), "{app}");
        let compact = app
            .find("if environment.value(\"size-class\") == \"compact\" { return \"compact\" }")
            .expect("compact rule");
        let touch = app
            .find("if environment.value(\"pointer\") == \"coarse\" && environment.value(\"hover\") == \"none\" { return \"touch\" }")
            .expect("touch rule");
        assert!(compact < touch, "rules keep their order");
        // The selector types follow the host state, outside the WindowGroup
        // the builder's shell edits anchor on.
        let host_state = app.find("class MosaicHostState").expect("host state");
        assert!(app.find("enum MosaicLayoutSelector").unwrap() > host_state);
    }

    fn runtime_shell(variants: Vec<LayoutChoice>) -> String {
        let m = component("Hello", vec![], vec![]);
        let l = layout_with("Hello", container_node("Box", vec![]));
        let options = EmitOptions {
            emit_project: true,
            require_runtime: true,
            layout_variants: variants,
            ..EmitOptions::default()
        };
        from_pipeline_with_options(&m, &l, &empty_style("Hello"), &options)
            .unwrap()
            .project
            .expect("project")
            .app_swift
    }

    #[test]
    fn a_runtime_backed_shell_reports_its_environment() {
        // UI48 ENV4: observed even with a single layout, and reported through
        // `.task(id:)` keyed on the six values, so only a bucket change resends.
        let app = runtime_shell(vec![]);
        assert!(app.contains("MosaicEnvironmentReader { environment in"), "{app}");
        assert!(
            app.contains(".task(id: environment.report) {\n          host.reportEnvironment(environment)"),
            "{app}"
        );
        assert!(app.contains("func reportEnvironment(_ environment: MosaicObservedEnvironment)"), "{app}");
        assert!(
            app.contains("@objc optional func reportEnvironment(_ environment: NSDictionary) -> NSDictionary?"),
            "{app}"
        );
        // A props-less update (an environment the app ignored) keeps the view.
        assert!(app.contains("if response[\"props\"] is NSNull { return }"), "{app}");
        // No variants, so no selector.
        assert!(!app.contains("enum MosaicLayoutSelector"), "{app}");
    }

    #[test]
    fn the_environment_report_uses_the_runtime_wire_names() {
        // `mosaic-app-runtime`'s `Environment::from_payload` requires exactly
        // these keys, camelCase, with the reader's kebab-case values.
        let app = runtime_shell(vec![]);
        for (key, axis) in [
            ("colorScheme", "color-scheme"),
            ("sizeClass", "size-class"),
            ("pointer", "pointer"),
            ("hover", "hover"),
            ("orientation", "orientation"),
            ("reducedMotion", "reduced-motion"),
        ] {
            assert!(
                app.contains(&format!("\"{key}\": value(\"{axis}\")")),
                "missing {key}:\n{app}"
            );
        }
    }

    #[test]
    fn a_runtime_backed_shell_with_variants_selects_and_reports() {
        let app = runtime_shell(vec![LayoutChoice {
            variant: "compact".into(),
            conditions: vec![("size-class".into(), "compact".into())],
        }]);
        assert!(app.contains("case \"compact\":\n      HelloCompactView("), "{app}");
        assert!(app.contains("enum MosaicLayoutSelector"), "{app}");
        assert!(app.contains(".task(id: environment.report)"), "{app}");
        assert_eq!(app.matches("struct MosaicEnvironmentReader").count(), 1, "{app}");
    }

    #[test]
    fn a_sample_shell_with_variants_selects_without_reporting() {
        // No runtime to tell: the shell still observes, to choose a layout.
        let app = shell_with_variants(vec![LayoutChoice {
            variant: "compact".into(),
            conditions: vec![("size-class".into(), "compact".into())],
        }])
        .unwrap();
        assert!(app.contains("MosaicEnvironmentReader { environment in"), "{app}");
        assert!(!app.contains("reportEnvironment"), "{app}");
    }

    #[test]
    fn a_shell_refuses_variant_data_it_cannot_write_safely() {
        let bad = |variant: &str, axis: &str, value: &str| {
            shell_with_variants(vec![LayoutChoice {
                variant: variant.into(),
                conditions: vec![(axis.into(), value.into())],
            }])
            .is_err()
        };
        assert!(bad("comp act", "size-class", "compact"));
        assert!(bad("compact", "size-class\") == \"x", "compact"));
        assert!(bad("compact", "size-class", "compact\" || true"));
        assert!(!bad("compact", "size-class", "compact"));
    }

    #[test]
    fn ui32_emit_project_true_returns_project_files() {
        let m = component("Hello", vec![], vec![]);
        let l = layout_with("Hello", container_node("Box", vec![]));
        let s = empty_style("Hello");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;
        let r = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        assert!(
            r.project.is_some(),
            "emit_project: true must produce a shell"
        );
    }

    #[test]
    fn ui32_every_emitted_side_file_carries_auto_generated_banner() {
        let m = component("Hello", vec![], vec![]);
        let l = layout_with("Hello", container_node("Box", vec![]));
        let s = empty_style("Hello");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .expect("project shell expected");

        // Package.swift starts with `// swift-tools-version:` per
        // SwiftPM convention; the banner sits on line 2.
        assert!(
            proj.package_swift.starts_with("// swift-tools-version:"),
            "Package.swift must start with `// swift-tools-version:`"
        );
        assert!(
            proj.package_swift
                .contains("AUTO-GENERATED by mosaic-compile"),
            "Package.swift missing banner"
        );
        // App.swift starts with the banner directly.
        assert!(
            proj.app_swift.starts_with("// AUTO-GENERATED"),
            "Sources/App/App.swift must START with banner"
        );
        // README.md uses HTML-comment syntax.
        assert!(
            proj.readme.starts_with("<!-- AUTO-GENERATED"),
            "README.md must START with banner"
        );
    }

    #[test]
    fn ui32_emit_project_is_byte_deterministic() {
        let m = component("Deterministic", vec![], vec![]);
        let l = layout_with("Deterministic", container_node("Box", vec![]));
        let s = empty_style("Deterministic");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;

        let a = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        let b = from_pipeline_with_options(&m, &l, &s, &opts).unwrap();
        assert_eq!(a.output, b.output, ".swift is not deterministic");
        assert_eq!(a.project, b.project, "project shell is not deterministic");
    }

    /// §3.6.1 + §3.6.2 SwiftUI row defense-in-depth: a component
    /// name that's a valid mosmodel `NAME` (`/[A-Za-z][A-Za-z0-9]*(-...)*/`)
    /// but NOT a valid Swift identifier (because hyphens are
    /// allowed in mosmodel but rejected by Swift) MUST fail-loud
    /// — otherwise `<Foo-Bar>View()` would produce an obscure
    /// `swift build` error. Flagged by the L7 security review.
    #[test]
    fn ui32_hyphenated_component_name_returns_invalid_swift_identifier_error() {
        let m = component("Foo-Bar", vec![], vec![]);
        let l = layout_with("Foo-Bar", container_node("Box", vec![]));
        let s = empty_style("Foo-Bar");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;

        let err =
            from_pipeline_with_options(&m, &l, &s, &opts).expect_err("hyphenated name must error");
        let msg = format!("{err}");
        assert!(
            msg.contains("'Foo-Bar'") && msg.contains("Swift identifier"),
            "expected invalid Swift identifier error, got: {msg}"
        );
    }

    /// §3.6.1 + §3.6.2 SwiftUI row: a component name that's a Swift
    /// reserved keyword (e.g., `Class`, `Protocol`, `Actor`) MUST
    /// fail-loud, not silently emit backtick-quoted Swift.
    #[test]
    fn ui32_swift_keyword_component_name_returns_error() {
        let m = component("Class", vec![], vec![]);
        let l = layout_with("Class", container_node("Box", vec![]));
        let s = empty_style("Class");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;

        let err = from_pipeline_with_options(&m, &l, &s, &opts)
            .expect_err("Swift keyword collision must error");
        let msg = format!("{err}");
        assert!(
            msg.contains("'Class'") && msg.contains("Swift reserved keyword"),
            "expected Swift keyword collision error, got: {msg}"
        );
    }

    /// §3.6.3 Pinning. Package.swift carries the default pinned
    /// swift-tools-version and macOS deployment target.
    #[test]
    fn ui32_package_swift_carries_pinned_default_versions_exactly() {
        let m = component("X", vec![], vec![]);
        let l = layout_with("X", container_node("Box", vec![]));
        let s = empty_style("X");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        assert!(
            proj.package_swift.contains("// swift-tools-version: 5.10"),
            "expected swift-tools-version 5.10, got:\n{}",
            proj.package_swift
        );
        assert!(
            proj.package_swift
                .contains("platforms: [.macOS(.v13), .iOS(.v16)]"),
            "expected macOS .v13 and iOS .v16 platform pins, got:\n{}",
            proj.package_swift
        );
    }

    /// README platform wording for the generated SwiftUI shell.
    #[test]
    fn ui32_readme_documents_macos_and_ios_ready_shell() {
        let m = component("LanguageDeck", vec![], vec![]);
        let l = layout_with("LanguageDeck", container_node("Box", vec![]));
        let s = empty_style("LanguageDeck");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();

        assert!(proj.readme.contains("SwiftUI macOS and iOS-ready shell"));
        assert!(proj.readme.contains("## Run on macOS"));
        assert!(proj.readme.contains("## Use from iOS"));
        assert!(proj
            .readme
            .contains("`Package.swift` pins both `.macOS(.v13)` and `.iOS(.v16)`"));
        assert!(proj.readme.contains("Sources/App/LanguageDeck.swift"));
        assert!(
            !proj.readme.contains("mv LanguageDeck.swift"),
            "README should not tell package builds to move a file that pkg already nests"
        );
    }

    /// §3.7 Output paths tripwire.
    #[test]
    fn ui32_project_files_struct_exposes_only_spec_22_swiftui_files() {
        let m = component("X", vec![], vec![]);
        let l = layout_with("X", container_node("Box", vec![]));
        let s = empty_style("X");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        let ProjectFiles {
            package_swift,
            app_swift,
            readme,
        } = proj;
        assert!(!package_swift.is_empty(), "Package.swift empty");
        assert!(!app_swift.is_empty(), "Sources/App/App.swift empty");
        assert!(!readme.is_empty(), "README.md empty");
    }

    #[test]
    fn ui32_emitted_files_contain_no_environment_specific_strings() {
        let m = component("X", vec![], vec![]);
        let l = layout_with("X", container_node("Box", vec![]));
        let s = empty_style("X");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        let all = format!(
            "{}\n{}\n{}",
            proj.package_swift, proj.app_swift, proj.readme
        );
        for banned in ["/Users/", "/home/", "C:\\Users\\", "$HOME"] {
            assert!(
                !all.contains(banned),
                "emitted shell contains environment-specific fragment `{banned}`"
            );
        }
    }

    /// App.swift mounts the component's `View` struct in a
    /// WindowGroup. The component-name suffix `View` comes from the
    /// emitter's documented `{component_name}View` convention.
    #[test]
    fn ui32_app_swift_mounts_component_view_in_window_group() {
        let m = component("MyWidget", vec![], vec![]);
        let l = layout_with("MyWidget", container_node("Box", vec![]));
        let s = empty_style("MyWidget");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();
        // Must use @main App + WindowGroup + the {Component}View
        // initializer.
        assert!(
            proj.app_swift.contains("@main"),
            "App.swift must declare @main"
        );
        assert!(
            proj.app_swift.contains("WindowGroup(\"MyWidget\")"),
            "App.swift must wrap in WindowGroup titled with component name"
        );
        assert!(
            proj.app_swift.contains("MyWidgetView("),
            "App.swift must instantiate MyWidgetView"
        );
        assert!(
            proj.app_swift.contains("dispatch: { event in"),
            "App.swift must provide a dispatch closure"
        );
        assert!(
            proj.app_swift.contains("host.dispatch(event)"),
            "App.swift should dispatch the Mosaic wire envelope through the host"
        );
        assert!(proj
            .app_swift
            .contains("host.runInteractionAcceptanceIfRequested()"));
        assert!(proj
            .app_swift
            .contains("@objc optional func runInteractionAcceptance()"));
    }

    #[test]
    fn ui32_app_swift_exposes_optional_mosaic_host_bridge() {
        let m = component(
            "Hostable",
            vec![
                slot("title", SlotType::Text, true),
                slot("count", SlotType::Number, true),
                slot("enabled", SlotType::Bool, true),
                slot("items", SlotType::List(Box::new(ListInnerType::Text)), true),
            ],
            vec![emit("onTap", vec![])],
        );
        let l = layout_with("Hostable", container_node("Box", vec![]));
        let s = empty_style("Hostable");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();

        assert!(proj.app_swift.contains("import Combine"));
        assert!(proj
            .app_swift
            .contains("@StateObject private var host = MosaicHostState()"));
        assert!(proj
            .app_swift
            .contains("@Published var lastHostIntent: [String: Any]? = nil"));
        assert!(proj
            .app_swift
            .contains("private func applyHostResponse(_ response: [String: Any]?)"));
        assert!(proj.app_swift.contains("self.lastHostIntent = intent"));
        assert!(proj
            .app_swift
            .contains("@objc protocol MosaicHostBridgeObject"));
        assert!(proj.app_swift.contains("MosaicHostBridge.load()"));
        assert!(proj
            .app_swift
            .contains("[\"App.MosaicHost\", \"MosaicHost\"]"));
        assert!(proj.app_swift.contains("NSClassFromString(className)"));
        assert!(proj.app_swift.contains(
            "title: MosaicHostValue.string(host.props, \"title\", fallback: \"Sample Title\"),"
        ));
        assert!(proj
            .app_swift
            .contains("count: MosaicHostValue.double(host.props, \"count\", fallback: 0),"));
        assert!(proj
            .app_swift
            .contains("enabled: MosaicHostValue.bool(host.props, \"enabled\", fallback: false),"));
        assert!(proj
            .app_swift
            .contains("items: MosaicHostValue.stringList(host.props, \"items\", fallback: []),"));
        assert!(proj.app_swift.contains("host.dispatch(event)"));
        assert!(proj
            .app_swift
            .contains("applyHostResponse(bridge.handleEvent(event.mosaicEnvelope as NSDictionary"));
        assert!(proj
            .app_swift
            .contains("bridge?.setPropsChangedHandler? { [weak self] in"));
        assert!(proj.app_swift.contains("DispatchQueue.main.async"));
        assert!(proj.app_swift.contains(
            "@objc optional func setPropsChangedHandler(_ handler: @escaping () -> Void)"
        ));
        assert!(proj
            .app_swift
            .contains("applyHostResponse(bridge?.applyProps() as? [String: Any])"));
    }

    #[test]
    fn native_complete_app_swift_requires_runtime_props_without_preview_fallbacks() {
        let mut title = slot("title", SlotType::Text, false);
        title.default = Some(SlotDefault::Text("Authored title".to_string()));
        let m = component(
            "Hostable",
            vec![
                title,
                slot("count", SlotType::Number, true),
                slot("enabled", SlotType::Bool, false),
                slot("items", SlotType::List(Box::new(ListInnerType::Text)), true),
            ],
            vec![emit("onTap", vec![])],
        );
        let l = layout_with("Hostable", container_node("Box", vec![]));
        let s = empty_style("Hostable");
        let opts = EmitOptions {
            emit_project: true,
            require_runtime: true,
            ..Default::default()
        };
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .expect("runtime-required project shell");

        assert!(proj
            .app_swift
            .contains("init(loader: @escaping Loader = { MosaicRuntimeHost.loadRecoverable() })"));
        assert!(proj
            .app_swift
            .contains("private var bridge: MosaicHostBridgeObject?"));
        assert!(proj.app_swift.contains("MosaicStartupView(host: host)"));
        assert!(proj
            .app_swift
            .contains(".accessibilityIdentifier(\"mosaic-startup-loading\")"));
        assert!(proj
            .app_swift
            .contains(".accessibilityIdentifier(\"mosaic-startup-failure\")"));
        assert!(proj
            .app_swift
            .contains("Text(\"Hostable could not start\")"));
        assert!(proj.app_swift.contains(
            "Text(\"Your saved tasks have not been changed. Retrying is safe.\")"
        ));
        assert!(proj
            .app_swift
            .contains("Button(\"Try again\") { host.retryStartup() }"));
        assert!(proj.app_swift.contains("candidate.close()"));
        assert!(proj
            .app_swift
            .contains("candidate.setPropsChangedHandler { [weak self] in"));
        assert!(proj.app_swift.contains(
            "title: MosaicHostValue.optionalString(host.props, \"title\") ?? \"Authored title\","
        ));
        assert!(proj
            .app_swift
            .contains("count: MosaicHostValue.requiredDouble(host.props, \"count\"),"));
        assert!(proj
            .app_swift
            .contains("enabled: MosaicHostValue.optionalBool(host.props, \"enabled\"),"));
        assert!(proj
            .app_swift
            .contains("items: MosaicHostValue.requiredStringList(host.props, \"items\"),"));
        assert!(proj
            .app_swift
            .contains("preconditionFailure(\"Mosaic runtime update omitted props\")"));
        assert!(proj
            .app_swift
            .contains("applyHostResponse(bridge?.handleEvent([\"payload\": event.mosaicPayload] as NSDictionary"));
        assert!(!proj.app_swift.contains("MosaicHostBridge.load()"));
        assert!(!proj.app_swift.contains("NSClassFromString"));
        assert!(!proj.app_swift.contains("print(\"Mosaic dispatch:"));
        assert!(!proj.app_swift.contains("Sample Count"));
        assert!(proj
            .readme
            .contains("requires Mosaic's standard Rust application runtime"));
        assert!(proj
            .readme
            .contains("never substitutes preview/sample values"));
    }

    #[test]
    fn ui32_app_swift_passes_sample_slot_values_to_component_view() {
        let mut display_name = slot("display-name", SlotType::Text, false);
        display_name.default = Some(SlotDefault::Text("Ada".to_string()));
        let m = component(
            "ProfileCard",
            vec![
                display_name,
                slot("age", SlotType::Number, true),
                slot("is-active", SlotType::Bool, true),
                slot("avatar-url", SlotType::Image, true),
                slot("accent", SlotType::Color, true),
                slot("tags", SlotType::List(Box::new(ListInnerType::Text)), true),
            ],
            vec![],
        );
        let l = layout_with("ProfileCard", container_node("Box", vec![]));
        let s = empty_style("ProfileCard");
        let mut opts = EmitOptions::default();
        opts.emit_project = true;
        let proj = from_pipeline_with_options(&m, &l, &s, &opts)
            .unwrap()
            .project
            .unwrap();

        assert!(
            proj.app_swift.contains("ProfileCardView("),
            "App.swift must instantiate ProfileCardView"
        );
        assert!(
            proj.app_swift
                .contains("displayName: MosaicHostValue.string(host.props, \"display-name\", fallback: \"Ada\"),"),
            "text defaults should flow into the generated initializer fallback"
        );
        assert!(
            proj.app_swift
                .contains("age: MosaicHostValue.double(host.props, \"age\", fallback: 0),"),
            "number slots need a sample value"
        );
        assert!(
            proj.app_swift.contains(
                "isActive: MosaicHostValue.bool(host.props, \"is-active\", fallback: false),"
            ),
            "bool slots need a sample value"
        );
        assert!(
            proj.app_swift
                .contains("avatarUrl: MosaicHostValue.string(host.props, \"avatar-url\", fallback: \"sample-image\"),"),
            "image slots need a sample value"
        );
        assert!(
            proj.app_swift.contains(
                "accent: MosaicHostValue.string(host.props, \"accent\", fallback: \"#808080\"),"
            ),
            "color slots need a sample value"
        );
        assert!(
            proj.app_swift
                .contains("tags: MosaicHostValue.stringList(host.props, \"tags\", fallback: []),"),
            "list slots need an empty sample value"
        );
        assert!(
            proj.app_swift.contains("dispatch: { event in"),
            "the generated initializer must pass dispatch last"
        );
        assert!(
            proj.app_swift.contains("host.dispatch(event)"),
            "dispatch should route through the optional Mosaic host state"
        );
    }

    /// Truth table for is_swift_keyword. Covers the
    /// PascalCase subset of Swift reserved words.
    #[test]
    fn ui32_is_swift_keyword_truth_table() {
        // Rejected (PascalCase Swift keywords)
        assert!(is_swift_keyword("Class"));
        assert!(is_swift_keyword("Protocol"));
        assert!(is_swift_keyword("Actor"));
        assert!(is_swift_keyword("Self"));
        assert!(is_swift_keyword("Any"));
        assert!(is_swift_keyword("Type"));
        // Accepted (non-keyword PascalCase names)
        assert!(!is_swift_keyword("Hello"));
        assert!(!is_swift_keyword("HostTable"));
        assert!(!is_swift_keyword("MyWidget"));
        assert!(!is_swift_keyword("Component"));
        // The check is case-sensitive; lowercase variants would never
        // pass the upstream validator anyway (PascalCase required).
        assert!(!is_swift_keyword("class")); // not in our PascalCase set
    }

    // =====================================================================
    // Part-style lowering tests (UI33 style-inlining v1)
    //
    // Cover the new `build_part_style_map` / `swiftui_color_value` /
    // `swiftui_modifier_chain` helpers and confirm the modifier chain is
    // spliced onto the right node by `emit_view_tree`.
    // =====================================================================

    /// Small helper to build a `StyleProp` quickly.
    fn sp(name: &str, value: &str) -> StyleProp {
        StyleProp {
            name: name.to_string(),
            value: value.to_string(),
        }
    }

    fn transition(property: &str, duration: &str, easing: &str) -> StyleTransition {
        StyleTransition {
            property: property.to_string(),
            duration: duration.to_string(),
            easing: easing.to_string(),
        }
    }

    /// Build a `StyleDef` with a single `part name { base props }`.
    fn style_with_part(component: &str, part_name: &str, props: Vec<StyleProp>) -> StyleDef {
        StyleDef {
            component_name: component.to_string(),
            parts: vec![PartStyle {
                name: part_name.to_string(),
                base: props,
                transitions: vec![],
                states: Vec::new(),
            }],
        }
    }

    /// Build a Box layout whose root carries a `part_name`.
    fn box_layout_with_part(component: &str, part: &str) -> LayoutDef {
        LayoutDef {
            component_name: component.to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some(part.to_string()),
                props: Vec::new(),
                children: Vec::new(),
            },
        }
    }

    // ---------------------------------------------------------------------
    // T1 — `build_part_style_map` returns a map keyed by part name.
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_map_keys_by_part_name() {
        let s = StyleDef {
            component_name: "Demo".to_string(),
            parts: vec![
                PartStyle {
                    name: "cell".to_string(),
                    base: vec![sp("padding", "2px")],
                    transitions: vec![],
                    states: Vec::new(),
                },
                PartStyle {
                    name: "header".to_string(),
                    base: vec![sp("font-weight", "bold")],
                    transitions: vec![],
                    states: Vec::new(),
                },
            ],
        };
        let map = build_part_style_map(&s);
        assert_eq!(map.entries.len(), 2);
        assert!(map.contains_key("cell"));
        assert!(map.contains_key("header"));
        // Empty StyleDef → empty map (the `empty_style` helper path).
        assert!(
            build_part_style_map(&empty_style("Demo"))
                .entries
                .is_empty()
        );
    }

    // ---------------------------------------------------------------------
    // T2 — Unknown / unsupported properties are silently skipped.
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_unknown_properties_skipped_silently() {
        // border-collapse, outline, cursor — none map to a SwiftUI modifier.
        let props = vec![
            sp("border-collapse", "collapse"),
            sp("outline", "none"),
            sp("cursor", "pointer"),
        ];
        let chain = swiftui_modifier_chain(&props, &[], 0, None);
        assert_eq!(chain, "");
    }

    #[test]
    fn degree_rotation_wraps_the_painted_surface_before_its_shadow() {
        let props = vec![
            sp("width", "12"), sp("height", "12"),
            sp("background", "#000"), sp("border-width", "1"),
            sp("transform", "\"rotate(45deg)\""), sp("elevation", "raised"),
        ];
        let (chain, drops) = swiftui_modifier_chain_with_drops(&props, &[], &[], 0, None);
        let rotation = chain.find(".rotationEffect(.degrees(45))").expect("diamond rotation");
        assert!(chain.find(".frame(").unwrap() < rotation);
        assert!(chain.find(".background(").unwrap() < rotation);
        assert!(chain.find(".border(").unwrap() < rotation);
        assert!(rotation < chain.find(".shadow(").unwrap());
        assert!(drops.is_empty(), "{drops:?}");
    }

    #[test]
    fn degree_rotation_preserves_state_precedence_and_zero_fallback() {
        let first = vec![sp("transform", "rotate(-22.5deg)")];
        let second = vec![sp("transform", "rotate(90deg)")];
        let layers = vec![
            StateLayer { cond_expr: "first".into(), props: &first, transitions: &[] },
            StateLayer { cond_expr: "second".into(), props: &second, transitions: &[] },
        ];
        let chain = swiftui_modifier_chain(&[sp("transform", "rotate(45deg)")], &layers, 0, None);
        assert!(chain.contains(".rotationEffect(.degrees(((second) ? 90 : ((first) ? -22.5 : 45))))"), "{chain}");
        let state_only = swiftui_modifier_chain(&[], &layers[..1], 0, None);
        assert!(state_only.contains(".degrees(((first) ? -22.5 : 0))"), "{state_only}");
    }

    #[test]
    fn unsupported_rotation_forms_remain_explicit_style_drops() {
        for value in ["rotate(1rad)", "rotate(50%)", "rotate(NaNdeg)",
            "rotate(infdeg)", "rotate(1e999deg)", "rotate(--2deg)",
            "rotate(45deg) scale(2)", "rotate(45deg); injected()", "none"] {
            let props = vec![sp("transform", value)];
            let (chain, drops) = swiftui_modifier_chain_with_drops(&props, &[], &[], 0, None);
            assert!(chain.is_empty(), "{value}: {chain}");
            assert_eq!(drops, props, "{value}");
        }
    }

    #[test]
    fn unsupported_state_rotation_is_visible_in_the_public_report() {
        let mut style = style_with_part("F", "c", vec![sp("transform", "rotate(45deg)")]);
        style.parts[0].states.push(StateStyle {
            slot: None, slot_is_bool: false, state: "hover".into(),
            props: vec![sp("transform", "scale(2)")], transitions: vec![],
        });
        let layout = gap_layout(None, "Box", "c");
        let drops = dropped_style_properties(&style, &layout);
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].name, "transform");
        assert_eq!(drops[0].value, "scale(2)");
        style.parts[0].states[0].props = vec![sp("transform", "rotate(-22.5deg)")];
        assert!(dropped_style_properties(&style, &layout).is_empty());
    }

    // ---------------------------------------------------------------------
    // T3 — width+height collapse to a single `.frame(width: N, height: N)`.
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_width_height_collapses_to_single_frame_call() {
        let props = vec![sp("width", "80px"), sp("height", "22px")];
        let chain = swiftui_modifier_chain(&props, &[], 0, None);
        assert_eq!(chain, "\n.frame(width: 80, height: 22)");
        // Singletons render as the one-side form so the user gets
        // SwiftUI's "intrinsic on the other axis" default.
        let only_w = swiftui_modifier_chain(&[sp("width", "80px")], &[], 0, None);
        assert_eq!(only_w, "\n.frame(width: 80)");
        let only_h = swiftui_modifier_chain(&[sp("height", "22px")], &[], 0, None);
        assert_eq!(only_h, "\n.frame(height: 22)");
    }

    // ---------------------------------------------------------------------
    // T4 — `#1e1e1e` → `Color(red: 0.118, green: 0.118, blue: 0.118)`.
    //
    // The 3-decimal-place rounding is load-bearing: `0x1e/255` is
    // `0.11764…`; we round to 3 dp so the generated source stays short
    // and unit-test assertions stay stable.
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_hex_background_converts_to_color_init() {
        assert_eq!(
            swiftui_color_value("#1e1e1e").as_deref(),
            Some("Color(red: 0.118, green: 0.118, blue: 0.118)")
        );
        // 3-char shorthand `#abc` -> `#aabbcc`.
        assert_eq!(
            swiftui_color_value("#fff").as_deref(),
            Some("Color(red: 1, green: 1, blue: 1)")
        );
        // Pure black / pure white round to integers (the trailing `.0`
        // is dropped by Rust's float formatting).
        assert_eq!(
            swiftui_color_value("#000000").as_deref(),
            Some("Color(red: 0, green: 0, blue: 0)")
        );
        // Named keyword passes through.
        assert_eq!(swiftui_color_value("white").as_deref(), Some("Color.white"));
        // #15141 -- an unknown name is DROPPED, not painted `Color.clear`.
        // This assertion used to pin the opposite, and that fallback is
        // exactly the bug: a view painted clear is invisible, and nothing
        // about the generated file says why. Dropping leaves the view
        // unstyled, which is visible and diagnosable.
        assert_eq!(swiftui_color_value("rebeccapurple"), None);
        assert_eq!(swiftui_color_value("inherit"), None);
        // `transparent` is still a real, authored answer.
        assert_eq!(swiftui_color_value("transparent").as_deref(), Some("Color.clear"));

        // Confirm the .background modifier line is emitted end-to-end.
        let chain = swiftui_modifier_chain(&[sp("background", "#1e1e1e")], &[], 0, None);
        assert_eq!(
            chain,
            "\n.background(Color(red: 0.118, green: 0.118, blue: 0.118))"
        );
    }

    // ---------------------------------------------------------------------
    // T5 — font-size + font-family monospace combine to a single .font().
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_font_size_and_monospace_combine_to_single_font_call() {
        let props = vec![sp("font-size", "12px"), sp("font-family", "monospace")];
        let chain = swiftui_modifier_chain(&props, &[], 0, None);
        assert_eq!(chain, "\n.font(.system(size: 12, design: .monospaced))\n.environment(\\._mosaicFontDesign, .monospaced)");

        // Standalone font-size emits the size-only form.
        let only_size = swiftui_modifier_chain(&[sp("font-size", "14px")], &[], 0, None);
        assert_eq!(only_size, "\n.font(.system(size: 14))");

        // Standalone monospace family emits the .body shape.
        let only_mono = swiftui_modifier_chain(&[sp("font-family", "monospace")], &[], 0, None);
        assert_eq!(only_mono, "\n.font(.system(.body, design: .monospaced))\n.environment(\\._mosaicFontDesign, .monospaced)");
    }

    // ---------------------------------------------------------------------
    // T6 — border-width + border-color → `.border(Color(...), width: N)`.
    // ---------------------------------------------------------------------

    /// UI79 — each authored edge draws on its own side and nowhere else.
    ///
    /// Asserted as a set: SwiftUI's `.border` strokes all four, so an
    /// emitter that fell back to it for a single authored edge would
    /// satisfy every positive assertion here.
    #[test]
    fn ui79_each_authored_edge_draws_only_itself() {
        // The control: no authored edge means no overlay at all, and the
        // all-four shorthand keeps emitting `.border` unchanged.
        let shorthand = swiftui_modifier_chain(
            &[sp("border-width", "1px"), sp("border-color", "#3f3f46")],
            &[],
            0,
            None,
        );
        assert!(
            !shorthand.contains("overlay(alignment:"),
            "the shorthand must not become per-edge overlays: {shorthand}"
        );

        let cases = [
            ("border-top-width", ".top", "height"),
            ("border-bottom-width", ".bottom", "height"),
            ("border-left-width", ".leading", "width"),
            ("border-right-width", ".trailing", "width"),
        ];
        for (prop, align, axis) in cases {
            let chain = swiftui_modifier_chain(&[sp(prop, "3px")], &[], 0, None);
            assert!(
                chain.contains(&format!(".overlay(alignment: {align})")),
                "{prop} — got: {chain}"
            );
            assert!(
                chain.contains(&format!(".frame({axis}: 3)")),
                "{prop} constrains the {axis} — got: {chain}"
            );
            assert_eq!(
                chain.matches("overlay(alignment:").count(),
                1,
                "{prop} must draw ONE edge, not four — got: {chain}"
            );
            assert!(
                !chain.contains(".border("),
                "{prop} must not also stroke all four — got: {chain}"
            );
        }

        // All four together, so the single-overlay assertion above is not
        // passing merely because the emitter can only produce one.
        let all = swiftui_modifier_chain(
            &[
                sp("border-top-width", "1px"),
                sp("border-right-width", "2px"),
                sp("border-bottom-width", "3px"),
                sp("border-left-width", "4px"),
            ],
            &[],
            0,
            None,
        );
        assert_eq!(all.matches("overlay(alignment:").count(), 4, "got: {all}");

        // An unauthored edge colour falls back to the shorthand — the CSS
        // cascade answer (UI79 §3 rule 3).
        let inherited = swiftui_modifier_chain(
            &[sp("border-color", "#3f3f46"), sp("border-bottom-width", "1px")],
            &[],
            0,
            None,
        );
        assert!(
            inherited.contains("Color(red: 0.247, green: 0.247, blue: 0.275)"),
            "got: {inherited}"
        );
    }

    /// UI79 — `border-top-left-radius` is a CORNER. Its name splits into
    /// `top-left` + `radius`, exactly the shape that fools a loose parse.
    #[test]
    fn ui79_a_corner_radius_is_not_an_edge() {
        assert!(per_edge_border("border-top-left-radius").is_none());
        assert!(per_edge_border("border-radius").is_none());
        assert!(per_edge_border("border-width").is_none());
        assert!(per_edge_border("border-bottom-style").is_none());
        assert_eq!(per_edge_border("border-bottom-width"), Some((2, "width")));
        assert_eq!(per_edge_border("border-left-color"), Some((3, "color")));
    }

    #[test]
    fn solid_edge_style_is_consumed_only_with_a_positive_width() {
        let props = |width: &str| {
            vec![
                sp("border-bottom-width", width),
                sp("border-bottom-style", "solid"),
            ]
        };
        assert!(lowered_solid_per_edge_style(
            &props("1px"),
            "border-bottom-style",
            "solid"
        ));
        assert!(!lowered_solid_per_edge_style(
            &props("0px"),
            "border-bottom-style",
            "solid"
        ));
        assert!(!lowered_solid_per_edge_style(
            &props("1px"),
            "border-bottom-style",
            "dashed"
        ));
    }

    #[test]
    fn part_style_border_width_and_color_emit_border_modifier() {
        let props = vec![sp("border-width", "1px"), sp("border-color", "#3f3f46")];
        let chain = swiftui_modifier_chain(&props, &[], 0, None);
        assert_eq!(
            chain,
            "\n.border(Color(red: 0.247, green: 0.247, blue: 0.275), width: 1)"
        );

        // border-width alone defaults to Color.gray so the modifier
        // still emits something predictable.
        let only_w = swiftui_modifier_chain(&[sp("border-width", "2px")], &[], 0, None);
        assert_eq!(only_w, "\n.border(Color.gray, width: 2)");

        // border-color WITHOUT border-width emits nothing (no width to
        // anchor the modifier to). `border-style: solid` is silently
        // skipped — SwiftUI's .border is always a solid stroke.
        let only_color = swiftui_modifier_chain(
            &[sp("border-color", "#aaa"), sp("border-style", "solid")],
            &[],
            0,
            None,
        );
        assert_eq!(only_color, "");
    }

    // ---------------------------------------------------------------------
    // T7 — End-to-end: Box with `[ cell ]` part_name + cell styles
    //                 produces the expected modifier chain in from_pipeline.
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_cell_styles_appear_in_from_pipeline_output() {
        let m = component("Grid", vec![], vec![]);
        let l = box_layout_with_part("Grid", "cell");
        let s = style_with_part(
            "Grid",
            "cell",
            vec![
                sp("border-width", "1px"),
                sp("border-color", "#3f3f46"),
                sp("padding", "2px"),
                sp("height", "22px"),
                sp("background", "#1e1e1e"),
            ],
        );
        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(out.contains(".frame(height: 22)"), "out = {out}");
        assert!(out.contains(".padding(2)"), "out = {out}");
        assert!(
            out.contains(".background(Color(red: 0.118, green: 0.118, blue: 0.118))"),
            "out = {out}"
        );
        assert!(
            out.contains(".border(Color(red: 0.247, green: 0.247, blue: 0.275), width: 1)"),
            "out = {out}"
        );
    }

    // ---------------------------------------------------------------------
    // T8 — A node with NO part_name produces NO modifier chain.
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_node_without_part_name_emits_no_modifier_chain() {
        let m = component("Plain", vec![], vec![]);
        let l = box_layout("Plain"); // root has part_name: None
                                     // Style declares a `cell` part — but the root isn't named `cell`,
                                     // so no chain should be spliced.
        let s = style_with_part(
            "Plain",
            "cell",
            vec![sp("padding", "8px"), sp("background", "#fff")],
        );
        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(!out.contains(".padding"), "out = {out}");
        assert!(!out.contains(".background"), "out = {out}");
    }

    // ---------------------------------------------------------------------
    // T9 — An empty PartStyleMap produces NO modifier chain even when the
    //      node has a part_name.
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_empty_map_emits_no_modifier_chain() {
        let m = component("Bare", vec![], vec![]);
        // Root carries part_name "cell" but style is empty — the
        // map.get("cell") returns None, no chain emitted.
        let l = box_layout_with_part("Bare", "cell");
        let s = empty_style("Bare");
        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(!out.contains(".padding"));
        assert!(!out.contains(".background"));
        assert!(!out.contains(".border"));
        assert!(!out.contains(".frame"));
    }

    // ---------------------------------------------------------------------
    // T10 — `font-weight: 600` and `font-weight: SemiBold` both lower to
    //       `.fontWeight(.semibold)`. Same for the bold (700) and medium
    //       (500) variants — covers numeric + CamelCase + lowercase
    //       spellings in one go.
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_font_weight_variants_all_lower_to_swiftui_weight() {
        // semibold synonyms.
        assert_eq!(
            swiftui_modifier_chain(&[sp("font-weight", "600")], &[], 0, None),
            "\n.fontWeight(.semibold)"
        );
        assert_eq!(
            swiftui_modifier_chain(&[sp("font-weight", "SemiBold")], &[], 0, None),
            "\n.fontWeight(.semibold)"
        );
        assert_eq!(
            swiftui_modifier_chain(&[sp("font-weight", "semibold")], &[], 0, None),
            "\n.fontWeight(.semibold)"
        );
        // bold synonyms.
        assert_eq!(
            swiftui_modifier_chain(&[sp("font-weight", "700")], &[], 0, None),
            "\n.fontWeight(.bold)"
        );
        assert_eq!(
            swiftui_modifier_chain(&[sp("font-weight", "bold")], &[], 0, None),
            "\n.fontWeight(.bold)"
        );
        // medium synonyms.
        assert_eq!(
            swiftui_modifier_chain(&[sp("font-weight", "500")], &[], 0, None),
            "\n.fontWeight(.medium)"
        );
        assert_eq!(
            swiftui_modifier_chain(&[sp("font-weight", "medium")], &[], 0, None),
            "\n.fontWeight(.medium)"
        );
        // Unknown weight — silently skipped (matches React emitter posture).
        assert_eq!(
            swiftui_modifier_chain(&[sp("font-weight", "ultraheavy")], &[], 0, None),
            ""
        );
    }

    // ---------------------------------------------------------------------
    // T11 — `strip_css_px` strips `px` suffix; falls through unchanged
    //       for non-px values (sanity check the helper).
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_strip_css_px_helper_behaviour() {
        assert_eq!(strip_css_px("12px"), "12");
        assert_eq!(strip_css_px("0px"), "0");
        // No suffix → passes through.
        assert_eq!(strip_css_px("auto"), "auto");
        assert_eq!(strip_css_px("12"), "12");
    }

    // ---------------------------------------------------------------------
    // T12 — Indentation: the chain renders with the requested `indent`
    //       spaces in front of each modifier line.
    // ---------------------------------------------------------------------

    #[test]
    fn part_style_chain_respects_indent_argument() {
        let chain = swiftui_modifier_chain(&[sp("padding", "4px")], &[], 12, None);
        assert_eq!(chain, "\n            .padding(4)");
    }

    // ---------------------------------------------------------------------
    // T13 — `text-align` maps to the `.frame(alignment:)` argument.
    //
    //   right/end   → .trailing
    //   center      → .center
    //   left/start  → .leading
    // ---------------------------------------------------------------------

    #[test]
    fn text_align_right_sets_frame_trailing_alignment() {
        // With width+height present, the alignment rides the SAME frame
        // call (no separate `.frame`).
        let chain = swiftui_modifier_chain(
            &[
                sp("width", "80px"),
                sp("height", "22px"),
                sp("text-align", "right"),
            ],
            &[],
            0,
            None,
        );
        assert_eq!(
            chain,
            "\n.frame(width: 80, height: 22, alignment: .trailing)"
        );
        // `end` is the logical synonym for `right`.
        let chain_end = swiftui_modifier_chain(
            &[sp("height", "22px"), sp("text-align", "end")],
            &[],
            0,
            None,
        );
        assert_eq!(chain_end, "\n.frame(height: 22, alignment: .trailing)");
    }

    #[test]
    fn text_align_center_and_left_map_to_center_and_leading() {
        let center = swiftui_modifier_chain(
            &[sp("width", "60px"), sp("text-align", "center")],
            &[],
            0,
            None,
        );
        assert_eq!(center, "\n.frame(width: 60, alignment: .center)");

        let left = swiftui_modifier_chain(
            &[sp("width", "60px"), sp("text-align", "left")],
            &[],
            0,
            None,
        );
        assert_eq!(left, "\n.frame(width: 60, alignment: .leading)");

        // `start` is the logical synonym for `left`.
        let start = swiftui_modifier_chain(
            &[sp("width", "60px"), sp("text-align", "start")],
            &[],
            0,
            None,
        );
        assert_eq!(start, "\n.frame(width: 60, alignment: .leading)");
    }

    #[test]
    fn text_align_without_width_or_height_emits_maxwidth_frame() {
        // No width/height — alignment still needs SOMETHING to align
        // within, so we stretch to `.infinity` (v1 cut).
        let chain = swiftui_modifier_chain(&[sp("text-align", "right")], &[], 0, None);
        assert_eq!(chain, "\n.frame(maxWidth: .infinity, alignment: .trailing)");
    }

    #[test]
    fn text_align_unrecognised_value_emits_no_alignment() {
        // `justify` has no SwiftUI Alignment analog → no frame at all
        // (no width/height/alignment present).
        let chain = swiftui_modifier_chain(&[sp("text-align", "justify")], &[], 0, None);
        assert_eq!(chain, "");
    }

    // ---------------------------------------------------------------------
    // T14 — Modifier ORDER (the cell-fill bug fix).  For a part with
    // padding + height + background + border, the chain MUST be:
    //   .padding  →  .frame  →  .background  →  .border
    // so the background fills, and border strokes, the full frame.
    // ---------------------------------------------------------------------

    #[test]
    fn modifier_order_padding_before_frame_before_background_and_border() {
        let chain = swiftui_modifier_chain(
            &[
                sp("padding", "2px"),
                sp("height", "22px"),
                sp("background", "#1e1e1e"),
                sp("border-width", "1px"),
            ],
            &[],
            0,
            None,
        );
        let pad_at = chain.find(".padding").expect("padding present");
        let frame_at = chain.find(".frame").expect("frame present");
        let bg_at = chain.find(".background").expect("background present");
        let border_at = chain.find(".border").expect("border present");
        assert!(pad_at < frame_at, "padding must precede frame:\n{chain}");
        assert!(frame_at < bg_at, "frame must precede background:\n{chain}");
        assert!(frame_at < border_at, "frame must precede border:\n{chain}");
        assert!(
            bg_at < border_at,
            "background must precede border:\n{chain}"
        );
    }

    // ---------------------------------------------------------------------
    // T15 — `injected_width` FORCES the frame to emit (even with no width
    // prop) and takes precedence over any part `width`.  It merges with
    // the part's own height + alignment and lands BEFORE background/border.
    // ---------------------------------------------------------------------

    #[test]
    fn injected_width_merges_into_frame_before_paint() {
        let chain = swiftui_modifier_chain(
            &[
                sp("height", "22px"),
                sp("text-align", "right"),
                sp("background", "#1e1e1e"),
                sp("border-width", "1px"),
            ],
            &[],
            0,
            Some("columnWidths[Int(c)]"),
        );
        // Single merged frame with injected width + height + alignment.
        assert!(
            chain.contains(".frame(width: columnWidths[Int(c)], height: 22, alignment: .trailing)"),
            "expected merged frame, got:\n{chain}"
        );
        // It appears BEFORE both background and border.
        let frame_at = chain.find(".frame(width: columnWidths").unwrap();
        let bg_at = chain.find(".background").unwrap();
        let border_at = chain.find(".border").unwrap();
        assert!(frame_at < bg_at && frame_at < border_at, "got:\n{chain}");
        // No SECOND, trailing `.frame(width:` after the border.
        assert_eq!(
            chain.matches(".frame(width:").count(),
            1,
            "expected exactly one width frame, got:\n{chain}"
        );
    }

    #[test]
    fn injected_width_overrides_part_own_width() {
        // The part sets its own `width: 80px`, but the injected width
        // wins.
        let chain = swiftui_modifier_chain(
            &[sp("width", "80px"), sp("height", "22px")],
            &[],
            0,
            Some("columnWidths[Int(c)]"),
        );
        assert_eq!(chain, "\n.frame(width: columnWidths[Int(c)], height: 22)");
        assert!(
            !chain.contains("width: 80"),
            "injected width must win:\n{chain}"
        );
    }

    // =====================================================================
    // State-block lowering tests (UI33 style-inlining v2)
    //
    // Cover the `collect_state_layers` helper, the composite-key shape of
    // `build_part_style_map`, and the nested-ternary layering in
    // `swiftui_modifier_chain`.  Mirror the React emitter's `state-when-X`
    // mechanism — see `mosaic_emit_react::pipeline` lines 895–960.
    // =====================================================================

    /// Build a `StyleDef` with a single `part` containing both `base`
    /// props and one or more named state blocks.
    fn style_with_part_and_states(
        component: &str,
        part_name: &str,
        base: Vec<StyleProp>,
        states: Vec<(&str, Vec<StyleProp>)>,
    ) -> StyleDef {
        StyleDef {
            component_name: component.to_string(),
            parts: vec![PartStyle {
                name: part_name.to_string(),
                base,
                transitions: vec![],
                states: states
                    .into_iter()
                    .map(|(name, props)| StateStyle {
                        slot: None,
                        slot_is_bool: false,
                        state: name.to_string(),
                        transitions: vec![],
                        props,
                    })
                    .collect(),
            }],
        }
    }

    /// Build a Box node with a `part_name` and a list of layout props
    /// (typically `state-when-*: <Expr/SlotRef>`).
    fn box_node_with_part_and_props(part: &str, props: Vec<LayoutProp>) -> LayoutNode {
        LayoutNode {
            tag: "Box".to_string(),
            part_name: Some(part.to_string()),
            props,
            children: Vec::new(),
        }
    }

    // ---------------------------------------------------------------------
    // T13 — `build_part_style_map` now includes `{part}:{state}` keys for
    //       each non-empty state block.
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_part_style_map_includes_composite_keys() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![sp("background", "#1e1e1e")],
            vec![
                ("selected", vec![sp("background", "#264f78")]),
                ("editing", vec![sp("background", "#1f4f3f")]),
            ],
        );
        let map = build_part_style_map(&s);
        assert!(map.contains_key("cell"), "base key missing: {map:?}");
        assert!(
            map.contains_key("cell:selected"),
            "selected composite missing: {map:?}"
        );
        assert!(
            map.contains_key("cell:editing"),
            "editing composite missing: {map:?}"
        );
        // Empty state block (`state hover { }`) is skipped — saves
        // downstream code from having to check `.is_empty()` again.
        let s2 = style_with_part_and_states("Demo", "cell", vec![], vec![("hover", vec![])]);
        let map2 = build_part_style_map(&s2);
        assert!(!map2.contains_key("cell:hover"));
    }

    // ---------------------------------------------------------------------
    // T14 — `collect_state_layers` returns layers in declaration order
    //       (so the LAST `state-when` wins as the outermost ternary).
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_collect_layers_returns_declaration_order() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![],
            vec![
                ("selected", vec![sp("background", "#264f78")]),
                ("editing", vec![sp("background", "#1f4f3f")]),
            ],
        );
        let map = build_part_style_map(&s);
        let node = box_node_with_part_and_props(
            "cell",
            vec![
                prop_expr("state-when-selected", "( isSel )"),
                prop_expr("state-when-editing", "( isEdit )"),
            ],
        );
        let layers = collect_state_layers(&node, "cell", &map);
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].cond_expr, "( isSel )");
        assert_eq!(layers[1].cond_expr, "( isEdit )");
    }

    // ---------------------------------------------------------------------
    // T15 — A node with a `state-when-selected` Expr prop and base+state
    //       `background` produces `.background((expr) ? state : base)`.
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_single_state_emits_ternary_background() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![sp("background", "#1e1e1e")],
            vec![("selected", vec![sp("background", "#264f78")])],
        );
        let map = build_part_style_map(&s);
        let node = box_node_with_part_and_props(
            "cell",
            vec![prop_expr(
                "state-when-selected",
                "( r == selectedRow && c == selectedCol )",
            )],
        );
        let base_props = map
            .get("cell")
            .map(|style| style.props.as_slice())
            .unwrap_or(&[]);
        let layers = collect_state_layers(&node, "cell", &map);
        let chain = swiftui_modifier_chain(base_props, &layers, 0, None);
        // Modifier wraps the bucket value in `(...)`; the bucket value
        // is itself a parenthesised ternary `((cond) ? v : base)` where
        // `cond` is the moslayout-parser-supplied Expr text (already
        // wrapped in its own `( ... )`).  Final shape:
        // `.background(((( r == ... )) ? v : base))`.
        assert!(
            chain.contains(".background(((( r == selectedRow && c == selectedCol )) ? Color(red: 0.149, green: 0.31, blue: 0.471) : Color(red: 0.118, green: 0.118, blue: 0.118)))"),
            "chain = {chain}"
        );
    }

    // ---------------------------------------------------------------------
    // T16 — A state that overrides a property with NO base value uses
    //       `Color.clear` (background) in the "no value" branch.
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_no_base_falls_back_to_color_clear() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![],
            vec![("selected", vec![sp("background", "#264f78")])],
        );
        let map = build_part_style_map(&s);
        let node = box_node_with_part_and_props(
            "cell",
            vec![prop_expr("state-when-selected", "( isSel )")],
        );
        let layers = collect_state_layers(&node, "cell", &map);
        let chain = swiftui_modifier_chain(&[], &layers, 0, None);
        assert!(
            chain.contains(".background(((( isSel )) ? Color(red: 0.149, green: 0.31, blue: 0.471) : Color.clear))"),
            "chain = {chain}"
        );
    }

    // ---------------------------------------------------------------------
    // T17 — Two states layered: the LATER `state-when-X` becomes the
    //       OUTERMOST condition.
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_two_states_last_is_outermost_ternary() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![sp("background", "#1e1e1e")],
            vec![
                ("selected", vec![sp("background", "#264f78")]),
                ("editing", vec![sp("background", "#1f4f3f")]),
            ],
        );
        let map = build_part_style_map(&s);
        let node = box_node_with_part_and_props(
            "cell",
            vec![
                prop_expr("state-when-selected", "( sel )"),
                prop_expr("state-when-editing", "( edit )"),
            ],
        );
        let base_props = map
            .get("cell")
            .map(|style| style.props.as_slice())
            .unwrap_or(&[]);
        let layers = collect_state_layers(&node, "cell", &map);
        let chain = swiftui_modifier_chain(base_props, &layers, 0, None);
        // editing wraps selected; selected wraps base.  The modifier
        // adds one outer `(...)` and each layer_value wraps in
        // `((cond) ? v : inner)`.
        let inner_sel = "((( sel )) ? Color(red: 0.149, green: 0.31, blue: 0.471) : Color(red: 0.118, green: 0.118, blue: 0.118))";
        let expected = format!(
            ".background(((( edit )) ? Color(red: 0.122, green: 0.31, blue: 0.247) : {inner_sel}))"
        );
        assert!(chain.contains(&expected), "chain = {chain}");
        // And `edit` (the later one) is the OUTER condition — it appears
        // before `sel` in the modifier text.
        let edit_pos = chain.find("( edit )").expect("edit cond present");
        let sel_pos = chain.find("( sel )").expect("sel cond present");
        assert!(
            edit_pos < sel_pos,
            "expected edit outside sel, chain = {chain}"
        );
    }

    // ---------------------------------------------------------------------
    // T18 — A SlotRef state-when cond resolves to a camelCased identifier.
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_slot_ref_cond_resolves_to_camel_case() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![],
            vec![("selected", vec![sp("background", "#264f78")])],
        );
        let map = build_part_style_map(&s);
        let node = box_node_with_part_and_props(
            "cell",
            vec![prop_slot_ref("state-when-selected", "is-selected")],
        );
        let layers = collect_state_layers(&node, "cell", &map);
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].cond_expr, "isSelected");
    }

    // ---------------------------------------------------------------------
    // T19 — An Expr state-when cond passes through verbatim.
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_expr_cond_passes_through_verbatim() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![],
            vec![("selected", vec![sp("background", "#264f78")])],
        );
        let map = build_part_style_map(&s);
        let node = box_node_with_part_and_props(
            "cell",
            vec![prop_expr(
                "state-when-selected",
                "( r == selectedRow && c == selectedCol )",
            )],
        );
        let layers = collect_state_layers(&node, "cell", &map);
        assert_eq!(layers.len(), 1);
        assert_eq!(
            layers[0].cond_expr,
            "( r == selectedRow && c == selectedCol )"
        );
    }

    // ---------------------------------------------------------------------
    // T20 — A state that overrides `color` but NOT `background` leaves
    //       `.background` at the base value (no ternary).
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_partial_override_leaves_other_props_alone() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![sp("background", "#1e1e1e"), sp("color", "#cccccc")],
            vec![("selected", vec![sp("color", "#ffffff")])],
        );
        let map = build_part_style_map(&s);
        let node =
            box_node_with_part_and_props("cell", vec![prop_expr("state-when-selected", "( sel )")]);
        let base_props = map
            .get("cell")
            .map(|style| style.props.as_slice())
            .unwrap_or(&[]);
        let layers = collect_state_layers(&node, "cell", &map);
        let chain = swiftui_modifier_chain(base_props, &layers, 0, None);
        // .background stays at the base value — no ternary.
        assert!(
            chain.contains(".background(Color(red: 0.118, green: 0.118, blue: 0.118))"),
            "background should NOT be a ternary, chain = {chain}"
        );
        assert!(
            !chain.contains(".background((( sel ))"),
            "background should NOT layer, chain = {chain}"
        );
        // .foregroundColor IS a ternary (4 opening parens: modifier
        // wrap + layer_value wrap + cond_expr's own parens).
        assert!(
            chain.contains(".foregroundColor(((( sel )) ? Color(red: 1, green: 1, blue: 1) : Color(red: 0.8, green: 0.8, blue: 0.8)))"),
            "chain = {chain}"
        );
    }

    // ---------------------------------------------------------------------
    // T21 — A state block whose props are all unrecognised (e.g. only
    //       `outline`) produces no extra modifiers and no extra parens.
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_with_only_unrecognised_props_emits_no_extra_modifier() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![sp("padding", "4px")],
            vec![("selected", vec![sp("outline", "1px solid #007acc")])],
        );
        let map = build_part_style_map(&s);
        let node =
            box_node_with_part_and_props("cell", vec![prop_expr("state-when-selected", "( sel )")]);
        let base_props = map
            .get("cell")
            .map(|style| style.props.as_slice())
            .unwrap_or(&[]);
        let layers = collect_state_layers(&node, "cell", &map);
        let chain = swiftui_modifier_chain(base_props, &layers, 0, None);
        // Only `.padding(4)` — no ternary, no `( sel )`, no extra parens.
        assert_eq!(chain, "\n.padding(4)", "chain = {chain}");
    }

    // ---------------------------------------------------------------------
    // T22 — `state-when-X` without a matching `state X { }` block in the
    //       `.msl` is silently ignored (matches React posture).
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_state_when_without_matching_state_block_is_ignored() {
        let s = style_with_part_and_states(
            "Demo",
            "cell",
            vec![sp("background", "#1e1e1e")],
            // No "selected" state block at all.
            vec![],
        );
        let map = build_part_style_map(&s);
        let node =
            box_node_with_part_and_props("cell", vec![prop_expr("state-when-selected", "( sel )")]);
        let layers = collect_state_layers(&node, "cell", &map);
        assert!(layers.is_empty());
        let base_props = map
            .get("cell")
            .map(|style| style.props.as_slice())
            .unwrap_or(&[]);
        let chain = swiftui_modifier_chain(base_props, &layers, 0, None);
        // No ternary, just the base background.
        assert!(
            chain.contains(".background(Color(red: 0.118, green: 0.118, blue: 0.118))"),
            "chain = {chain}"
        );
        assert!(!chain.contains("( sel )"), "chain = {chain}");
    }

    // ---------------------------------------------------------------------
    // T23 — End-to-end: a small Box+cell triple with selected+editing
    //       state-when props produces the full conditional modifier chain
    //       through `from_pipeline`.
    // ---------------------------------------------------------------------

    #[test]
    fn state_block_end_to_end_from_pipeline_emits_layered_modifiers() {
        let m = component("Cell", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Cell".to_string(),
            root: box_node_with_part_and_props(
                "cell",
                vec![
                    prop_expr(
                        "state-when-selected",
                        "( r == selectedRow && c == selectedCol )",
                    ),
                    prop_expr("state-when-editing", "( r == editRow && c == editCol )"),
                ],
            ),
        };
        let s = style_with_part_and_states(
            "Cell",
            "cell",
            vec![
                sp("padding", "4px"),
                sp("background", "#1e1e1e"),
                sp("color", "#cccccc"),
            ],
            vec![
                (
                    "selected",
                    vec![sp("background", "#264f78"), sp("color", "#ffffff")],
                ),
                ("editing", vec![sp("background", "#1f4f3f")]),
            ],
        );
        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        // Padding (no state override) stays a plain modifier.
        assert!(out.contains(".padding(4)"), "out = {out}");
        // Background carries both layers; editing wraps selected.
        assert!(
            out.contains(
                "(( r == editRow && c == editCol )) ? Color(red: 0.122, green: 0.31, blue: 0.247)"
            ),
            "out = {out}"
        );
        assert!(
            out.contains(
                "(( r == selectedRow && c == selectedCol )) ? Color(red: 0.149, green: 0.31, blue: 0.471)"
            ),
            "out = {out}"
        );
        // Foreground only has the selected layer (editing didn't touch it).
        assert!(
            out.contains(
                ".foregroundColor(((( r == selectedRow && c == selectedCol )) ? Color(red: 1, green: 1, blue: 1) : Color(red: 0.8, green: 0.8, blue: 0.8)))"
            ),
            "out = {out}"
        );
    }

    #[test]
    fn ui49_slot_states_follow_model_order_and_reach_host_button() {
        let m = component(
            "VariantButton",
            vec![
                slot(
                    "variant",
                    SlotType::OneOf(vec!["primary".to_string(), "danger".to_string()]),
                    true,
                ),
                slot(
                    "size",
                    SlotType::OneOf(vec!["regular".to_string(), "compact".to_string()]),
                    true,
                ),
                slot("selected", SlotType::Bool, true),
            ],
            vec![],
        );
        let button = LayoutNode {
            tag: "HostButton".to_string(),
            part_name: Some("button".to_string()),
            props: vec![
                prop_string("label", "Delete"),
                prop_expr("state-when-selected", "( selected )"),
            ],
            children: vec![],
        };
        let l = layout_with(
            "VariantButton",
            LayoutNode {
                tag: "Column".to_string(),
                part_name: Some("shell".to_string()),
                props: vec![],
                children: vec![button.clone()],
            },
        );
        let s = StyleDef {
            component_name: "VariantButton".to_string(),
            parts: vec![
                PartStyle {
                    name: "shell".to_string(),
                    base: vec![sp("background", "#222222")],
                    transitions: vec![],
                    states: vec![StateStyle {
                        slot: Some("variant".to_string()),
                        slot_is_bool: false,
                        state: "danger".to_string(),
                        transitions: vec![],
                        props: vec![sp("background", "#333333")],
                    }],
                },
                PartStyle {
                    name: "button".to_string(),
                    base: vec![sp("background", "#111111")],
                    transitions: vec![],
                    // Reverse authored enum-state order deliberately. UI49
                    // ordering comes from the model slots: variant, then size.
                    states: vec![
                        StateStyle {
                            slot: Some("size".to_string()),
                            slot_is_bool: false,
                            state: "compact".to_string(),
                            transitions: vec![],
                            props: vec![sp("background", "#ffaa00")],
                        },
                        StateStyle {
                            slot: Some("variant".to_string()),
                            slot_is_bool: false,
                            state: "danger".to_string(),
                            transitions: vec![],
                            props: vec![sp("background", "#dc3545")],
                        },
                        StateStyle {
                            slot: None,
                            slot_is_bool: false,
                            state: "selected".to_string(),
                            transitions: vec![],
                            props: vec![sp("background", "#ffffff")],
                        },
                    ],
                },
            ],
        };

        let mut map = build_part_style_map(&s);
        populate_slot_state_styles(&mut map, &s, &m.slots);
        let layers = collect_state_layers_for_emission(
            &button,
            "button",
            &map,
            false,
            false,
            false,
        );
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0].cond_expr, "(variant == \"danger\")");
        assert_eq!(layers[1].cond_expr, "(size == \"compact\")");
        assert_eq!(layers[2].cond_expr, "( selected )");

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(out.contains("let variant: String"), "variant missing:\n{out}");
        assert!(out.contains("let size: String"), "size missing:\n{out}");
        assert!(
            out.contains(".accessibilityIdentifier(\"button\")"),
            "specialized HostButton lost its part marker:\n{out}"
        );
        assert!(
            out.contains("(variant == \"danger\")")
                && out.contains("(size == \"compact\")")
                && out.contains("(( selected ))"),
            "slot or structural style condition missing:\n{out}"
        );
        assert!(
            out.contains("Color(red: 0.2, green: 0.2, blue: 0.2)"),
            "generic container did not receive its slot-owned state:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // T24 — MSL transition durations and easing curves lower to native
    //       SwiftUI Animation constructors.
    // ---------------------------------------------------------------------

    #[test]
    fn transition_values_lower_to_swiftui_animations() {
        assert_eq!(swiftui_duration_seconds("80ms").as_deref(), Some("0.08"));
        assert_eq!(swiftui_duration_seconds("1s").as_deref(), Some("1.0"));
        assert_eq!(
            swiftui_animation(&transition("opacity", "150ms", "ease-out")).as_deref(),
            Some("Animation.easeOut(duration: 0.15)")
        );
        assert_eq!(
            swiftui_animation(&transition(
                "opacity",
                "300ms",
                "cubic-bezier(0.34, 1.56, 0.64, 1)"
            ))
            .as_deref(),
            Some("Animation.timingCurve(0.34, 1.56, 0.64, 1, duration: 0.3)")
        );
        assert!(swiftui_duration_seconds("fast").is_none());
    }

    // ---------------------------------------------------------------------
    // T25 — A part-level transition watches the final lowered property
    //       expression, so unrelated state changes do not start it.
    // ---------------------------------------------------------------------

    #[test]
    fn base_transition_emits_property_scoped_animation() {
        let s = StyleDef {
            component_name: "Demo".to_string(),
            parts: vec![PartStyle {
                name: "cell".to_string(),
                base: vec![sp("background", "#1e1e1e")],
                transitions: vec![transition("background", "80ms", "ease-out")],
                states: vec![StateStyle {
                    slot: None,
                    slot_is_bool: false,
                    state: "selected".to_string(),
                    props: vec![sp("background", "#264f78")],
                    transitions: vec![],
                }],
            }],
        };
        let map = build_part_style_map(&s);
        let node =
            box_node_with_part_and_props("cell", vec![prop_expr("state-when-selected", "( sel )")]);
        let base = map.get("cell").expect("base style");
        let layers = collect_state_layers(&node, "cell", &map);
        let chain = swiftui_modifier_chain_with_transitions(
            &base.props,
            &base.transitions,
            &layers,
            0,
            None,
        );
        let property_value = "((( sel )) ? Color(red: 0.149, green: 0.31, blue: 0.471) : Color(red: 0.118, green: 0.118, blue: 0.118))";
        assert!(
            chain.contains(&format!(
                ".animation(Animation.easeOut(duration: 0.08), value: {property_value})"
            )),
            "chain = {chain}"
        );
    }

    // ---------------------------------------------------------------------
    // T26 — State-local transitions replace the base curve while entering
    //       that state; leaving falls back to the part-level curve.
    // ---------------------------------------------------------------------

    #[test]
    fn state_local_transition_overrides_only_while_entering_state() {
        let s = StyleDef {
            component_name: "Demo".to_string(),
            parts: vec![PartStyle {
                name: "root".to_string(),
                base: vec![sp("opacity", "1")],
                transitions: vec![transition("opacity", "150ms", "ease-out")],
                states: vec![StateStyle {
                    slot: None,
                    slot_is_bool: false,
                    state: "disabled".to_string(),
                    props: vec![sp("opacity", "0.4")],
                    transitions: vec![transition("opacity", "300ms", "linear")],
                }],
            }],
        };
        let map = build_part_style_map(&s);
        let node = box_node_with_part_and_props(
            "root",
            vec![prop_expr("state-when-disabled", "( disabled )")],
        );
        let base = map.get("root").expect("base style");
        let layers = collect_state_layers(&node, "root", &map);
        let chain = swiftui_modifier_chain_with_transitions(
            &base.props,
            &base.transitions,
            &layers,
            0,
            None,
        );
        assert!(
            chain.contains(".opacity(((( disabled )) ? 0.4 : 1))"),
            "chain = {chain}"
        );
        assert!(
            chain.contains(
                ".animation(((( disabled )) ? Animation.linear(duration: 0.3) : Animation.easeOut(duration: 0.15)), value: ((( disabled )) ? 0.4 : 1))"
            ),
            "chain = {chain}"
        );
    }

    // ---------------------------------------------------------------------
    // T27 — A transition-only state remains addressable and disables
    //       animation on exit when no base transition exists.
    // ---------------------------------------------------------------------

    #[test]
    fn transition_only_state_is_collected_with_nil_exit_animation() {
        let s = StyleDef {
            component_name: "Demo".to_string(),
            parts: vec![PartStyle {
                name: "root".to_string(),
                base: vec![sp("opacity", "1")],
                transitions: vec![],
                states: vec![StateStyle {
                    slot: None,
                    slot_is_bool: false,
                    state: "disabled".to_string(),
                    props: vec![sp("opacity", "0.4")],
                    transitions: vec![transition("opacity", "300ms", "ease-in")],
                }],
            }],
        };
        let map = build_part_style_map(&s);
        let node = box_node_with_part_and_props(
            "root",
            vec![prop_expr("state-when-disabled", "( disabled )")],
        );
        let base = map.get("root").expect("base style");
        let layers = collect_state_layers(&node, "root", &map);
        assert_eq!(layers.len(), 1);
        let chain = swiftui_modifier_chain_with_transitions(
            &base.props,
            &base.transitions,
            &layers,
            0,
            None,
        );
        assert!(
            chain.contains(
                ".animation(((( disabled )) ? Animation.easeIn(duration: 0.3) : nil), value: ((( disabled )) ? 0.4 : 1))"
            ),
            "chain = {chain}"
        );
    }

    // ---------------------------------------------------------------------
    // T28 — End-to-end pipeline output consumes transitions from StyleDef.
    // ---------------------------------------------------------------------

    #[test]
    fn transition_end_to_end_from_pipeline_emits_swiftui_animation() {
        let m = component("Fade", vec![], vec![]);
        let l = LayoutDef {
            component_name: "Fade".to_string(),
            root: box_node_with_part_and_props(
                "root",
                vec![prop_expr("state-when-disabled", "( disabled )")],
            ),
        };
        let s = StyleDef {
            component_name: "Fade".to_string(),
            parts: vec![PartStyle {
                name: "root".to_string(),
                base: vec![sp("opacity", "1")],
                transitions: vec![transition("opacity", "150ms", "ease-out")],
                states: vec![StateStyle {
                    slot: None,
                    slot_is_bool: false,
                    state: "disabled".to_string(),
                    props: vec![sp("opacity", "0.4")],
                    transitions: vec![],
                }],
            }],
        };
        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            out.contains(
                ".animation(Animation.easeOut(duration: 0.15), value: ((( disabled )) ? 0.4 : 1))"
            ),
            "out = {out}"
        );
    }

    // ---------------------------------------------------------------------
    // T29 — UI15's built-in hover state is activated without requiring a
    //       redundant state-when-hover layout predicate.
    // ---------------------------------------------------------------------

    #[test]
    fn built_in_hover_state_emits_row_local_wrapper_and_animation() {
        let m = component("HoverCard", vec![], vec![]);
        let l = LayoutDef {
            component_name: "HoverCard".to_string(),
            root: box_node_with_part_and_props("card", vec![]),
        };
        let s = StyleDef {
            component_name: "HoverCard".to_string(),
            parts: vec![PartStyle {
                name: "card".to_string(),
                base: vec![sp("background", "#ffffff")],
                transitions: vec![transition("background", "80ms", "ease-out")],
                states: vec![StateStyle {
                    slot: None,
                    slot_is_bool: false,
                    state: "hover".to_string(),
                    props: vec![sp("background", "#e8f0ff")],
                    transitions: vec![],
                }],
            }],
        };

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            out.contains("private struct _MosaicHoverState: View"),
            "out = {out}"
        );
        assert!(
            out.contains("let _mosaicHoverContent: (Bool) -> AnyView = { __mosaicHoverActive in")
                && out.contains("_MosaicHoverState(content: _mosaicHoverContent)"),
            "out = {out}"
        );
        assert!(
            out.contains(
                "_mosaicBackground(_mosaicStyled0, ((__mosaicHoverActive) ? Color(red: 0.91, green: 0.941, blue: 1) : Color(red: 1, green: 1, blue: 1)))"
            ),
            "out = {out}"
        );
        assert!(
            out.contains(
                ".animation(Animation.easeOut(duration: 0.08), value: ((__mosaicHoverActive) ? Color(red: 0.91, green: 0.941, blue: 1) : Color(red: 1, green: 1, blue: 1)))"
            ),
            "out = {out}"
        );
    }

    #[test]
    fn built_in_hover_state_is_local_to_each_for_iteration() {
        let m = component(
            "HoverRows",
            vec![slot(
                "rows",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![],
        );
        let mut row = box_node_with_part_and_props("row", vec![]);
        row.children.push(node_with_props(
            "Text",
            vec![prop_keyword("value", "row")],
            vec![],
        ));
        let l = LayoutDef {
            component_name: "HoverRows".to_string(),
            root: node_with_props(
                "For",
                vec![prop_slot_ref("each", "rows"), prop_keyword("as", "row")],
                vec![row],
            ),
        };
        let s = style_with_part_and_states(
            "HoverRows",
            "row",
            vec![sp("opacity", "0.8")],
            vec![("hover", vec![sp("opacity", "1")])],
        );

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        let for_pos = out
            .find("ForEach(rows, id: \\.self) { row in")
            .expect("ForEach");
        let hover_pos = out[for_pos..]
            .find("let _mosaicHoverContent: (Bool) -> AnyView = { __mosaicHoverActive in")
            .expect("row-local hover wrapper");
        assert!(hover_pos > 0, "out = {out}");
        assert!(
            out[for_pos..]
                .contains("_mosaicOpacity(_mosaicStyled0, ((__mosaicHoverActive) ? 1 : 0.8))"),
            "out = {out}"
        );
    }

    #[test]
    fn explicit_hover_predicate_remains_author_controlled() {
        let m = component("ManualHover", vec![], vec![]);
        let l = LayoutDef {
            component_name: "ManualHover".to_string(),
            root: box_node_with_part_and_props(
                "root",
                vec![prop_expr("state-when-hover", "( forceHover )")],
            ),
        };
        let s = style_with_part_and_states(
            "ManualHover",
            "root",
            vec![sp("opacity", "0.8")],
            vec![("hover", vec![sp("opacity", "1")])],
        );

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            !out.contains("_MosaicHoverState"),
            "explicit predicate should not install native hover tracking:\n{out}"
        );
        assert!(
            out.contains(".opacity(((( forceHover )) ? 1 : 0.8))"),
            "out = {out}"
        );
    }

    // ---------------------------------------------------------------------
    // T30 — UI15's built-in pressed state is activated by row-local native
    //       SwiftUI gesture state for pressable host controls.
    // ---------------------------------------------------------------------

    #[test]
    fn built_in_pressed_state_emits_native_press_wrapper_and_animation() {
        let m = component("PressedButton", vec![], vec![]);
        let l = LayoutDef {
            component_name: "PressedButton".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: Some("button".to_string()),
                props: vec![prop_string("label", "Save")],
                children: vec![],
            },
        };
        let s = StyleDef {
            component_name: "PressedButton".to_string(),
            parts: vec![PartStyle {
                name: "button".to_string(),
                base: vec![sp("opacity", "1")],
                transitions: vec![transition("opacity", "80ms", "ease-out")],
                states: vec![StateStyle {
                    slot: None,
                    slot_is_bool: false,
                    state: "pressed".to_string(),
                    props: vec![sp("opacity", "0.7")],
                    transitions: vec![],
                }],
            }],
        };

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            out.contains("private struct _MosaicPressState: View"),
            "out = {out}"
        );
        assert!(
            out.contains("@GestureState private var isPressed = false"),
            "out = {out}"
        );
        assert!(
            out.contains("let _mosaicPressContent: (Bool) -> AnyView = { __mosaicPressActive in")
                && out.contains("_MosaicPressState(content: _mosaicPressContent)"),
            "out = {out}"
        );
        assert!(
            out.contains("DragGesture(minimumDistance: 0)"),
            "out = {out}"
        );
        assert!(
            out.contains("_mosaicOpacity(_mosaicStyled0, ((__mosaicPressActive) ? 0.7 : 1))"),
            "out = {out}"
        );
    }

    #[test]
    fn explicit_pressed_predicate_remains_author_controlled() {
        let m = component("ManualPress", vec![], vec![]);
        let l = LayoutDef {
            component_name: "ManualPress".to_string(),
            root: LayoutNode {
                tag: "HostButton".to_string(),
                part_name: Some("button".to_string()),
                props: vec![
                    prop_string("label", "Save"),
                    prop_expr("state-when-pressed", "( forcePress )"),
                ],
                children: vec![],
            },
        };
        let s = style_with_part_and_states(
            "ManualPress",
            "button",
            vec![sp("opacity", "1")],
            vec![("pressed", vec![sp("opacity", "0.7")])],
        );

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            !out.contains("_MosaicPressState"),
            "explicit predicate should not install native press tracking:\n{out}"
        );
        assert!(out.contains("forcePress"), "out = {out}");
    }

    #[test]
    fn non_pressable_layout_node_does_not_install_press_tracking() {
        let m = component("DecorativePress", vec![], vec![]);
        let l = LayoutDef {
            component_name: "DecorativePress".to_string(),
            root: box_node_with_part_and_props("panel", vec![]),
        };
        let s = style_with_part_and_states(
            "DecorativePress",
            "panel",
            vec![sp("opacity", "1")],
            vec![("pressed", vec![sp("opacity", "0.7")])],
        );

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            !out.contains("_MosaicPressState"),
            "non-pressable layout nodes must not gain native press tracking:\n{out}"
        );
    }

    // ---------------------------------------------------------------------
    // T31 — UI15's built-in focused state is activated by native SwiftUI
    //       focus for focus-capable host controls.
    // ---------------------------------------------------------------------

    #[test]
    fn built_in_focused_state_emits_native_focus_wrapper_and_animation() {
        let m = component("FocusField", vec![], vec![]);
        let l = LayoutDef {
            component_name: "FocusField".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: Some("field".to_string()),
                props: vec![prop_string("placeholder", "Search")],
                children: vec![],
            },
        };
        let s = StyleDef {
            component_name: "FocusField".to_string(),
            parts: vec![PartStyle {
                name: "field".to_string(),
                base: vec![sp("border-width", "1"), sp("border-color", "#d0d0d0")],
                transitions: vec![transition("border-color", "80ms", "ease-out")],
                states: vec![StateStyle {
                    slot: None,
                    slot_is_bool: false,
                    state: "focused".to_string(),
                    props: vec![sp("border-color", "#e0942a")],
                    transitions: vec![],
                }],
            }],
        };

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            out.contains("private struct _MosaicFocusState: View"),
            "out = {out}"
        );
        assert!(
            out.contains("@FocusState private var isFocused: Bool"),
            "out = {out}"
        );
        assert!(
            out.contains("let _mosaicFocusContent: (Bool) -> AnyView = { __mosaicFocusActive in")
                && out.contains("_MosaicFocusState(content: _mosaicFocusContent)"),
            "out = {out}"
        );
        assert!(out.contains(".focused($isFocused)"), "out = {out}");
        assert!(
            out.contains("__mosaicFocusActive")
                && out.contains("Animation.easeOut(duration: 0.08)"),
            "out = {out}"
        );
    }

    #[test]
    fn built_in_focused_state_is_local_to_each_for_iteration() {
        let m = component(
            "FocusRows",
            vec![slot(
                "rows",
                SlotType::List(Box::new(ListInnerType::Text)),
                true,
            )],
            vec![],
        );
        let field = LayoutNode {
            tag: "HostInput".to_string(),
            part_name: Some("field".to_string()),
            props: vec![
                prop_expr("value", "( row )"),
                prop_string("placeholder", "Edit"),
            ],
            children: vec![],
        };
        let l = LayoutDef {
            component_name: "FocusRows".to_string(),
            root: node_with_props(
                "For",
                vec![prop_slot_ref("each", "rows"), prop_keyword("as", "row")],
                vec![field],
            ),
        };
        let s = style_with_part_and_states(
            "FocusRows",
            "field",
            vec![sp("border-color", "#d0d0d0")],
            vec![("focused", vec![sp("border-color", "#e0942a")])],
        );

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        let for_pos = out
            .find("ForEach(rows, id: \\.self) { row in")
            .expect("ForEach");
        let focus_pos = out[for_pos..]
            .find("let _mosaicFocusContent: (Bool) -> AnyView = { __mosaicFocusActive in")
            .expect("row-local focus wrapper");
        assert!(focus_pos > 0, "out = {out}");
        assert!(out[for_pos..].contains("TextField(\"Edit\""), "out = {out}");
    }

    #[test]
    fn explicit_focused_predicate_remains_author_controlled() {
        let m = component("ManualFocus", vec![], vec![]);
        let l = LayoutDef {
            component_name: "ManualFocus".to_string(),
            root: LayoutNode {
                tag: "HostInput".to_string(),
                part_name: Some("field".to_string()),
                props: vec![
                    prop_string("placeholder", "Search"),
                    prop_expr("state-when-focused", "( forceFocus )"),
                ],
                children: vec![],
            },
        };
        let s = style_with_part_and_states(
            "ManualFocus",
            "field",
            vec![sp("border-width", "1"), sp("border-color", "#d0d0d0")],
            vec![("focused", vec![sp("border-color", "#e0942a")])],
        );

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            !out.contains("_MosaicFocusState"),
            "explicit predicate should not install native focus tracking:\n{out}"
        );
        assert!(out.contains("forceFocus"), "out = {out}");
    }

    #[test]
    fn non_focusable_layout_node_does_not_install_focus_tracking() {
        let m = component("DecorativeFocus", vec![], vec![]);
        let l = LayoutDef {
            component_name: "DecorativeFocus".to_string(),
            root: box_node_with_part_and_props("panel", vec![]),
        };
        let s = style_with_part_and_states(
            "DecorativeFocus",
            "panel",
            vec![sp("border-color", "#d0d0d0")],
            vec![("focused", vec![sp("border-color", "#e0942a")])],
        );

        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;
        assert!(
            !out.contains("_MosaicFocusState"),
            "non-focusable layout nodes must not gain native focus:\n{out}"
        );
    }

    // =====================================================================
    // HostTable column-widths threading tests
    //
    // These tests pin down the contract of [`TableContext`] +
    // [`extract_table_context`] + the cell-position width threading in
    // [`emit_for_swift`]:
    //
    //   1. HostTable without a HostTableColGroup → no width threading,
    //      cells stay text-sized (but rows still use spacing: 0).
    //   2. HostTableColGroup with the canonical `For (each: slot:
    //      column-widths) { Col }` shape → context captured, body Fors
    //      with `index:` get `.frame(width: columnWidths[Int(<idx>)])`.
    //   3. Body For with NO index binding → no width modifier (the
    //      index is what indexes into the slot).
    //   4. Header For inside HostTableHead → cells get the width
    //      modifier too (header's `ch` is the column index).
    //   5. End-to-end smoke against the Grid.mll shape → both
    //      `HStack(spacing: 0)` AND `.frame(width: columnWidths[...])`
    //      appear in the output.
    //   6. HStack outside HostTable (i.e. a `Row` container) still uses
    //      default spacing (regression guard).
    //   7. Variable spacing inside non-table Rows is unaffected by the
    //      threading change (regression guard).
    //   8. A HostTableColGroup with a non-canonical For body (no `Col`)
    //      falls back to no threading.
    // =====================================================================

    /// Helper: build a `HostTableColGroup { For (each: slot: <widths>,
    /// as: w, index: cw) { Col [col] (width: (w)) } }` block matching
    /// the `mosaic-pkg-grid::Grid.mll` shape.
    fn col_group_widths(slot: &str) -> LayoutNode {
        let col_node = LayoutNode {
            tag: "Col".to_string(),
            part_name: Some("col".to_string()),
            props: vec![prop_expr("width", "w")],
            children: Vec::new(),
        };
        let for_node = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", slot),
                prop_keyword("as", "w"),
                prop_keyword("index", "cw"),
            ],
            vec![col_node],
        );
        container_node("HostTableColGroup", vec![for_node])
    }

    /// Helper: build a HostTableBody whose only child is a For over a
    /// slot, with the given index binding name.  Each iteration emits a
    /// `Row [data-row]` whose only child is a For over the row binding
    /// — i.e. the canonical Grid.mll shape but with a configurable
    /// inner-index name and a configurable body leaf (so we can drop
    /// out the inner For to exercise the no-index path).
    fn body_for_rows_then_inner_for(outer_index: &str, inner_index: Option<&str>) -> LayoutNode {
        let leaf = leaf("Text", vec![prop_slot_ref("content", "v")]);
        let inner_for_props = match inner_index {
            Some(idx) => vec![
                LayoutProp {
                    name: "each".to_string(),
                    value: LayoutPropValue::Keyword("row".to_string()),
                },
                prop_keyword("as", "v"),
                prop_keyword("index", idx),
            ],
            None => vec![
                LayoutProp {
                    name: "each".to_string(),
                    value: LayoutPropValue::Keyword("row".to_string()),
                },
                prop_keyword("as", "v"),
            ],
        };
        let inner_for = node_with_props("For", inner_for_props, vec![leaf]);
        let row = LayoutNode {
            tag: "Row".to_string(),
            part_name: Some("data-row".to_string()),
            props: Vec::new(),
            children: vec![inner_for],
        };
        let outer_for = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "viewport-rows"),
                prop_keyword("as", "row"),
                prop_keyword("index", outer_index),
            ],
            vec![row],
        );
        container_node("HostTableBody", vec![outer_for])
    }

    // -----------------------------------------------------------------
    // Test W1 — HostTable WITHOUT a HostTableColGroup: no column-width
    // threading, but rows still use `HStack(spacing: 0)`.
    //
    // The fall-back path: cells render at their natural text-content
    // width and the visible diff vs pre-PR is only the row spacing.
    // -----------------------------------------------------------------

    #[test]
    fn host_table_without_col_group_does_not_thread_widths() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![table_section("HostTableBody", vec![vec!["a", "b"]])],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        // spacing: 0 still applies (HostTable always uses it).
        assert!(
            out.contains("HStack(spacing: 0) {"),
            "expected spacing: 0 even without ColGroup, got:\n{out}"
        );
        // No `.frame(width:` modifier anywhere — there's no slot to
        // address.
        assert!(
            !out.contains(".frame(width:"),
            "expected NO width threading without ColGroup, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test W2 — HostTableColGroup with the canonical For-Col shape is
    // detected by [`extract_table_context`] and the slot name flows
    // into a body cell's `.frame(width: columnWidths[Int(c)])`.
    // -----------------------------------------------------------------

    #[test]
    fn host_table_col_group_canonical_shape_threads_widths_into_body_cells() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![
                        col_group_widths("column-widths"),
                        body_for_rows_then_inner_for("r", Some("c")),
                    ],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        // The inner For (`index: c`) injects the column width INTO the
        // cell's frame.  The cell body here is a bare `Text` (no part
        // style), so the standalone-frame fallback fires and emits
        // `.frame(width: columnWidths[Int(c)], alignment: .center)`.  We
        // match the width prefix (not the closing paren) so the
        // alignment argument doesn't break the assertion.
        assert!(
            out.contains(".frame(width: columnWidths[Int(c)]"),
            "expected width threading on body inner For, got:\n{out}"
        );
        // The OUTER For (`index: r`, iterates rows) must NOT get a
        // width modifier — `r` is a row index, not a column index.
        // Only the inner-For (cell-position) variant of `.frame(width:
        // ...)` may appear.
        assert!(
            !out.contains(".frame(width: columnWidths[Int(r)])"),
            "expected NO width threading on outer row For, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test W3 — Body For WITHOUT an `index:` binding falls through to
    // no-width threading.  The slot indexer needs an index expression;
    // an as-only For has no column index to feed it.
    // -----------------------------------------------------------------

    #[test]
    fn body_for_without_index_skips_width_threading() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![
                        col_group_widths("column-widths"),
                        // Inner For has no `index:` binding.
                        body_for_rows_then_inner_for("r", None),
                    ],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        // ColGroup is present and the slot was extracted, but the body
        // For lacks `index:` so no width modifier fires.
        assert!(
            !out.contains(".frame(width: columnWidths"),
            "expected NO width threading when For lacks `index:`, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test W4 — Header For inside HostTableHead also gets width
    // threading.  The header's `ch` binding IS a column index
    // (mosaic-pkg-grid::Grid.mll convention), so column-widths[Int(ch)]
    // is the right address.
    // -----------------------------------------------------------------

    #[test]
    fn header_for_with_index_threads_width_into_header_cells() {
        let header_for = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "column-headers"),
                prop_keyword("as", "h"),
                prop_keyword("index", "ch"),
            ],
            vec![leaf("Text", vec![prop_slot_ref("content", "h")])],
        );
        let header_row = LayoutNode {
            tag: "Row".to_string(),
            part_name: Some("header-row".to_string()),
            props: Vec::new(),
            children: vec![header_for],
        };
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![
                        col_group_widths("column-widths"),
                        container_node("HostTableHead", vec![header_row]),
                    ],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        assert!(
            out.contains(".frame(width: columnWidths[Int(ch)]"),
            "expected width threading on header For, got:\n{out}"
        );
        // The header text still gets `.bold()` — width threading does
        // not interfere with the existing bolding path.
        assert!(
            out.contains(".bold()"),
            "expected header bold still applied, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test W5 — End-to-end smoke: the full Grid.mll shape (header For +
    // col-group For-Col + body For-Row-For) produces BOTH
    // `HStack(spacing: 0)` AND `.frame(width: columnWidths[Int(<idx>)])`
    // in the output.
    // -----------------------------------------------------------------

    #[test]
    fn host_table_full_grid_shape_emits_spacing_zero_and_width_threading() {
        let header_for = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "column-headers"),
                prop_keyword("as", "h"),
                prop_keyword("index", "ch"),
            ],
            vec![leaf("Text", vec![prop_slot_ref("content", "h")])],
        );
        let header_row = LayoutNode {
            tag: "Row".to_string(),
            part_name: Some("header-row".to_string()),
            props: Vec::new(),
            children: vec![header_for],
        };
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![
                        col_group_widths("column-widths"),
                        container_node("HostTableHead", vec![header_row]),
                        body_for_rows_then_inner_for("r", Some("c")),
                    ],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        // Spacing-zero on every HostTable row.
        assert!(
            out.contains("HStack(spacing: 0) {"),
            "expected spacing: 0 HStack, got:\n{out}"
        );
        // Width threading on both header and body cells (the bare-Text
        // cells take the standalone-frame fallback, so the frame also
        // carries an `alignment:` argument — match the width prefix).
        assert!(
            out.contains(".frame(width: columnWidths[Int(ch)]"),
            "expected header width threading, got:\n{out}"
        );
        assert!(
            out.contains(".frame(width: columnWidths[Int(c)]"),
            "expected body width threading, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test W6 — Regression guard: an `Row` container OUTSIDE any
    // HostTable still lowers to a plain `HStack {` with SwiftUI's
    // default 8pt spacing.  The spacing: 0 edit must NOT leak into
    // ordinary Row users (a freestanding toolbar, a Box-of-Rows, etc.).
    // -----------------------------------------------------------------

    #[test]
    fn row_outside_host_table_keeps_default_spacing() {
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "Row",
                    vec![
                        leaf("Text", vec![prop_string("content", "left")]),
                        leaf("Text", vec![prop_string("content", "right")]),
                    ],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        // A plain `HStack {` (default spacing) must appear; a
        // `HStack(spacing: 0)` opener must NOT appear (there's no
        // HostTable in scope to trigger the override).
        assert!(
            out.contains("HStack {\n"),
            "expected default-spacing HStack opener, got:\n{out}"
        );
        assert!(
            !out.contains("HStack(spacing: 0)"),
            "spacing: 0 must NOT leak into non-HostTable Rows, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test W7 — Regression guard: a `Row` nested inside a `Box` that
    // is itself NOT under any HostTable must also keep default
    // spacing.  Exercises the recursion path — the absence of
    // `table_ctx` should propagate down through container nesting.
    // -----------------------------------------------------------------

    #[test]
    fn nested_row_outside_host_table_keeps_default_spacing() {
        let inner_row =
            container_node("Row", vec![leaf("Text", vec![prop_string("content", "x")])]);
        let layout = layout_with(
            "T",
            container_node("Box", vec![container_node("Box", vec![inner_row])]),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        assert!(
            out.contains("HStack {\n"),
            "expected default-spacing HStack opener, got:\n{out}"
        );
        assert!(
            !out.contains("HStack(spacing: 0)"),
            "nested non-table Row must keep default spacing, got:\n{out}"
        );
        assert!(
            !out.contains(".frame(width:"),
            "no HostTable in scope → no width threading, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test W8 — HostTableColGroup with a malformed For body (no `Col`)
    // falls back to no width threading.  The structural match is
    // permissive (any Col counts) but we require *some* Col to be
    // present; absent that, `column_widths_slot` stays None and only
    // the spacing: 0 edit takes effect.
    // -----------------------------------------------------------------

    #[test]
    fn col_group_without_col_body_falls_back_to_no_threading() {
        // ColGroup contains a For whose body is a Text (not Col).
        // The structural match should reject this.
        let malformed_for = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "column-widths"),
                prop_keyword("as", "w"),
                prop_keyword("index", "cw"),
            ],
            vec![leaf("Text", vec![prop_string("content", "x")])],
        );
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![
                        container_node("HostTableColGroup", vec![malformed_for]),
                        body_for_rows_then_inner_for("r", Some("c")),
                    ],
                )],
            ),
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &empty_style("T"))
            .unwrap()
            .output;
        // No width threading — the ColGroup's For did not contain a Col.
        assert!(
            !out.contains(".frame(width: columnWidths"),
            "expected NO width threading with malformed ColGroup, got:\n{out}"
        );
        // Spacing: 0 still fires (HostTable is present).
        assert!(
            out.contains("HStack(spacing: 0) {"),
            "expected spacing: 0 HStack even with malformed ColGroup, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test W9 — Injected width on a cell that HAS a `cell` part with
    // height + border (the visicalc shape).  The threaded column width
    // must merge into the part's OWN frame and land BEFORE
    // `.background`/`.border`, with NO trailing standalone
    // `.frame(width:)` after the border.  This is the headline cell-fill
    // bug-fix assertion at the end-to-end (`from_pipeline`) level.
    // -----------------------------------------------------------------

    #[test]
    fn injected_width_merges_into_cell_part_frame_before_paint_e2e() {
        // Body For whose iteration body is a `Box [cell]` (a styled cell,
        // not a bare Text), inside a HostTable with a ColGroup so the
        // width thread is live.
        let cell_box = LayoutNode {
            tag: "Box".to_string(),
            part_name: Some("cell".to_string()),
            props: Vec::new(),
            children: vec![leaf("Text", vec![prop_slot_ref("content", "v")])],
        };
        let inner_for = node_with_props(
            "For",
            vec![
                LayoutProp {
                    name: "each".to_string(),
                    value: LayoutPropValue::Keyword("row".to_string()),
                },
                prop_keyword("as", "v"),
                prop_keyword("index", "c"),
            ],
            vec![cell_box],
        );
        let row = LayoutNode {
            tag: "Row".to_string(),
            part_name: Some("data-row".to_string()),
            props: Vec::new(),
            children: vec![inner_for],
        };
        let outer_for = node_with_props(
            "For",
            vec![
                prop_slot_ref("each", "viewport-rows"),
                prop_keyword("as", "row"),
                prop_keyword("index", "r"),
            ],
            vec![row],
        );
        let body = container_node("HostTableBody", vec![outer_for]);
        let layout = layout_with(
            "T",
            container_node(
                "Box",
                vec![container_node(
                    "HostTable",
                    vec![col_group_widths("column-widths"), body],
                )],
            ),
        );
        // `cell` part: padding + height + border + right-align background.
        let style = style_with_part(
            "T",
            "cell",
            vec![
                sp("padding", "2px"),
                sp("height", "22px"),
                sp("text-align", "right"),
                sp("background", "#1e1e1e"),
                sp("border-width", "1px"),
            ],
        );
        let out = from_pipeline(&component("T", vec![], vec![]), &layout, &style)
            .unwrap()
            .output;

        // A SINGLE merged frame carrying the injected width + the part's
        // own height + the base text-align alignment.
        assert!(
            out.contains(".frame(width: columnWidths[Int(c)], height: 22, alignment: .trailing)"),
            "expected merged width+height+alignment frame, got:\n{out}"
        );
        // The merged frame precedes both `.background` and `.border`.
        let frame_at = out.find(".frame(width: columnWidths[Int(c)]").unwrap();
        let bg_at = out.find(".background(").unwrap();
        let border_at = out.find(".border(").unwrap();
        assert!(
            frame_at < bg_at && frame_at < border_at,
            "frame must precede background+border, got:\n{out}"
        );
        // Exactly ONE injected-width frame — no trailing
        // `.frame(width: columnWidths...)` after the border (the old,
        // buggy placement).  We match the `columnWidths` indexer rather
        // than a bare `.frame(width:` so the explanatory ColGroup
        // comment line (which mentions `.frame(width:)`) is not counted.
        assert_eq!(
            out.matches(".frame(width: columnWidths").count(),
            1,
            "expected exactly one injected-width frame, got:\n{out}"
        );
    }

    // -----------------------------------------------------------------
    // Test W10 — Injected width on a cell with NO part style.  The
    // standalone-frame fallback must still honor the threaded column
    // width (with a neutral `.center` alignment).
    // -----------------------------------------------------------------

    #[test]
    fn injected_width_on_unstyled_cell_emits_standalone_frame() {
        // The body cell is a bare `Text` — no part_name, so the part
        // chain never runs; the fallback must emit the frame anyway.
        let out = from_pipeline(
            &component("T", vec![], vec![]),
            &layout_with(
                "T",
                container_node(
                    "Box",
                    vec![container_node(
                        "HostTable",
                        vec![
                            col_group_widths("column-widths"),
                            body_for_rows_then_inner_for("r", Some("c")),
                        ],
                    )],
                ),
            ),
            &empty_style("T"),
        )
        .unwrap()
        .output;
        assert!(
            out.contains(".frame(width: columnWidths[Int(c)], alignment: .center)"),
            "expected standalone width frame on unstyled cell, got:\n{out}"
        );
    }

    // ---- directional padding (#14709) --------------------------------

    fn padding_output(props: Vec<(&str, &str)>) -> String {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some("panel".to_string()),
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let s = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "panel".to_string(),
                base: props
                    .into_iter()
                    .map(|(name, value)| StyleProp {
                        name: name.to_string(),
                        value: value.to_string(),
                    })
                    .collect(),
                transitions: vec![],
                states: vec![],
            }],
        };
        from_pipeline(&m, &l, &s).expect("emit ok").output
    }

    #[test]
    fn uniform_padding_still_collapses_to_one_modifier() {
        let out = padding_output(vec![("padding", "8")]);
        assert!(out.contains(".padding(8)"), "got:\n{out}");
        // Per-edge form must not appear for a symmetric part -- this is what
        // keeps output for existing components unchanged.
        assert!(!out.contains(".padding(."), "got:\n{out}");
    }

    #[test]
    fn directional_padding_overrides_the_shorthand_per_css() {
        let out = padding_output(vec![("padding", "8"), ("padding-top", "20")]);

        // CSS: top is 20, the other three stay 8. SwiftUI's
        // `.padding(8).padding(.top, 20)` would ADD, giving 28 -- which is
        // why the edges are resolved here rather than chained.
        assert!(out.contains(".padding(.top, 20)"), "got:\n{out}");
        assert!(out.contains(".padding(.bottom, 8)"), "got:\n{out}");
        assert!(out.contains(".padding(.leading, 8)"), "got:\n{out}");
        assert!(out.contains(".padding(.trailing, 8)"), "got:\n{out}");
        assert!(!out.contains(".padding(8)"), "got:\n{out}");
    }

    #[test]
    fn the_shorthand_wins_when_authored_after_a_directional_property() {
        // CSS resolves by source order, and so does this: no precedence
        // table, just the order the props arrive in.
        let out = padding_output(vec![("padding-top", "20"), ("padding", "8")]);
        assert!(out.contains(".padding(8)"), "got:\n{out}");
        assert!(!out.contains("20"), "got:\n{out}");
    }

    #[test]
    fn left_and_right_lower_to_leading_and_trailing() {
        let out = padding_output(vec![("padding-left", "4"), ("padding-right", "12")]);

        // Direction-aware, so a right-to-left layout mirrors them the way
        // every other SwiftUI view does.
        assert!(out.contains(".padding(.leading, 4)"), "got:\n{out}");
        assert!(out.contains(".padding(.trailing, 12)"), "got:\n{out}");
        assert!(!out.contains(".left"), "got:\n{out}");
        assert!(!out.contains(".right"), "got:\n{out}");
    }

    #[test]
    fn four_equal_directional_values_collapse_to_the_uniform_form() {
        let out = padding_output(vec![
            ("padding-top", "6"),
            ("padding-bottom", "6"),
            ("padding-left", "6"),
            ("padding-right", "6"),
        ]);
        assert!(out.contains(".padding(6)"), "got:\n{out}");
        assert!(!out.contains(".padding(."), "got:\n{out}");
    }

    #[test]
    fn the_concrete_helper_path_keeps_the_edge_token_dot() {
        // Stripping the `.padding(.` prefix would yield
        // `_mosaicPaddingEdge(view, top, 8)`, which is not valid Swift --
        // the argument is an Edge.Set token.
        let call = concrete_swiftui_modifier_call("view", ".padding(.top, 8)")
            .expect("per-edge padding should map to a helper");
        assert_eq!(call, "_mosaicPaddingEdge(view, .top, 8)");

        // The uniform form must still reach the uniform helper.
        let uniform = concrete_swiftui_modifier_call("view", ".padding(8)")
            .expect("uniform padding should map to a helper");
        assert_eq!(uniform, "_mosaicPadding(view, 8)");
    }

    // ---- UI57: built-in state bound to a bool slot -------------------

    #[test]
    fn ui57_bool_slot_state_activates_by_truthiness_not_by_name() {
        let m = component(
            "X",
            vec![
                slot(
                    "variant",
                    SlotType::OneOf(vec!["primary".to_string(), "danger".to_string()]),
                    true,
                ),
                slot("disabled", SlotType::Bool, true),
            ],
            vec![],
        );
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some("panel".to_string()),
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let s = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "panel".to_string(),
                base: vec![StyleProp {
                    name: "background".to_string(),
                    value: "#111111".to_string(),
                }],
                transitions: vec![],
                states: vec![
                    StateStyle {
                        state: "danger".to_string(),
                        slot: Some("variant".to_string()),
                        slot_is_bool: false,
                        props: vec![StyleProp {
                            name: "background".to_string(),
                            value: "#dc3545".to_string(),
                        }],
                        transitions: vec![],
                    },
                    StateStyle {
                        state: "disabled".to_string(),
                        slot: Some("disabled".to_string()),
                        slot_is_bool: true,
                        props: vec![StyleProp {
                            name: "background".to_string(),
                            value: "#adb5bd".to_string(),
                        }],
                        transitions: vec![],
                    },
                ],
            }],
        };
        let out = from_pipeline(&m, &l, &s).expect("emit ok").output;

        assert!(out.contains("(disabled)"), "got:\n{out}");
        // r#"disabled == "disabled""# is what the enum shape would emit for a bool slot. It is
        // always false, which is the silent no-op UI57 fixes (#14639).
        assert!(!out.contains(r#"disabled == "disabled""#), "got:\n{out}");
        // The enum axis in the same component must be untouched.
        assert!(out.contains(r#"variant == "danger""#), "got:\n{out}");
    }


    // ---- dropped style properties (#12022) ---------------------------

    fn drops_for(props: Vec<(&str, &str)>) -> Vec<DroppedStyleProperty> {
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "panel".to_string(),
                base: props
                    .into_iter()
                    .map(|(name, value)| StyleProp {
                        name: name.to_string(),
                        value: value.to_string(),
                    })
                    .collect(),
                transitions: vec![],
                states: vec![],
            }],
        };
        dropped_style_properties(&style, &no_gap_layout())
    }

    /// A layout in which no part's `gap` is consumed.
    ///
    /// A bare `Box` lowers to `Group`, which `container_spacing` refuses by
    /// name, so every `gap` this layout could carry is a real drop. That makes
    /// it the right stand-in for the tests around it, which are about the
    /// modifier chain and pass no `gap` at all -- and it keeps them honest: a
    /// layout that suppressed drops would let a chain regression pass.
    fn no_gap_layout() -> LayoutNode {
        LayoutNode {
            tag: "Box".to_string(),
            part_name: None,
            props: Vec::new(),
            children: Vec::new(),
        }
    }

    #[test]
    fn lowered_properties_are_not_reported_as_drops() {
        // These all reach a modifier, so reporting them would train readers
        // to ignore the list.
        let drops = drops_for(vec![
            ("padding", "8"),
            ("background", "#111111"),
            ("color", "#ffffff"),
            ("font-size", "14"),
            ("width", "100"),
            ("height", "40"),
            ("border-width", "1"),
        ]);
        assert!(drops.is_empty(), "got: {drops:?}");
    }

    #[test]
    fn unlowered_properties_are_reported_with_a_reason() {
        let drops = drops_for(vec![("box-shadow", "0 1px 2px #000")]);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].part, "panel");
        assert_eq!(drops[0].name, "box-shadow");
        assert_eq!(drops[0].value, "0 1px 2px #000");
        // The reason must say something actionable, not just "unsupported".
        assert!(drops[0].reason.contains(".shadow"), "got: {drops:?}");
    }

    #[test]
    fn elevation_tokens_emit_native_shadows_after_surface_paint() {
        let raised = swiftui_modifier_chain(
            &[
                sp("background", "#ffffff"),
                sp("border-radius", "8px"),
                sp("elevation", "raised"),
            ],
            &[],
            0,
            None,
        );
        assert!(
            raised.contains(".shadow(color: Color.black.opacity(0.25), radius: 8, x: 0, y: 4)"),
            "got:\n{raised}"
        );
        assert!(
            raised.find(".cornerRadius(8)").unwrap() < raised.find(".shadow(").unwrap(),
            "the native shadow must follow the final surface silhouette:\n{raised}"
        );

        let overlay = swiftui_modifier_chain(&[sp("elevation", "overlay")], &[], 0, None);
        assert!(
            overlay.contains(".shadow(color: Color.black.opacity(0.25), radius: 24, x: 0, y: 16)"),
            "got:\n{overlay}"
        );
    }

    #[test]
    fn native_elevation_consumes_only_its_non_inset_css_companion() {
        let drops = drops_for(vec![
            ("elevation", "raised"),
            ("box-shadow", "0 4px 8px rgba(0,0,0,.2)"),
        ]);
        assert!(drops.is_empty(), "got: {drops:?}");

        let inset = drops_for(vec![
            ("elevation", "raised"),
            ("box-shadow", "5px -5px 0 0 #fff inset"),
        ]);
        assert_eq!(inset.len(), 1, "got: {inset:?}");
        assert_eq!(inset[0].name, "box-shadow");
    }

    #[test]
    fn unsupported_elevation_value_remains_a_drop() {
        let drops = drops_for(vec![("elevation", "floaty")]);
        assert_eq!(drops.len(), 1, "got: {drops:?}");
        assert_eq!(drops[0].name, "elevation");
        assert!(drops[0].reason.contains("raised"), "got: {drops:?}");
    }

    #[test]
    fn layout_properties_explain_that_swiftui_uses_view_shape() {
        // These are a different problem from a missing modifier: SwiftUI
        // expresses them by choosing HStack/VStack/Spacer at construction
        // time, so no modifier could ever apply them to a built view.
        for name in ["flex-direction", "justify-content", "align-items"] {
            let drops = drops_for(vec![(name, "center")]);
            assert_eq!(drops.len(), 1, "{name}: {drops:?}");
            assert!(
                drops[0].reason.contains("view shape"),
                "{name}: {drops:?}"
            );
        }
    }

    #[test]
    fn base_only_text_align_in_a_state_is_not_a_drop() {
        // text-align is deliberately base-only (see the guard in the absorb
        // match). Reporting a documented decision as a loss would be noise.
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "panel".to_string(),
                base: vec![StyleProp {
                    name: "text-align".to_string(),
                    value: "center".to_string(),
                }],
                transitions: vec![],
                states: vec![],
            }],
        };
        assert!(dropped_style_properties(&style, &no_gap_layout()).is_empty());
    }

    /// A shorthand this emitter cannot fully read stays REPORTED.
    ///
    /// Found by security review of the first version of this change, which
    /// expanded the tokens it recognised and dropped the rest. That turned a
    /// loud loss into a silent one twice over: the border rendered in the
    /// `Color.gray` fallback rather than the authored colour, AND removing
    /// the shorthand removed it from the drop report, so nothing recorded it.
    #[test]
    fn a_shorthand_with_an_unreadable_token_is_not_expanded() {
        for value in [
            // A bare word that is not a colour this emitter knows.
            "1px solid notacolour",
            // A width that is not a number. `px_or_none` would pass this
            // through to `width: 1.2.3`, which is not valid Swift.
            "1.2.3px solid red",
        ] {
            let style = StyleDef {
                component_name: "X".to_string(),
                parts: vec![PartStyle {
                    name: "cell".to_string(),
                    base: vec![sp("border", value)],
                    transitions: vec![],
                    states: vec![],
                }],
            };
            let drops = dropped_style_properties(&style, &no_gap_layout());
            assert!(
                drops.iter().any(|d| d.name == "border"),
                "`{value}` must stay reported, not half-expand: {drops:?}"
            );

            let mut base = vec![sp("border", value)];
            expand_border_shorthand(&mut base);
            assert_eq!(
                base.len(),
                1,
                "`{value}` must not synthesise longhands: {base:?}"
            );
        }
    }

    /// The `border` shorthand reaches the EMITTED Swift.
    ///
    /// This goes through `from_pipeline`, not the reporter. Falsification
    /// caught that necessity: with the expansion removed from
    /// `build_part_style_map`, the two reporter tests below still passed,
    /// because the reporter expands separately. They pinned the report and
    /// not the thing that makes a border render.
    #[test]
    fn the_border_shorthand_reaches_the_emitted_swift() {
        let m = component("X", vec![], vec![]);
        let mut node = leaf("Text", vec![]);
        node.part_name = Some("cell".into());
        let l = layout_with("X", container_node("Column", vec![node]));
        let s = StyleDef {
            component_name: "X".into(),
            parts: vec![PartStyle {
                name: "cell".into(),
                base: vec![sp("border", "1px solid #32463b")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let out = from_pipeline(&m, &l, &s).unwrap().output;
        // All three components of `1px solid #32463b` must survive: the
        // width as `width: 1` and the colour as the lowered sRGB triple.
        // A uniform border lowers to `.border`; the rounded-corner case
        // takes a separate `.overlay(RoundedRectangle...)` path.
        assert!(
            out.contains(".border(Color(red: 0.196, green: 0.275, blue: 0.231), width: 1)"),
            "the shorthand must reach a border in the emitted Swift:\n{out}"
        );
    }

    /// The CSS `border` shorthand is desugared and stops being reported.
    ///
    /// Nothing read the plain `border` property, and VisiCalc is the one
    /// product that authors it -- so VisiCalc rendered with NO borders at all
    /// on SwiftUI: zero `.overlay(..)` in its generated Swift, against 104 for
    /// task-app and 240 for engram-app.
    ///
    /// Both halves matter. The shorthand must reach the longhands the emitter
    /// lowers, AND it must stop being reported as dropped -- left in the
    /// report it is a permanent false positive about a border that now
    /// renders. The emitter and the reporter have to read one value.
    #[test]
    fn the_border_shorthand_is_expanded_and_not_reported() {
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "cell".to_string(),
                base: vec![sp("border", "1px solid #32463b")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let drops = dropped_style_properties(&style, &no_gap_layout());
        assert!(
            !drops.iter().any(|d| d.name == "border"),
            "a desugared shorthand must not stay in the report: {drops:?}"
        );

        // The control: a value that expands to NOTHING keeps the shorthand
        // and is still reported, so the assertion above cannot pass by
        // silently dropping every `border` from the report.
        //
        // An empty value is the case that expands to nothing. A bare word
        // like `wat` does NOT qualify -- the fallback arm reads an unknown
        // token as a colour keyword, which is what makes `border: red` work,
        // so it desugars to `border-color` and the shorthand is correctly
        // gone. Downstream colour validation is what rejects it from there.
        let unexpandable = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "cell".to_string(),
                base: vec![sp("border", "   ")],
                transitions: vec![],
                states: vec![],
            }],
        };
        let drops = dropped_style_properties(&unexpandable, &no_gap_layout());
        assert!(
            drops.iter().any(|d| d.name == "border"),
            "a real loss must stay visible: {drops:?}"
        );
    }

    /// A zero-width shorthand means NO border, not a zero-width one.
    ///
    /// The lesson mosaic-emit-compose paid for, where a zero width asked
    /// Compose for a one-pixel hairline rather than for nothing.
    #[test]
    fn a_zero_width_border_shorthand_expands_to_nothing() {
        let mut props = vec![sp("border", "0px")];
        expand_border_shorthand(&mut props);
        assert!(props.is_empty(), "got: {props:?}");

        // Control: a real width DOES expand.
        let mut real = vec![sp("border", "1px solid #32463b")];
        expand_border_shorthand(&mut real);
        assert!(real.iter().any(|p| p.name == "border-width"), "got: {real:?}");
        assert!(real.iter().any(|p| p.name == "border-color"), "got: {real:?}");
        // `solid` is the only stroke SwiftUI draws, so it is not synthesised.
        assert!(!real.iter().any(|p| p.name == "border-style"), "got: {real:?}");
    }

    #[test]
    fn every_part_is_walked_not_just_the_first() {
        let style = StyleDef {
            component_name: "X".to_string(),
            parts: vec![
                PartStyle {
                    name: "a".to_string(),
                    base: vec![StyleProp {
                        name: "cursor".to_string(),
                        value: "pointer".to_string(),
                    }],
                    transitions: vec![],
                    states: vec![],
                },
                PartStyle {
                    name: "b".to_string(),
                    base: vec![StyleProp {
                        name: "overflow".to_string(),
                        value: "hidden".to_string(),
                    }],
                    transitions: vec![],
                    states: vec![],
                },
            ],
        };
        let drops = dropped_style_properties(&style, &no_gap_layout());
        assert_eq!(drops.len(), 2, "got: {drops:?}");
        assert_eq!(drops[0].part, "a");
        assert_eq!(drops[1].part, "b");
    }

    // ---- `gap` is lowered at construction, not by a modifier -------------

    /// One node of `tag` carrying `part`, with an optional wrapper tag above.
    fn gap_layout(wrapper: Option<&str>, tag: &str, part: &str) -> LayoutNode {
        let inner = LayoutNode {
            tag: tag.to_string(),
            part_name: Some(part.to_string()),
            props: Vec::new(),
            children: Vec::new(),
        };
        match wrapper {
            Some(wrapper) => LayoutNode {
                tag: wrapper.to_string(),
                part_name: None,
                props: Vec::new(),
                children: vec![inner],
            },
            None => inner,
        }
    }

    fn gap_drops(layout: &LayoutNode) -> Vec<DroppedStyleProperty> {
        let style = style_with_part("X", "c", vec![sp("gap", "8px")]);
        dropped_style_properties(&style, layout)
            .into_iter()
            .filter(|d| d.name == "gap")
            .collect()
    }

    #[test]
    fn a_gap_a_container_applies_is_not_reported_as_dropped() {
        // `Column` opens `VStack(spacing: 8)` and `Row` opens
        // `HStack(spacing: 8)`. The modifier chain never sees either, which is
        // why scanning it alone called every `gap` in Engram dropped -- 22 of
        // 40 reported drops, including `$style.app-shell`, whose emitted Swift
        // opens `VStack(spacing: 18)` on that very part.
        for tag in ["Column", "Row"] {
            let drops = gap_drops(&gap_layout(None, tag, "c"));
            assert!(drops.is_empty(), "{tag} applies the gap; got: {drops:?}");
        }
    }

    /// Drag bodies use the same vertical stack constructor as Column. Test
    /// emission as well as reporting so a future primitive change cannot hide
    /// spacing loss behind the reporter's classification.
    #[test]
    fn drag_body_gap_is_emitted_and_not_reported_as_dropped() {
        for tag in ["HostDraggable", "HostDropTarget"] {
            let mut node = gap_layout(None, tag, "c");
            node.children = vec![leaf("Text", vec![]), leaf("Text", vec![])];
            let style = style_with_part("F", "c", vec![sp("gap", "8px")]);
            let output = from_pipeline(
                &component("F", vec![], vec![]),
                &layout_with("F", node.clone()),
                &style,
            )
            .expect("drag body emits")
            .output;
            assert!(output.contains("VStack(spacing: 8) {"), "{tag}: {output}");
            assert!(gap_drops(&node).is_empty(), "{tag} already emits its gap");

            let unsupported = style_with_part("F", "c", vec![sp("gap", "1rem")]);
            assert!(dropped_style_properties(&unsupported, &node)
                .iter()
                .any(|drop| drop.name == "gap"));

            let reused = container_node("Column", vec![node, gap_layout(None, "Box", "c")]);
            assert_eq!(gap_drops(&reused).len(), 1, "unsupported reuse must remain visible");
        }
    }

    #[test]
    fn a_gap_a_container_really_drops_is_still_reported() {
        // The other direction, which is the half that makes the fix safe to
        // land. `Box` lowers to `Group`, `Stack` to `ZStack` and `HostScroll`
        // to `ScrollView`; `container_spacing` refuses all three by name,
        // deliberately -- a ZStack overlays along the depth axis and a
        // ScrollView delegates layout to its content, so the gap is discarded
        // and the report has to say so.
        for tag in ["Box", "Stack", "HostScroll"] {
            let drops = gap_drops(&gap_layout(None, tag, "c"));
            assert_eq!(drops.len(), 1, "{tag} drops the gap; got: {drops:?}");
        }
    }

    #[test]
    fn a_table_row_pins_spacing_to_zero_so_its_gap_is_still_a_drop() {
        // The exception that makes the table walk necessary rather than
        // decorative. A `Row` OUTSIDE a table applies its gap; the same `Row`
        // inside a `HostTable` lowers through `container_table_row` to
        // `HStack(spacing: 0)`, pinning it to zero to match
        // `border-collapse: collapse`. Its authored gap really is discarded.
        let outside = gap_drops(&gap_layout(None, "Row", "c"));
        assert!(outside.is_empty(), "got: {outside:?}");

        let inside = gap_drops(&gap_layout(Some("HostTable"), "Row", "c"));
        assert_eq!(inside.len(), 1, "got: {inside:?}");
    }

    #[test]
    fn a_part_on_two_nodes_needs_every_one_of_them_to_apply_the_gap() {
        // The case the first version of `constructor_consuming_parts` got
        // wrong. It
        // used `any`, so one `Column` bearing the part suppressed the report
        // for a `Box` bearing the same part -- where the gap really is lost.
        //
        // Not reachable in any layout in the repo today, which is precisely why
        // it would have gone unnoticed: a part name can be bound to two tags
        // once package resolution substitutes a `pkg::` reference with the
        // resolved sub-tree.
        //
        // Caught in security review, below its reporting bar, by comparison
        // with the Compose reporter -- whose `container_argument_covers` ends
        // `on.iter().all(...)` and argues the same point about a part shared
        // between a `Row` and a `Text`.
        let both = LayoutNode {
            tag: "Box".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![
                LayoutNode {
                    tag: "Column".to_string(),
                    part_name: Some("c".to_string()),
                    props: Vec::new(),
                    children: Vec::new(),
                },
                LayoutNode {
                    tag: "Box".to_string(),
                    part_name: Some("c".to_string()),
                    props: Vec::new(),
                    children: Vec::new(),
                },
            ],
        };
        let drops = gap_drops(&both);
        assert_eq!(
            drops.len(),
            1,
            "the Box occurrence loses the gap, so it stays reported; got: {drops:?}"
        );

        // And the control, so the assertion above is not passing because
        // suppression stopped working altogether: two Columns, both applying
        // it, report nothing.
        let neither_loses = LayoutNode {
            tag: "Box".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![
                LayoutNode {
                    tag: "Column".to_string(),
                    part_name: Some("c".to_string()),
                    props: Vec::new(),
                    children: Vec::new(),
                },
                LayoutNode {
                    tag: "Row".to_string(),
                    part_name: Some("c".to_string()),
                    props: Vec::new(),
                    children: Vec::new(),
                },
            ],
        };
        let none = gap_drops(&neither_loses);
        assert!(none.is_empty(), "got: {none:?}");
    }

    #[test]
    fn a_gap_value_the_container_cannot_parse_is_still_a_drop() {
        // `container_spacing` decides, rather than this reporter re-deriving
        // the rule. It refuses a value that is not numeric, so the container
        // opens without a `spacing:` argument and the gap is genuinely lost --
        // a reporter that assumed "Column means applied" would hide it.
        let style = style_with_part("X", "c", vec![sp("gap", "1rem")]);
        let drops: Vec<_> = dropped_style_properties(&style, &gap_layout(None, "Column", "c"))
            .into_iter()
            .filter(|d| d.name == "gap")
            .collect();
        assert_eq!(drops.len(), 1, "got: {drops:?}");
    }

    // ---- `align` is lowered at stack construction (#17031) ------------

    fn align_drops(tag: &str, value: &str) -> Vec<DroppedStyleProperty> {
        let style = style_with_part("X", "c", vec![sp("align", value)]);
        dropped_style_properties(&style, &gap_layout(None, tag, "c"))
            .into_iter()
            .filter(|drop| drop.name == "align")
            .collect()
    }

    fn aligned_stack(tag: &str, value: &str, gap: Option<&str>) -> String {
        let model = component("X", vec![], vec![]);
        let layout = layout_with("X", gap_layout(None, tag, "c"));
        let mut props = vec![sp("align", value)];
        if let Some(gap) = gap {
            props.push(sp("gap", gap));
        }
        let style = style_with_part("X", "c", props);
        from_pipeline(&model, &layout, &style)
            .expect("emit aligned stack")
            .output
    }

    #[test]
    fn cross_axis_alignment_reaches_swiftui_stack_constructors() {
        let row = aligned_stack("Row", "center-vertical", None);
        assert!(row.contains("HStack(alignment: .center) {"), "got:\n{row}");

        let column = aligned_stack("Column", "center-horizontal", None);
        assert!(
            column.contains("VStack(alignment: .center) {"),
            "got:\n{column}"
        );

        let centered = aligned_stack("Row", "center", Some("8px"));
        assert!(
            centered.contains("HStack(alignment: .center, spacing: 8) {"),
            "got:\n{centered}"
        );
    }

    #[test]
    fn applied_cross_axis_alignment_is_not_reported_as_dropped() {
        for (tag, value) in [
            ("Row", "center-vertical"),
            ("Row", "center"),
            ("Column", "center-horizontal"),
            ("Column", "center"),
        ] {
            let drops = align_drops(tag, value);
            assert!(drops.is_empty(), "{tag} {value}: got {drops:?}");
        }
    }

    #[test]
    fn unsupported_or_wrong_axis_alignment_stays_reported() {
        for (tag, value) in [
            ("Row", "center-horizontal"),
            ("Column", "center-vertical"),
            ("Row", "space-between"),
            ("Box", "center"),
        ] {
            let drops = align_drops(tag, value);
            assert_eq!(drops.len(), 1, "{tag} {value}: got {drops:?}");
        }
    }

    #[test]
    fn a_table_row_that_bypasses_the_stack_constructor_keeps_its_align_drop() {
        let style = style_with_part("X", "c", vec![sp("align", "center-vertical")]);
        let drops: Vec<_> =
            dropped_style_properties(&style, &gap_layout(Some("HostTable"), "Row", "c"))
                .into_iter()
                .filter(|drop| drop.name == "align")
                .collect();
        assert_eq!(drops.len(), 1, "got: {drops:?}");
    }

    // ---- border-radius and max-width (#12022, #14728) ----------------

    fn chain_for(props: Vec<(&str, &str)>) -> String {
        let m = component("X", vec![], vec![]);
        let l = LayoutDef {
            component_name: "X".to_string(),
            root: LayoutNode {
                tag: "Box".to_string(),
                part_name: Some("panel".to_string()),
                props: Vec::new(),
                children: Vec::new(),
            },
        };
        let s = StyleDef {
            component_name: "X".to_string(),
            parts: vec![PartStyle {
                name: "panel".to_string(),
                base: props
                    .into_iter()
                    .map(|(name, value)| StyleProp {
                        name: name.to_string(),
                        value: value.to_string(),
                    })
                    .collect(),
                transitions: vec![],
                states: vec![],
            }],
        };
        from_pipeline(&m, &l, &s).expect("emit ok").output
    }

    #[test]
    fn border_radius_clips_the_background() {
        let out = chain_for(vec![("background", "#111111"), ("border-radius", "6")]);
        assert!(out.contains(".cornerRadius(6)"), "got:\n{out}");
        // Ordering: the radius must come AFTER the background, or it rounds an
        // unfilled view and leaves square fill.
        let bg = out.find(".background(").expect("background");
        let radius = out.find(".cornerRadius(").expect("radius");
        assert!(bg < radius, "got:\n{out}");
    }

    #[test]
    fn a_rounded_border_is_stroked_as_a_rounded_rectangle() {
        let out = chain_for(vec![("border-radius", "6"), ("border-width", "1")]);
        // `.border` always strokes a rectangle, so a rounded part with a
        // border would otherwise have round corners and a square outline.
        assert!(
            out.contains("RoundedRectangle(cornerRadius: 6).stroke("),
            "got:\n{out}"
        );
        assert!(!out.contains(".border("), "got:\n{out}");
    }

    #[test]
    fn a_square_border_still_uses_the_plain_modifier() {
        let out = chain_for(vec![("border-width", "1")]);
        assert!(out.contains(".border("), "got:\n{out}");
        assert!(!out.contains("RoundedRectangle"), "got:\n{out}");
    }

    #[test]
    fn min_height_100vh_takes_all_the_vertical_space_offered() {
        // #14837. Three products author this on their app shell to mean
        // "fill the window"; SwiftUI has no viewport unit, and its idiom for
        // that is `maxHeight: .infinity`.
        let out = chain_for(vec![("min-height", "100vh")]);
        assert!(out.contains(".frame(maxHeight: .infinity)"), "got:\n{out}");
        assert!(!out.contains(".frame(minHeight:"), "got:\n{out}");
    }

    #[test]
    fn a_numeric_min_height_is_a_floor_not_a_size() {
        // `minHeight` rather than `height`: a floor composes with an authored
        // height instead of replacing it, which is why they are separate
        // chained frames.
        let out = chain_for(vec![("height", "40"), ("min-height", "60")]);
        assert!(out.contains(".frame(minHeight: 60)"), "got:\n{out}");
        assert!(out.contains(".frame(height: 40"), "got:\n{out}");
    }

    #[test]
    fn a_zero_min_height_constrains_nothing_and_emits_nothing() {
        let out = chain_for(vec![("min-height", "0")]);
        assert!(!out.contains("minHeight"), "got:\n{out}");
        assert!(!out.contains("maxHeight"), "got:\n{out}");
    }

    #[test]
    fn a_consumed_min_height_is_not_also_reported_as_dropped() {
        // The reporter and the lowering must ask the same question -- a drop
        // report that cries wolf stops being read (#14810).
        let drops = drops_for(vec![("min-height", "100vh")]);
        assert!(
            !drops.iter().any(|d| d.name == "min-height"),
            "got: {drops:?}"
        );
    }

    #[test]
    fn max_width_emits_its_own_frame() {
        let out = chain_for(vec![("max-width", "980px")]);
        assert!(out.contains(".frame(maxWidth: 980)"), "got:\n{out}");
    }

    #[test]
    fn max_width_constrains_a_fixed_width_rather_than_replacing_it() {
        let out = chain_for(vec![("width", "100"), ("max-width", "980px")]);
        // Two chained frames: SwiftUI composes them, the second constraining
        // the first. Losing either would change the layout.
        assert!(out.contains(".frame(width: 100"), "got:\n{out}");
        assert!(out.contains(".frame(maxWidth: 980)"), "got:\n{out}");
    }

    #[test]
    fn border_radius_and_max_width_are_no_longer_reported_as_drops() {
        // Both were on the Engram gate's allowlist candidates until they were
        // mapped; a regression must show up here rather than as a silent drop.
        let drops = drops_for(vec![("border-radius", "6"), ("max-width", "980px")]);
        assert!(drops.is_empty(), "got: {drops:?}");
    }


    #[test]
    fn host_input_disabled_wins_over_the_read_only_approximation() {
        // UI58 §4.3 — SwiftUI has no read-only TextField, so `read-only` also
        // lowers to `.disabled(...)`, over-restricting. `disabled` is checked
        // first so a component that MEANS disabled says so, and only the
        // genuinely-read-only case is left approximating (#14772).
        let layout = layout_with(
            "F",
            container_node(
                "Box",
                vec![leaf(
                    "HostInput",
                    vec![
                        prop_slot_ref("value", "q"),
                        prop_slot_ref("disabled", "off"),
                    ],
                )],
            ),
        );
        let out = from_pipeline(
            &component(
                "F",
                vec![
                    slot("q", SlotType::Text, true),
                    slot("off", SlotType::Bool, false),
                ],
                vec![],
            ),
            &layout,
            &empty_style("F"),
        )
        .expect("emit ok")
        .output;

        assert!(out.contains(".disabled(off)"), "got:\n{out}");
    }


    /// #14804 — `gap` reached the lattice IR and died at this emitter.
    ///
    /// SwiftUI emitted only `spacing: 0`, twice, against authored values of
    /// 2, 3, 5, 6, 7, 8, 10 and 22 -- and the strict native-complete profile
    /// reported zero degradations throughout, because the analyzer does not
    /// know the property exists. 178 declarations across 27 stylesheets.
    #[test]
    fn gap_lowers_to_vstack_spacing() {
        let mut root = container_node("Column", vec![leaf("Text", vec![])]);
        root.part_name = Some("c".to_string());
        let out = from_pipeline(
            &component("F", vec![], vec![]),
            &layout_with("F", root),
            &style_with_part("F", "c", vec![sp("gap", "8px")]),
        )
        .expect("emit ok")
        .output;
        assert!(out.contains("VStack(spacing: 8) {"), "got:\n{out}");
    }

    #[test]
    fn gap_lowers_to_hstack_spacing() {
        let mut root = container_node("Row", vec![leaf("Text", vec![])]);
        root.part_name = Some("r".to_string());
        let out = from_pipeline(
            &component("F", vec![], vec![]),
            &layout_with("F", root),
            &style_with_part("F", "r", vec![sp("gap", "12px")]),
        )
        .expect("emit ok")
        .output;
        assert!(out.contains("HStack(spacing: 12) {"), "got:\n{out}");
    }

    /// `ZStack` overlays its children along the DEPTH axis, so a gap there is
    /// meaningless rather than merely unsupported. Dropped deliberately.
    #[test]
    fn gap_on_a_stack_emits_no_spacing() {
        let mut root = container_node("Stack", vec![leaf("Text", vec![])]);
        root.part_name = Some("z".to_string());
        let out = from_pipeline(
            &component("F", vec![], vec![]),
            &layout_with("F", root),
            &style_with_part("F", "z", vec![sp("gap", "8px")]),
        )
        .expect("emit ok")
        .output;
        assert!(out.contains("ZStack {"), "got:\n{out}");
        assert!(!out.contains("ZStack(spacing"), "got:\n{out}");
    }


    /// UI86: every accepted shape of `selected:` becomes the `.isSelected`
    /// trait; an absent prop adds nothing.
    #[test]
    fn host_button_selected_lowers_to_the_is_selected_trait() {
        let button = |props: Vec<LayoutProp>| LayoutNode {
            tag: "HostButton".to_string(),
            part_name: None,
            props,
            children: vec![],
        };
        let prop = |value: LayoutPropValue| LayoutProp {
            name: "selected".to_string(),
            value,
        };
        for (value, expected) in [
            (LayoutPropValue::Keyword("true".into()), "_mosaicSelectedTraits(true)"),
            (
                LayoutPropValue::SlotRef("is-current".into()),
                "_mosaicSelectedTraits(_mosaicTruthy(isCurrent))",
            ),
            (
                LayoutPropValue::Keyword("flag".into()),
                "_mosaicSelectedTraits(_mosaicTruthy(flag))",
            ),
            (
                LayoutPropValue::Expr("( i == selectedIndex )".into()),
                "_mosaicSelectedTraits(( i == selectedIndex ))",
            ),
            (
                LayoutPropValue::Expr("( row [ 3 ] )".into()),
                "_mosaicSelectedTraits(_mosaicTruthy(",
            ),
        ] {
            let node = button(vec![prop_string("label", "Go"), prop(value)]);
            assert!(host_button_selected_is_native(&node));
            let layout = layout_with("Bar", container_node("Box", vec![node]));
            let out = from_pipeline(
                &component("Bar", vec![], vec![]),
                &layout,
                &empty_style("Bar"),
            )
            .unwrap()
            .output;
            assert!(
                out.contains(&format!(".accessibilityAddTraits({expected}")),
                "expected {expected} in:\n{out}"
            );
            assert!(out.contains("private func _mosaicSelectedTraits(_ selected: Bool)"));
        }
        let plain = button(vec![prop_string("label", "Go")]);
        assert!(!host_button_selected_is_native(&plain));
        let layout = layout_with("Bar", container_node("Box", vec![plain]));
        let out = from_pipeline(&component("Bar", vec![], vec![]), &layout, &empty_style("Bar"))
            .unwrap()
            .output;
        assert!(!out.contains(".accessibilityAddTraits(_mosaicSelectedTraits"), "{out}");
        // A string is not a state: not lowered, and reported by the builder.
        let string = button(vec![prop(LayoutPropValue::String("true".into()))]);
        assert!(!host_button_selected_is_native(&string));
    }
}
